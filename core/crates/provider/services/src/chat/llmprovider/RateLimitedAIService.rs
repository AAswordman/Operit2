use super::AIService::InputEstimate;
use std::sync::Arc;

use async_trait::async_trait;

use crate::chat::llmprovider::AIService::{AIService, AiServiceError, SendMessageRequest};
use crate::chat::llmprovider::RequestConcurrencyRegistry::RequestSemaphore;
use crate::chat::llmprovider::SlidingWindowRateLimiter::SlidingWindowRateLimiter;
use operit_model::OpenAIModels::ModelOption;
use operit_model::AiResponseStream::{AiResponseEvent, AiResponseStream, ResponseProducerLifetime};
use operit_util::stream::Stream::{CollectFuture, Stream};
use tokio::sync::OwnedSemaphorePermit;

/// Holds admission through collection, while a background producer retains a second reference.
struct AdmittedResponse {
    response: Box<dyn AiResponseStream>,
    permit: Option<Arc<OwnedSemaphorePermit>>,
}

impl Stream for AdmittedResponse {
    type Item = AiResponseEvent;

    fn is_locked(&self) -> bool { self.response.is_locked() }
    fn buffered_count(&self) -> usize { self.response.buffered_count() }
    fn lock(&mut self) { self.response.lock(); }
    fn unlock(&mut self) { self.response.unlock(); }
    fn clear_buffer(&mut self) { self.response.clear_buffer(); }

    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(AiResponseEvent)) -> CollectFuture<'a> {
        Box::pin(async move {
            let _permit = self.permit.take();
            self.response.collect(collector).await;
        })
    }
}

impl AiResponseStream for AdmittedResponse {
    fn terminal_failure(&self) -> Option<String> { self.response.terminal_failure() }
    fn producer_lifetime(&self) -> Option<ResponseProducerLifetime> { self.response.producer_lifetime() }
}

/// Immutable admission policy, safe to clone out of a shared service lock.
pub struct RequestLimits {
    rateLimiter: Option<Arc<SlidingWindowRateLimiter>>,
    concurrencySemaphore: Option<Arc<RequestSemaphore>>,
}

/// Single-use admission for one request.
pub struct RequestAdmission {
    limits: Arc<RequestLimits>,
    permit: Option<Arc<OwnedSemaphorePermit>>,
}

impl RequestAdmission {
    /// Retains only the permit, not the reusable admission, until request accounting settles.
    pub(crate) fn accounting_permit(&self) -> Option<Arc<OwnedSemaphorePermit>> {
        self.permit.clone()
    }
}

impl RequestLimits {
    /// Acquires the existing rate window and model concurrency budget.
    pub async fn acquire(self: &Arc<Self>) -> RequestAdmission {
        if let Some(rateLimiter) = &self.rateLimiter {
            rateLimiter.acquire().await;
        }
        let permit = match &self.concurrencySemaphore {
            Some(semaphore) => Some(Arc::new(semaphore.acquire_owned().await)),
            None => None,
        };
        RequestAdmission { limits: self.clone(), permit }
    }
}

pub struct RateLimitedAIService {
    delegate: Box<dyn AIService>,
    limits: Arc<RequestLimits>,
}

impl RateLimitedAIService {
    /// Wraps a provider with shared request limits.
    pub fn new(
        delegate: Box<dyn AIService>,
        rateLimiter: Option<Arc<SlidingWindowRateLimiter>>,
        concurrencySemaphore: Option<Arc<RequestSemaphore>>,
    ) -> Self {
        Self {
            delegate,
            limits: Arc::new(RequestLimits { rateLimiter, concurrencySemaphore }),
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

    fn request_limits(&self) -> Option<Arc<RequestLimits>> {
        Some(self.limits.clone())
    }

    /// Direct callers acquire admission; shared handles use send_admitted_message instead.
    async fn send_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let admission = self.limits.acquire().await;
        self.send_admitted_message(request, Some(admission)).await
    }

    async fn send_admitted_message(
        &mut self,
        request: SendMessageRequest,
        admission: Option<RequestAdmission>,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let admission = admission.filter(|entry| Arc::ptr_eq(&entry.limits, &self.limits))
            .ok_or_else(|| AiServiceError::RequestFailed("Request admission does not match provider".into()))?;
        let response = self.delegate.send_message(request).await?;
        if let Some(permit) = admission.permit {
            if let Some(lifetime) = response.producer_lifetime() {
                lifetime.retain(permit.clone());
            }
            Ok(Box::new(AdmittedResponse { response, permit: Some(permit) }))
        } else {
            Ok(response)
        }
    }

    async fn test_connection(&self) -> Result<String, AiServiceError> {
        self.delegate.test_connection().await
    }

    /// Estimates exactly the input selected by this request's serializer.
    async fn estimate_input(&self, request: &SendMessageRequest) -> Result<InputEstimate, AiServiceError> {
        self.delegate.estimate_input(request).await
    }

    fn release(&mut self) {
        self.delegate.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_model::AiResponseStream::{ColdAiResponseStream, TerminalFailureState, SharedAiResponseStream};
    use operit_util::stream::Stream::FnStream;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct ColdProvider {
        entered: Arc<AtomicUsize>,
        release: Arc<tokio::sync::Notify>,
    }

    #[cfg_attr(not(target_arch = "wasm32"), async_trait)]
    #[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
    impl AIService for ColdProvider {
        async fn send_message(&mut self, _: SendMessageRequest) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
            let entered = self.entered.clone();
            let release = self.release.clone();
            let stream = FnStream::new(move |emit| {
                let entered = entered.clone();
                let release = release.clone();
                Box::pin(async move {
                    entered.fetch_add(1, Ordering::SeqCst);
                    release.notified().await;
                    emit(AiResponseEvent::text("finished"));
                })
            });
            Ok(Box::new(ColdAiResponseStream::new(stream, TerminalFailureState::new())))
        }
    }

    #[tokio::test]
    async fn concurrency_budget_spans_cold_response_collection() {
        let budget = Arc::new(RequestSemaphore::new(1));
        let entered = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(tokio::sync::Notify::new());
        let make = || RateLimitedAIService::new(
            Box::new(ColdProvider { entered: entered.clone(), release: release.clone() }),
            None, Some(budget.clone())
        );
        let mut first = make();
        let mut second = make();
        let mut response = first.send_message(SendMessageRequest::default()).await.unwrap();
        let mut events = Vec::new();
        let mut record = |event| events.push(event);
        let mut collecting = response.collect(&mut record);
        assert!(futures_util::poll!(&mut collecting).is_pending());
        assert_eq!(entered.load(Ordering::SeqCst), 1);

        let mut waiting = second.send_message(SendMessageRequest::default());
        assert!(futures_util::poll!(&mut waiting).is_pending(), "second request bypassed maxConcurrentRequests=1 while first was producing");
        release.notify_one();
        collecting.await;

        let mut second_response = waiting.await.unwrap();
        let mut second_events = Vec::new();
        let mut record_second = |event| second_events.push(event);
        let mut second_collecting = second_response.collect(&mut record_second);
        assert!(futures_util::poll!(&mut second_collecting).is_pending());
        assert_eq!(entered.load(Ordering::SeqCst), 2);
        release.notify_one();
        second_collecting.await;
        assert_eq!(events, vec![AiResponseEvent::text("finished")]);
        assert_eq!(second_events, vec![AiResponseEvent::text("finished")]);
    }

    struct HotProvider(SharedAiResponseStream);

    #[cfg_attr(not(target_arch = "wasm32"), async_trait)]
    #[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
    impl AIService for HotProvider {
        fn uses_text_tool_protocol(&self) -> bool { true }
        async fn send_provider_message(&mut self, _: SendMessageRequest) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
            Ok(Box::new(self.0.clone()))
        }
    }

    /// A cancelled observer does not free the permit of a still-running background producer.
    #[tokio::test]
    async fn concurrency_budget_retains_background_producer_after_observer_dropout() {
        let budget = Arc::new(RequestSemaphore::new(1));
        let producer = SharedAiResponseStream::new();
        let next_producer = SharedAiResponseStream::new();
        let mut first = RateLimitedAIService::new(Box::new(HotProvider(producer.clone())), None, Some(budget.clone()));
        let mut second = RateLimitedAIService::new(Box::new(HotProvider(next_producer.clone())), None, Some(budget.clone()));
        let mut response = first.send_message(SendMessageRequest::default()).await.unwrap();
        let mut record = |_| {};
        let mut collecting = response.collect(&mut record);
        assert!(futures_util::poll!(&mut collecting).is_pending());
        drop(collecting);
        drop(response);
        let mut waiting = second.send_message(SendMessageRequest::default());
        assert!(futures_util::poll!(&mut waiting).is_pending());
        producer.emit(AiResponseEvent::text("still producing"));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        producer.close();
        let response = waiting.await.unwrap();
        next_producer.close();
        drop(response);
        assert!(futures_util::poll!(Box::pin(budget.acquire())).is_ready());
    }

    /// Dropping an uncollected cold response returns its slot, and queued cancellation consumes none.
    #[tokio::test]
    async fn concurrency_budget_releases_abandoned_cold_responses() {
        let budget = Arc::new(RequestSemaphore::new(2));
        let entered = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(tokio::sync::Notify::new());
        let make = || RateLimitedAIService::new(
            Box::new(ColdProvider { entered: entered.clone(), release: release.clone() }),
            None, Some(budget.clone())
        );
        let (mut a, mut b, mut c) = (make(), make(), make());
        let ra = a.send_message(SendMessageRequest::default()).await.unwrap();
        let rb = b.send_message(SendMessageRequest::default()).await.unwrap();
        let mut waiting = c.send_message(SendMessageRequest::default());
        assert!(futures_util::poll!(&mut waiting).is_pending());
        drop(waiting);
        drop(ra);
        let mut rc = c.send_message(SendMessageRequest::default()).await.unwrap();
        let mut record = |_| {};
        let mut collecting = rc.collect(&mut record);
        assert!(futures_util::poll!(&mut collecting).is_pending());
        drop(collecting);
        let replacement = a.send_message(SendMessageRequest::default()).await.unwrap();
        drop(replacement);
        drop(rb);
        drop(rc);
        assert_eq!(entered.load(Ordering::SeqCst), 1);
        let permit1 = budget.acquire().await;
        let permit2 = budget.acquire().await;
        assert!(futures_util::poll!(Box::pin(budget.acquire())).is_pending());
        drop((permit1, permit2));
    }

    struct FailedProvider;

    #[cfg_attr(not(target_arch = "wasm32"), async_trait)]
    #[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
    impl AIService for FailedProvider {
        async fn send_message(&mut self, _: SendMessageRequest) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
            Err(AiServiceError::RequestFailed("fixture failure".into()))
        }
    }

    #[tokio::test]
    async fn concurrency_budget_returns_slot_when_delegate_errors() {
        let budget = Arc::new(RequestSemaphore::new(1));
        let mut service = RateLimitedAIService::new(Box::new(FailedProvider), None, Some(budget.clone()));
        assert!(matches!(service.send_message(SendMessageRequest::default()).await, Err(AiServiceError::RequestFailed(_))));
        assert!(futures_util::poll!(Box::pin(budget.acquire())).is_ready());
    }

    /// Admission yields without holding the shared provider lock, including while accounting settles.
    #[tokio::test]
    async fn pending_admission_must_not_block_service_cancellation() {
        let budget = Arc::new(RequestSemaphore::new(1));
        let producer = SharedAiResponseStream::new();
        use crate::chat::enhance::MultiServiceManager::{acquire_service_request, SharedAIServiceHandle};
        let service: SharedAIServiceHandle = Arc::new(tokio::sync::Mutex::new(Box::new(
            RateLimitedAIService::new(Box::new(HotProvider(producer.clone())), None, Some(budget))
        )));
        let admission = acquire_service_request(&service).await;
        let accountingPermit = admission.as_ref().and_then(|admission| admission.accounting_permit());
        let response = service.lock().await.send_admitted_message(SendMessageRequest::default(), admission).await.unwrap();
        let mut waiting = Box::pin(acquire_service_request(&service));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        assert!(service.try_lock().is_ok(), "pending admission holds service lock that cancelAllStreaming needs");
        service.lock().await.cancel_streaming();
        producer.close();
        drop(response);
        assert!(futures_util::poll!(&mut waiting).is_pending(), "request accounting is not yet finished");
        drop(accountingPermit);
        assert!(waiting.await.is_some());
    }


    /// An adapter retaining a weak lifetime handle cannot strand a slot after producer dropout.
    #[tokio::test]
    async fn concurrency_budget_released_if_background_producer_is_abandoned() {
        let budget = Arc::new(RequestSemaphore::new(1));
        let producer = SharedAiResponseStream::new();
        let mut first = RateLimitedAIService::new(Box::new(HotProvider(producer.clone())), None, Some(budget.clone()));
        let mut response = first.send_message(SendMessageRequest::default()).await.unwrap();
        let mut record = |_| {};
        let mut collecting = response.collect(&mut record);
        assert!(futures_util::poll!(&mut collecting).is_pending());
        drop(collecting);
        assert!(futures_util::poll!(Box::pin(budget.acquire())).is_pending());
        drop(first);
        drop(producer);
        assert!(futures_util::poll!(Box::pin(budget.acquire())).is_ready());
        drop(response);
    }

}
