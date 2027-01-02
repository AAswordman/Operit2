//! Exercises response-lifetime concurrency against real providers with a controlled HTTP Host.

use std::sync::{Arc, Mutex};

use operit_providers::{chat, runtime_support};
#[path = "../../tests/ProviderMediaTestSupport.rs"]
mod runtime_fixture;

use operit_host_api::HostManager::{setDefaultHostRuntimeTaskSchedulerHost, setDefaultHttpHost};
use operit_host_api::{
    HostError, HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpImageDelivery, HttpRequestData, HttpResponseData,
    HttpResponseHead, HttpStreamChunkCallback, HttpStreamClosedCallback, HttpStreamHost,
    HttpStreamOpenedCallback, HttpStreamResponseCallback,
};
use operit_providers::chat::llmprovider::{
    AIService::{AIService, SendMessageRequest, collect_response_text},
    ClaudeProvider::ClaudeProvider,
    DeepseekProvider::DeepseekProvider,
    GeminiProvider::GeminiProvider,
    OpenAIProvider::OpenAIProvider,
    OpenAIResponsesProvider::OpenAIResponsesProvider,
};
use tokio::sync::mpsc;

/// Owns real asynchronous timers; no deadline controller or global fixture reinstallation.
struct Scheduler(std::time::Instant);

impl HostRuntimeTaskSchedulerHost for Scheduler {
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        Ok(self.0.elapsed().as_millis() as u64)
    }

    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        std::thread::spawn(task);
        Ok(())
    }

    fn scheduleHostRuntimeAsyncTask(&self, _: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(task());
        });
        Ok(())
    }

    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }

    fn scheduleDelayedHostRuntimeTask(
        &self,
        _: &str,
        _: u64,
        _: HostRuntimeTask,
    ) -> HostResult<()> {
        panic!("provider must use asynchronous Host delays")
    }

    fn waitForHostRuntimeDelay(&self, delay_ms: u64) -> HostRuntimeTurnFuture {
        Box::pin(async move {
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            Ok(())
        })
    }
}

struct PendingRequest {
    id: String,
    head: HttpStreamResponseCallback,
    chunk: HttpStreamChunkCallback,
    closed: HttpStreamClosedCallback,
}

impl PendingRequest {
    /// Delivers successful metadata without generating any model output.
    fn headers(&self, stream: bool) {
        (self.head)(HttpResponseHead {
            finalUrl: "http://127.0.0.1:8787/v1/chat/completions".into(),
            statusCode: 200,
            statusMessage: "OK".into(),
            headers: vec![(
                "Content-Type".into(),
                if stream {
                    "text/event-stream"
                } else {
                    "application/json"
                }
                .into(),
            )],
        });
    }

    /// Delivers bytes while keeping the socket open until the fixture explicitly closes it.
    fn bytes(&self, wire: &str) {
        (self.chunk)(wire.as_bytes().to_vec());
    }
}

struct HttpFixture {
    opened: mpsc::UnboundedSender<PendingRequest>,
    cancelled: Mutex<Vec<String>>,
}

impl HttpStreamHost for HttpFixture {
    /// Requires metadata streaming, matching the production provider transport.
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("provider metadata transport required")
    }

    /// Accepts a request while deliberately withholding response headers and body bytes.
    fn openHttpResponseStream(
        &self,
        id: String,
        _: HttpRequestData,
        head: HttpStreamResponseCallback,
        chunk: HttpStreamChunkCallback,
        closed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        self.opened
            .send(PendingRequest {
                id,
                head,
                chunk,
                closed,
            })
            .unwrap();
        Ok(())
    }

    /// Records cancellation before the next request is allowed to start.
    fn closeHttpByteStream(&self, id: &str) -> HostResult<()> {
        self.cancelled.lock().unwrap().push(id.into());
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl HttpHost for HttpFixture {
    /// Declares in-memory image delivery for this network-only fixture.
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }

    /// Rejects blocking transport on the asynchronous provider path.
    async fn executeHttpRequest(&self, _: HttpRequestData) -> HostResult<HttpResponseData> {
        panic!("async transport required")
    }

    /// Excludes unrelated downloads from the fixture.
    fn downloadFiles(
        &self,
        _: HttpDownloadRequest,
        _: HttpDownloadControl,
        _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        Err(HostError::new("unused"))
    }
}

#[derive(Clone, Copy, Debug)]
enum Protocol {
    OpenAi(&'static str),
    Claude,
    Gemini,
    Deepseek,
    Responses,
}

impl Protocol {
    /// Constructs a real provider using its normal cancellation, parsing and retry implementation.
    fn provider(self) -> Box<dyn AIService> {
        let endpoint = "http://127.0.0.1:8787/v1/chat/completions".to_string();
        match self {
            Self::OpenAi(provider_type) => Box::new(OpenAIProvider::new(
                endpoint,
                "".into(),
                "test".into(),
                provider_type.into(),
                vec![],
                true,
            )),
            Self::Claude => Box::new(ClaudeProvider::new(
                endpoint,
                "".into(),
                "test".into(),
                "CLAUDE".into(),
                vec![],
                true,
            )),
            Self::Gemini => Box::new(GeminiProvider::new(
                endpoint,
                "".into(),
                "test".into(),
                "GEMINI".into(),
                vec![],
                vec![],
                true,
            )),
            Self::Deepseek => Box::new(DeepseekProvider::new(
                endpoint,
                "".into(),
                "test".into(),
                "DEEPSEEK".into(),
                vec![],
                false,
                false,
                false,
                vec![],
                true,
                runtime_fixture::test_runtime_context(),
            )),
            Self::Responses => Box::new(OpenAIResponsesProvider::new(
                endpoint,
                "".into(),
                "test".into(),
                "OPENAI_RESPONSES".into(),
                vec![],
                false,
                false,
                false,
                vec![],
                true,
                runtime_fixture::test_runtime_context(),
            )),
        }
    }

    /// Emits one text delta in the selected provider's wire format.
    fn text(self) -> &'static str {
        match self {
            Self::OpenAi(_) | Self::Deepseek => {
                "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n"
            }
            Self::Responses => {
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n"
            }
            Self::Claude => {
                "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n"
            }
            Self::Gemini => {
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ok\"}]}}]}\n\n"
            }
        }
    }

    /// Completes the model protocol without depending on a remote EOF.
    fn completion(self) -> &'static str {
        match self {
            Self::OpenAi(_) | Self::Deepseek => "data: [DONE]\n\n",
            Self::Claude => "data: {\"type\":\"message_stop\"}\n\n",
            Self::Gemini => "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n",
            Self::Responses => {
                "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\n"
            }
        }
    }
}

struct Harness {
    http: Arc<HttpFixture>,
    requests: mpsc::UnboundedReceiver<PendingRequest>,
}

fn fixture() -> Harness {
    let (opened, requests) = mpsc::unbounded_channel();
    let http = Arc::new(HttpFixture {
        opened,
        cancelled: Mutex::new(Vec::new()),
    });
    setDefaultHttpHost(http.clone());
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(Scheduler(std::time::Instant::now())));
    Harness { http, requests }
}

fn request() -> SendMessageRequest {
    let mut request = runtime_fixture::send_request(Vec::new());
    request.stream = true;
    request
}

/// The producer is still running after its observer is dropped.
async fn dropped_observer_does_not_admit_another_transport(
    harness: &mut Harness,
    protocol: Protocol,
    cancel: bool,
) {
    use operit_providers::chat::llmprovider::{
        RateLimitedAIService::RateLimitedAIService, RequestConcurrencyRegistry::RequestSemaphore,
    };
    let budget = Arc::new(RequestSemaphore::new(1));
    let mut first = RateLimitedAIService::new(protocol.provider(), None, Some(budget.clone()));
    let mut second = RateLimitedAIService::new(protocol.provider(), None, Some(budget));
    harness.http.cancelled.lock().unwrap().clear();
    let response = first.send_message(request()).await.unwrap();
    let opened = harness.requests.recv().await.unwrap();
    drop(response);
    let mut waiting = second.send_message(request());
    assert!(
        futures_util::poll!(&mut waiting).is_pending(),
        "{protocol:?} produced an early second request"
    );
    assert!(
        harness.requests.try_recv().is_err(),
        "{protocol:?} opened an early second transport"
    );
    if cancel {
        first.cancel_streaming();
    } else {
        opened.headers(true);
        opened.bytes(&format!("{}{}", protocol.text(), protocol.completion()));
        (opened.closed)(Ok(()));
    }
    let response = waiting.await.unwrap();
    if cancel {
        assert!(
            harness.http.cancelled.lock().unwrap().contains(&opened.id),
            "{protocol:?} admitted before cancelling the first transport"
        );
    }
    let drive = async {
        let next = harness.requests.recv().await.unwrap();
        next.headers(true);
        next.bytes(&format!("{}{}", protocol.text(), protocol.completion()));
        (next.closed)(Ok(()));
    };
    let (text, ()) = futures_util::future::join(collect_response_text(response), drive).await;
    assert_eq!(text.unwrap().trim(), "ok", "{protocol:?}");
    assert!(harness.requests.try_recv().is_err());
}

/// Runs in its own integration-test process to avoid interfering with deadline tests.
#[tokio::test]
async fn concurrency_budget_covers_provider_transport() {
    let mut harness = fixture();
    for protocol in [
        Protocol::OpenAi("OPENAI_GENERIC"),
        Protocol::Claude,
        Protocol::Gemini,
        Protocol::Deepseek,
        Protocol::Responses,
    ] {
        for cancel in [false, true] {
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                dropped_observer_does_not_admit_another_transport(&mut harness, protocol, cancel),
            )
            .await
            .unwrap_or_else(|_| panic!("{protocol:?} cancel={cancel} transport did not settle"));
        }
    }
}
