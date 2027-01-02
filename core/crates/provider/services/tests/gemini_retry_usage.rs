//! Drives the actual Gemini transport through retries without a live model or real retry delays.
use operit_host_api::HostManager::{setDefaultHostRuntimeTaskSchedulerHost, setDefaultHttpHost};
use operit_host_api::{
    HostError, HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpImageDelivery, HttpRequestData, HttpResponseData,
    HttpResponseHead, HttpStreamChunkCallback, HttpStreamClosedCallback, HttpStreamHost,
    HttpStreamOpenedCallback, HttpStreamResponseCallback,
};
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use operit_providers::chat::llmprovider::{
    AIService::{collect_response_text, AIService, AiServiceError, SendMessageRequest},
    GeminiProvider::GeminiProvider,
};
use std::{collections::VecDeque, sync::{Arc, Mutex}};
use tokio::sync::{mpsc, oneshot};

struct RetryDelay {
    milliseconds: u64,
    resume: oneshot::Sender<()>,
}

struct Scheduler(mpsc::UnboundedSender<RetryDelay>);

impl HostRuntimeTaskSchedulerHost for Scheduler {
    fn monotonicTimeMillis(&self) -> HostResult<u64> { Ok(0) }
    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        std::thread::spawn(task);
        Ok(())
    }
    fn scheduleHostRuntimeAsyncTask(&self, _: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all().build().unwrap().block_on(task());
        });
        Ok(())
    }
    fn scheduleHostRuntimeCooperativeAsyncTask(&self, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }
    fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: HostRuntimeTask) -> HostResult<()> {
        panic!("unexpected synchronous timer")
    }
    fn waitForHostRuntimeDelay(&self, milliseconds: u64) -> HostRuntimeTurnFuture {
        if matches!(milliseconds, 90_000 | 120_000) {
            return Box::pin(std::future::pending());
        }
        let (resume, delay) = oneshot::channel();
        self.0.send(RetryDelay { milliseconds, resume }).unwrap();
        Box::pin(async move { delay.await.map_err(|_| HostError::new("fixture delay discarded")) })
    }
}

struct Reply {
    status: i32,
    content_type: &'static str,
    body: &'static str,
    interrupted: bool,
}

#[derive(Default)]
struct HttpFixture {
    replies: Mutex<VecDeque<Reply>>,
    requests: Mutex<usize>,
}

impl HttpFixture {
    fn script(&self, replies: Vec<Reply>) {
        assert!(self.replies.lock().unwrap().is_empty());
        *self.replies.lock().unwrap() = replies.into();
        *self.requests.lock().unwrap() = 0;
    }
    fn assert_attempts(&self, expected: usize) {
        assert_eq!(*self.requests.lock().unwrap(), expected);
        assert!(self.replies.lock().unwrap().is_empty());
    }
}

impl HttpStreamHost for HttpFixture {
    fn openHttpByteStream(&self, _: String, _: HttpRequestData, _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback, _: HttpStreamClosedCallback) -> HostResult<()> {
        panic!("provider metadata transport required")
    }
    fn openHttpResponseStream(&self, _: String, request: HttpRequestData, head: HttpStreamResponseCallback,
        chunk: HttpStreamChunkCallback, closed: HttpStreamClosedCallback) -> HostResult<()> {
        *self.requests.lock().unwrap() += 1;
        let reply = self.replies.lock().unwrap().pop_front().expect("unexpected retry");
        head(HttpResponseHead {
            finalUrl: request.url, statusCode: reply.status, statusMessage: String::new(),
            headers: vec![("Content-Type".into(), reply.content_type.into())],
        });
        chunk(reply.body.as_bytes().to_vec());
        closed(if reply.interrupted { Err("fixture connection interrupted".into()) } else { Ok(()) });
        Ok(())
    }
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> { Ok(()) }
}

#[operit_host_api::async_trait]
impl HttpHost for HttpFixture {
    fn imageDelivery(&self) -> HttpImageDelivery { HttpImageDelivery::Bytes }
    async fn executeHttpRequest(&self, _: HttpRequestData) -> HostResult<HttpResponseData> {
        panic!("async metadata transport required")
    }
    fn downloadFiles(&self, _: HttpDownloadRequest, _: HttpDownloadControl,
        _: HttpDownloadProgressCallback) -> HostResult<HttpDownloadResult> {
        Err(HostError::new("unused"))
    }
}

fn provider() -> GeminiProvider {
    GeminiProvider::new("http://fixture.invalid".into(), "".to_string().into(),
        "test".into(), "GEMINI".into(), vec![], vec![], true)
}

fn request(stream: bool) -> SendMessageRequest {
    SendMessageRequest { stream, enable_retry: true, ..Default::default() }
}

fn interrupted_report() -> Reply {
    Reply { status: 200, content_type: "text/event-stream", interrupted: true, body: concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}],\"usageMetadata\":{\"promptTokenCount\":100,\"cachedContentTokenCount\":20,\"candidatesTokenCount\":10,\"thoughtsTokenCount\":4}}\n\n",
        "data: {\"usageMetadata\":{\"candidatesTokenCount\":15,\"thoughtsTokenCount\":5}}\n\n"
    ) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Report {
    input: Option<i64>,
    cached: Option<i64>,
    uncached: Option<i64>,
    output: Option<i64>,
    reasoning: Option<i64>,
    billed_output: Option<i64>,
    attempts: Option<u32>,
    unreported: Option<u32>,
}

impl From<ProviderUsageSnapshot> for Report {
    fn from(usage: ProviderUsageSnapshot) -> Self {
        Self { input: usage.totalInputTokens, cached: usage.cachedInputTokens,
            uncached: usage.uncachedInputTokens, output: usage.outputTokens,
            reasoning: usage.reasoningTokens, billed_output: usage.billed_output_tokens(),
            attempts: usage.attemptCount, unreported: usage.unreportedAttemptCount }
    }
}

/// Retains one cumulative report per attempted request, not one report per SSE frame.
async fn streamed_retry(host: &HttpFixture, delays: &mut mpsc::UnboundedReceiver<RetryDelay>)
    -> (Option<Report>, Option<Report>, (i64, i64, i64), Option<f64>) {
    host.script(vec![interrupted_report(),
        Reply { status: 200, content_type: "text/event-stream", interrupted: false,
            body: "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"accepted\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":200,\"cachedContentTokenCount\":50,\"candidatesTokenCount\":30,\"thoughtsTokenCount\":7}}\n\n" }]);
    let mut provider = provider();
    let output = provider.send_message(request(true)).await.unwrap();
    let drive = async {
        let delay = delays.recv().await.unwrap();
        assert_eq!(delay.milliseconds, 1000);
        let backoff = provider.reported_token_usage().map(Report::from);
        delay.resume.send(()).unwrap();
        backoff
    };
    let (text, backoff) = futures_util::future::join(collect_response_text(output), drive).await;
    assert_eq!(text.unwrap().trim(), "accepted");
    host.assert_attempts(2);
    let final_usage = provider.reported_token_usage();
    let pricing = operit_model::ModelConfigData::ModelPricing::token(
        2.0, Some(1.0), 4.0, operit_model::ModelConfigData::PricingCurrency::USD,
    );
    let estimated_cost = final_usage.as_ref().and_then(|usage| usage.estimated_cost(&pricing));
    let final_report = final_usage.map(Report::from);
    let live_counts = (provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count());
    provider.reset_token_counts();
    assert!(provider.reported_token_usage().is_none());
    (backoff, final_report, live_counts, estimated_cost)
}

/// Counts a buffered failed attempt with no report separately from the successful one.
async fn buffered_retry(host: &HttpFixture, delays: &mut mpsc::UnboundedReceiver<RetryDelay>)
    -> Option<Report> {
    host.script(vec![
        Reply { status: 500, content_type: "application/json", interrupted: false, body: r#"{"error":{"message":"fixture failure"}}"# },
        Reply { status: 200, content_type: "application/json", interrupted: false, body: r#"{"candidates":[{"content":{"parts":[{"text":"ok"}]}}],"usageMetadata":{"promptTokenCount":80,"cachedContentTokenCount":0,"candidatesTokenCount":7,"thoughtsTokenCount":0}}"# },
    ]);
    let mut provider = provider();
    let output = provider.send_message(request(false)).await.unwrap();
    let drive = async {
        let delay = delays.recv().await.unwrap();
        assert_eq!(delay.milliseconds, 1000);
        delay.resume.send(()).unwrap();
    };
    let (text, ()) = futures_util::future::join(collect_response_text(output), drive).await;
    assert_eq!(text.unwrap().trim(), "ok");
    host.assert_attempts(2);
    provider.reported_token_usage().map(Report::from)
}

/// Keeps already measured usage when cancellation prevents the retry from dispatching.
async fn cancelled_backoff(host: &HttpFixture, delays: &mut mpsc::UnboundedReceiver<RetryDelay>)
    -> Option<Report> {
    host.script(vec![interrupted_report()]);
    let mut provider = provider();
    let mut output = provider.send_message(request(true)).await.unwrap();
    let collect = async {
        output.collect(&mut |_| {}).await;
        output.terminal_failure()
    };
    let drive = async {
        let mut delay = delays.recv().await.unwrap();
        assert_eq!(delay.milliseconds, 1000);
        provider.cancel_streaming();
        delay.resume.closed().await;
    };
    let (failure, ()) = futures_util::future::join(collect, drive).await;
    assert_eq!(failure, Some(AiServiceError::RequestCancelled.to_string()));
    host.assert_attempts(1);
    provider.reported_token_usage().map(Report::from)
}

#[tokio::test]
async fn gemini_bills_reported_retries_and_preserves_unknown_attempts() {
    // This binary owns its Host globals; all cases are sequential.
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        let host = Arc::new(HttpFixture::default());
        let (sender, mut delays) = mpsc::unbounded_channel();
        setDefaultHttpHost(host.clone());
        setDefaultHostRuntimeTaskSchedulerHost(Arc::new(Scheduler(sender)));
        let stream = streamed_retry(&host, &mut delays).await;
        let buffered = buffered_retry(&host, &mut delays).await;
        let cancelled = cancelled_backoff(&host, &mut delays).await;
        let first = Report { input: Some(100), cached: Some(20), uncached: Some(80),
            output: Some(15), reasoning: Some(5), billed_output: Some(20), attempts: None, unreported: None };
        let expected = Report { input: Some(300), cached: Some(70), uncached: Some(230),
            output: Some(45), reasoning: Some(12), billed_output: Some(57), attempts: Some(2), unreported: Some(0) };
        let buffered_expected = Report { input: Some(80), cached: Some(0), uncached: Some(80),
            output: Some(7), reasoning: Some(0), billed_output: Some(7), attempts: Some(2), unreported: Some(1) };
        let (backoff, report, live_counts, cost) = stream;
        assert_eq!(((backoff, report, live_counts), buffered, cancelled),
            ((Some(first.clone()), Some(expected), (200, 50, 30)), Some(buffered_expected), Some(first)));
        assert!((cost.unwrap() - 0.000758).abs() < 1e-12);
        assert!(delays.try_recv().is_err());
    }).await.expect("scripted Gemini attempts must settle without real-time waits");
}
