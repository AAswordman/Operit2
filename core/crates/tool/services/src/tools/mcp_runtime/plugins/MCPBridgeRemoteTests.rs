//! Deterministic tests for live legacy SSE transport, independent of public servers.
use super::*;
use operit_host_api::{
    HostError, HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpImageDelivery, HttpResponseHead, HttpStreamChunkCallback,
    HttpStreamClosedCallback, HttpStreamHost, HttpStreamOpenedCallback, HttpStreamResponseCallback,
};
use std::time::{Duration, Instant};

struct StreamingHost {
    initial: Vec<u8>,
    closeOnOpen: bool,
    postDelay: Duration,
    holdToolResponses: bool,
    chunk: Mutex<Option<HttpStreamChunkCallback>>,
    closed: Mutex<Option<HttpStreamClosedCallback>>,
    requests: Mutex<Vec<HttpRequestData>>,
    cancelled: Mutex<Vec<String>>,
    getStreamId: Mutex<Option<String>>,
}

impl StreamingHost {
    fn new(initial: &str) -> Self {
        Self {
            initial: initial.as_bytes().to_vec(),
            closeOnOpen: false,
            postDelay: Duration::ZERO,
            holdToolResponses: false,
            chunk: Mutex::new(None),
            closed: Mutex::new(None),
            requests: Mutex::new(Vec::new()),
            cancelled: Mutex::new(Vec::new()),
            getStreamId: Mutex::new(None),
        }
    }

    fn scriptedPost(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        // A buffered GET would block forever with an actual SSE server.
        assert_eq!(
            request.method, "POST",
            "legacy SSE GET must use a live byte stream"
        );
        assert_eq!(request.url, "https://test.invalid/message?sessionId=one");
        let payload: Value = serde_json::from_slice(&request.body).unwrap();
        self.requests.lock().unwrap().push(request.clone());
        std::thread::sleep(self.postDelay);
        let id = payload.get("id");
        if let Some(id) =
            id.filter(|_| !(self.holdToolResponses && payload["method"] == "tools/call"))
        {
            let response = match payload["method"].as_str().unwrap() {
                "initialize" => json!({"jsonrpc": "2.0", "id": id,
                    "result": {"protocolVersion": "2024-11-05", "capabilities": {},
                        "serverInfo": {"name": "fixture", "version": "1"}}}),
                "tools/list" => json!({"jsonrpc": "2.0", "id": id,
                    "result": {"tools": [{"name": "echo", "inputSchema": {"type": "object"}}]}}),
                "tools/call" if payload["params"]["name"] == "echo" => {
                    json!({"jsonrpc": "2.0", "id": id,
                    "result": {"content": [{"type": "text", "text": "实时读取正常"}]}})
                }
                _ => {
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "unknown tool"}})
                }
            };
            // Interleave server notifications with the matching response.
            self.emit(json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {}}));
            self.emit(response);
        }
        Ok(HttpResponseData {
            finalUrl: request.url,
            statusCode: 202,
            statusMessage: "Accepted".to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        })
    }

    fn emit(&self, response: Value) {
        let data = format!("event: message\r\ndata: {response}\r\n\r\n");
        // Split even inside UTF-8 and CRLF to exercise incremental decoding.
        let chunk = self.chunk.lock().unwrap().clone().unwrap();
        for byte in data.as_bytes() {
            chunk(vec![*byte]);
        }
    }
}

impl HttpStreamHost for StreamingHost {
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("MCP must request HTTP response metadata")
    }
    fn openHttpResponseStream(
        &self,
        streamId: String,
        request: HttpRequestData,
        head: HttpStreamResponseCallback,
        onChunk: HttpStreamChunkCallback,
        onClosed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        if request.method == "POST" {
            let response = self.scriptedPost(request)?;
            head(HttpResponseHead {
                finalUrl: response.finalUrl,
                statusCode: response.statusCode,
                statusMessage: response.statusMessage,
                headers: response.headers,
            });
            if !response.body.is_empty() {
                onChunk(response.body);
            }
            onClosed(Ok(()));
            return Ok(());
        }
        head(HttpResponseHead {
            finalUrl: request.url.clone(),
            statusCode: 200,
            statusMessage: "OK".into(),
            headers: vec![("Content-Type".into(), "text/event-stream".into())],
        });
        self.requests.lock().unwrap().push(request);
        *self.getStreamId.lock().unwrap() = Some(streamId);
        *self.chunk.lock().unwrap() = Some(onChunk.clone());
        *self.closed.lock().unwrap() = Some(onClosed.clone());
        for byte in &self.initial {
            onChunk(vec![*byte]);
        }
        if self.closeOnOpen {
            onClosed(Err("scripted connection loss".to_string()));
        }
        Ok(())
    }

    fn closeHttpByteStream(&self, id: &str) -> HostResult<()> {
        if self.getStreamId.lock().unwrap().as_deref() == Some(id) {
            self.cancelled.lock().unwrap().push(id.to_string());
            self.chunk.lock().unwrap().take();
            self.closed.lock().unwrap().take();
        }
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl HttpHost for StreamingHost {
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }

    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        self.scriptedPost(request)
    }

    fn downloadFiles(
        &self,
        _request: HttpDownloadRequest,
        _control: HttpDownloadControl,
        _progress: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        Err(HostError::new("not used in MCP tests"))
    }
}

fn service() -> RegisteredService {
    RegisteredService {
        name: "fixture".to_string(),
        serviceType: "remote".to_string(),
        command: String::new(),
        args: Vec::new(),
        cwd: None,
        endpoint: Some("https://test.invalid/sse".to_string()),
        remoteTransport: Some(RemoteTransport::Sse),
        bearerToken: None,
        headers: BTreeMap::new(),
        description: String::new(),
        env: BTreeMap::new(),
        startupGate: Arc::new(tokio::sync::Mutex::new(())),
    }
}

const ENDPOINT: &str = ": heartbeat\r\n\r\nevent: endpoint\r\ndata: /message?sessionId=one\r\n\r\n";

#[tokio::test]
async fn liveSseHandshakeAndRepeatedCallsReadFutureChunks() {
    let host = Arc::new(StreamingHost::new(ENDPOINT));
    let mut registered = service();
    registered.bearerToken = Some("ignored-token".into());
    registered.headers.insert("aUtHoRiZaTiOn".into(), "Bearer explicit-token".into());
    let mut active = startRemoteServiceSession(
        host.clone(),
        &registered,
        &StartupDeadline::new(testScheduler(), 1000).unwrap(),
    )
    .await
    .unwrap();
    assert!(active.ready);
    assert_eq!(active.tools[0]["name"], "echo");
    for _ in 0..2 {
        let result = callRemoteMcpTool(&mut active, "echo", json!({}), 1000)
            .await
            .unwrap();
        assert_eq!(result["content"][0]["text"], "实时读取正常");
    }
    let before = host.requests.lock().unwrap().len();
    assert!(callRemoteMcpTool(&mut active, "unknown", json!({}), 1000)
        .await
        .unwrap_err()
        .contains("unknown tool"));
    assert_eq!(
        host.requests.lock().unwrap().len(),
        before + 1,
        "tool calls must not be replayed"
    );
    assert!(host.cancelled.lock().unwrap().is_empty());
    for request in host.requests.lock().unwrap().iter() {
        let authorization: Vec<_> = request.headers.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(authorization, ["Bearer explicit-token"]);
    }
    drop(active);
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn missingEndpointHonorsStartupDeadlineAndCancelsStream() {
    let host = Arc::new(StreamingHost::new(": heartbeat\n\n"));
    let started = Instant::now();
    let error = startRemoteServiceSession(
        host.clone(),
        &service(),
        &StartupDeadline::new(testScheduler(), 30).unwrap(),
    )
    .await
    .err()
    .unwrap();
    assert!(error.contains("timed out"), "{error}");
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    assert_eq!(host.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn closedStreamFailsImmediatelyInsteadOfSpinningUntilDeadline() {
    let mut scripted = StreamingHost::new("");
    scripted.closeOnOpen = true;
    let host = Arc::new(scripted);
    let started = Instant::now();
    let error = startRemoteServiceSession(
        host.clone(),
        &service(),
        &StartupDeadline::new(testScheduler(), 1000).unwrap(),
    )
    .await
    .err()
    .unwrap();
    assert!(error.contains("scripted connection loss"), "{error}");
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn crossOriginEndpointIsRejectedAndStreamCancelled() {
    let host = Arc::new(StreamingHost::new(
        "event: endpoint\ndata: https://other.invalid/message\n\n",
    ));
    let mut registered = service();
    registered.bearerToken = Some("secret-for-same-origin-only".to_string());
    let error = startRemoteServiceSession(
        host.clone(),
        &registered,
        &StartupDeadline::new(testScheduler(), 1000).unwrap(),
    )
    .await
    .err()
    .unwrap();
    assert!(error.contains("origin does not match"), "{error}");
    assert_eq!(
        host.requests.lock().unwrap().len(),
        1,
        "must not POST secrets to another origin"
    );
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn ssePostAndResponseWaitShareOneBudget() {
    let mut scripted = StreamingHost::new(ENDPOINT);
    scripted.postDelay = Duration::from_millis(40);
    let host = Arc::new(scripted);
    let mut active = startRemoteServiceSession(
        host.clone(),
        &service(),
        &StartupDeadline::new(testScheduler(), 1000).unwrap(),
    )
    .await
    .unwrap();
    let error = callRemoteMcpTool(&mut active, "echo", json!({}), 10)
        .await
        .unwrap_err();
    assert!(error.contains("timed out"), "{error}");
    drop(active);
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn readerReportsCleanClosureAndDisconnectWithoutBusyLoop() {
    use super::streamable_http::{ResponseEvent, ResponseStream};
    for closed in [true, false] {
        let host = Arc::new(StreamingHost::new(""));
        let stream = ResponseStream::open(
            host.clone(),
            remoteHttpRequest(
                "GET",
                "https://test.invalid/sse",
                Vec::new(),
                Vec::new(),
                1000,
            ),
        )
        .unwrap();
        let mut reader = RemoteSseReader::new(stream);
        let deadline = StartupDeadline::new(testScheduler(), 1000).unwrap();
        assert!(matches!(
            reader.stream.next(&deadline).await.unwrap(),
            ResponseEvent::Head(_)
        ));
        if closed {
            host.closed.lock().unwrap().as_ref().unwrap()(Ok(()));
        } else {
            host.chunk.lock().unwrap().take();
            host.closed.lock().unwrap().take();
        }
        assert!(matches!(reader.next(&deadline).await.unwrap(),
            RemoteSseEvent::Closed(error) if error.contains(if closed { "closed" } else { "disconnected" })));
    }
}

struct RegisteredFixture {
    bridge: MCPBridge,
    context: HostManager,
    name: String,
}

impl RegisteredFixture {
    fn new(host: Arc<StreamingHost>) -> Self {
        let mut context = super::startup_tests::testOwnerContext().withHostRuntimeTaskSchedulerHost(testScheduler());
        context.httpHost = Some(host);
        let bridge = MCPBridge::getInstance(&context);
        let name = format!("async-fixture-{}", uuid::Uuid::new_v4());
        let registration = bridge.registerRemoteMcpService(
            name.clone(),
            "https://test.invalid/sse".into(),
            Some("sse".into()),
            None,
            None,
            BTreeMap::new(),
        );
        assert_eq!(registration["success"], true);
        Self {
            bridge,
            context,
            name,
        }
    }

    async fn spawn(&self) -> Value {
        self.bridge
            .spawnMcpService(&self.context, &self.name, Some(1000))
            .await
    }
}

impl Drop for RegisteredFixture {
    fn drop(&mut self) {
        self.bridge.unregisterMcpService(&self.name);
    }
}

#[tokio::test]
async fn droppedStartupRemovesInitializingServiceAndCancelsItsStream() {
    let host = Arc::new(StreamingHost::new(": heartbeat\n\n"));
    let fixture = RegisteredFixture::new(host.clone());
    let mut startup = Box::pin(fixture.spawn());
    assert!(futures_util::poll!(startup.as_mut()).is_pending());
    let info = fixture.bridge.getServiceInfo(&fixture.name).unwrap();
    assert!(info.active);
    assert!(!info.ready);
    drop(startup);
    assert!(!fixture.bridge.getServiceInfo(&fixture.name).unwrap().active);
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn stopCancelsPendingAndQueuedCallsWithoutBlockingMetadata() {
    let mut scripted = StreamingHost::new(ENDPOINT);
    scripted.holdToolResponses = true;
    let host = Arc::new(scripted);
    let fixture = RegisteredFixture::new(host.clone());
    assert_eq!(fixture.spawn().await["success"], true);
    let before = host.requests.lock().unwrap().len();
    let mut first = Box::pin(fixture.bridge.callTool(&fixture.name, "echo", json!({})));
    let mut queued = Box::pin(fixture.bridge.callTool(&fixture.name, "echo", json!({})));
    assert!(futures_util::poll!(first.as_mut()).is_pending());
    assert!(futures_util::poll!(queued.as_mut()).is_pending());
    assert_eq!(host.requests.lock().unwrap().len(), before + 1);
    // All metadata stays accessible while the first call owns the async service lock.
    assert!(fixture.bridge.getServiceInfo(&fixture.name).unwrap().ready);
    assert_eq!(
        fixture.bridge.listTools(&fixture.name)["result"]["tools"][0]["name"],
        "echo"
    );
    assert_eq!(
        fixture.bridge.listMcpServices(Some(&fixture.name))["success"],
        true
    );
    assert_eq!(
        fixture.bridge.getServiceLogs(&fixture.name)["success"],
        true
    );
    fixture.bridge.unspawnMcpService(&fixture.name);
    assert_eq!(first.await["error"]["message"], "MCP service stopped");
    assert_eq!(queued.await["error"]["message"], "MCP service stopped");
    assert_eq!(
        host.requests.lock().unwrap().len(),
        before + 1,
        "queued calls must not execute after stop"
    );
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    assert!(!fixture.bridge.getServiceInfo(&fixture.name).unwrap().active);
}

#[tokio::test]
async fn waitingServiceDoesNotBlockAnotherHostsStartupOrCalls() {
    let blockedHost = Arc::new(StreamingHost::new(": heartbeat\n\n"));
    let blocked = RegisteredFixture::new(blockedHost.clone());
    let mut startup = Box::pin(blocked.spawn());
    assert!(futures_util::poll!(startup.as_mut()).is_pending());
    let otherHost = Arc::new(StreamingHost::new(ENDPOINT));
    let other = RegisteredFixture::new(otherHost.clone());
    assert_eq!(other.spawn().await["success"], true);
    let result = other.bridge.callTool(&other.name, "echo", json!({})).await;
    assert_eq!(result["success"], true);
    assert_eq!(blockedHost.requests.lock().unwrap().len(), 1);
    assert!(otherHost.requests.lock().unwrap().len() > 1);
    drop(startup);
    assert_eq!(blockedHost.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn concurrentStartupIsSerializedAndDroppedOwnerReleasesGate() {
    let host = Arc::new(StreamingHost::new(": heartbeat\n\n"));
    let fixture = RegisteredFixture::new(host.clone());
    let mut first = Box::pin(fixture.spawn());
    let mut second = Box::pin(fixture.spawn());
    assert!(futures_util::poll!(first.as_mut()).is_pending());
    assert!(futures_util::poll!(second.as_mut()).is_pending());
    assert_eq!(host.requests.lock().unwrap().len(), 1);
    drop(first);
    assert!(futures_util::poll!(second.as_mut()).is_pending());
    assert_eq!(host.requests.lock().unwrap().len(), 2);
    drop(second);
    assert_eq!(host.cancelled.lock().unwrap().len(), 2);
    assert!(!fixture.bridge.getServiceInfo(&fixture.name).unwrap().active);
}

/// Keeps automatic and manual starts on the same session when configuration is unchanged.
#[tokio::test]
async fn identicalRemoteRegistrationPreservesPendingAndReadySession() {
    let host = Arc::new(StreamingHost::new(": heartbeat\n\n"));
    let fixture = RegisteredFixture::new(host.clone());
    let mut first = Box::pin(fixture.spawn());
    assert!(futures_util::poll!(first.as_mut()).is_pending());
    fixture.bridge.registerRemoteMcpService(
        fixture.name.clone(),
        "https://test.invalid/sse".into(),
        Some("sse".into()),
        Some("Updated display metadata".into()),
        None,
        BTreeMap::new(),
    );
    let mut second = Box::pin(fixture.spawn());
    assert!(futures_util::poll!(second.as_mut()).is_pending());
    assert!(host.cancelled.lock().unwrap().is_empty());
    assert_eq!(host.requests.lock().unwrap().len(), 1);
    let chunk = host.chunk.lock().unwrap().clone().unwrap();
    chunk(ENDPOINT.as_bytes().to_vec());
    assert_eq!(first.await["success"], true);
    assert_eq!(second.await["success"], true);
    let before = host.requests.lock().unwrap().len();
    fixture.bridge.registerRemoteMcpService(
        fixture.name.clone(),
        "https://test.invalid/sse".into(),
        Some("sse".into()),
        None,
        None,
        BTreeMap::new(),
    );
    assert_eq!(fixture.spawn().await["success"], true);
    assert_eq!(host.requests.lock().unwrap().len(), before);
    assert!(host.cancelled.lock().unwrap().is_empty());
}

/// Cancels the old authenticated session when a connection credential actually changes.
#[tokio::test]
async fn changedRemoteCredentialReplacesReadySession() {
    let host = Arc::new(StreamingHost::new(ENDPOINT));
    let fixture = RegisteredFixture::new(host.clone());
    assert_eq!(fixture.spawn().await["success"], true);
    fixture.bridge.registerRemoteMcpService(
        fixture.name.clone(),
        "https://test.invalid/sse".into(),
        Some("sse".into()),
        None,
        Some("replacement-credential".into()),
        BTreeMap::new(),
    );
    assert!(!fixture.bridge.getServiceInfo(&fixture.name).unwrap().active);
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    assert_eq!(fixture.spawn().await["success"], true);
    let requests = host.requests.lock().unwrap();
    assert!(requests.last().unwrap().headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("Authorization") && value == "Bearer replacement-credential"
    }));
}
