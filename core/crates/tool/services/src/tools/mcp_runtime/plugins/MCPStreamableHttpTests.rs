use super::*;
use operit_host_api::{
    HostError, HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpImageDelivery, HttpStreamChunkCallback, HttpStreamClosedCallback,
    HttpStreamHost, HttpStreamOpenedCallback, HttpStreamResponseCallback,
};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct ScriptedResponse {
    head: Option<HttpResponseHead>,
    chunks: Vec<Vec<u8>>,
    closed: Option<Result<(), String>>,
}

impl ScriptedResponse {
    fn response(contentType: &str, body: &str) -> Self {
        Self {
            head: Some(HttpResponseHead {
                finalUrl: "https://test.invalid/mcp".into(),
                statusCode: 200,
                statusMessage: "OK".into(),
                headers: vec![("Content-Type".into(), contentType.into())],
            }),
            chunks: body
                .as_bytes()
                .chunks(1)
                .map(|bytes| bytes.to_vec())
                .collect(),
            closed: None,
        }
    }
}

#[derive(Default)]
struct ResponseHost {
    responses: Mutex<VecDeque<ScriptedResponse>>,
    requests: Mutex<Vec<HttpRequestData>>,
    streams: Mutex<BTreeMap<String, (HttpStreamChunkCallback, HttpStreamClosedCallback)>>,
    cancelled: Mutex<Vec<String>>,
}

impl ResponseHost {
    fn with(responses: Vec<ScriptedResponse>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            ..Self::default()
        })
    }
}

impl HttpStreamHost for ResponseHost {
    fn openHttpByteStream(
        &self,
        _id: String,
        _request: HttpRequestData,
        _opened: HttpStreamOpenedCallback,
        _chunk: HttpStreamChunkCallback,
        _closed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("Streamable HTTP must request response metadata")
    }

    fn openHttpResponseStream(
        &self,
        id: String,
        request: HttpRequestData,
        head: HttpStreamResponseCallback,
        chunk: HttpStreamChunkCallback,
        closed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        assert!(matches!(request.method.as_str(), "POST" | "GET"));
        self.requests.lock().unwrap().push(request);
        self.streams
            .lock()
            .unwrap()
            .insert(id, (chunk.clone(), closed.clone()));
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected additional HTTP request");
        if let Some(responseHead) = response.head {
            head(responseHead);
        }
        for bytes in response.chunks {
            chunk(bytes);
        }
        if let Some(result) = response.closed {
            closed(result);
        }
        Ok(())
    }

    fn closeHttpByteStream(&self, id: &str) -> HostResult<()> {
        assert!(self.streams.lock().unwrap().remove(id).is_some());
        self.cancelled.lock().unwrap().push(id.to_string());
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl HttpHost for ResponseHost {
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    async fn executeHttpRequest(&self, _request: HttpRequestData) -> HostResult<HttpResponseData> {
        panic!("Streamable HTTP must never fall back to buffered requests")
    }
    fn downloadFiles(
        &self,
        _request: HttpDownloadRequest,
        _control: HttpDownloadControl,
        _progress: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        Err(HostError::new("not used"))
    }
}

/// Models a pre-2026 server that requires initialization before other methods.
fn legacyRejection() -> ScriptedResponse {
    let mut rejection = ScriptedResponse::response("application/json",
        r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32000,"message":"session missing"}}"#);
    rejection.head.as_mut().unwrap().statusCode = 400;
    rejection
}

fn session(host: Arc<dyn HttpHost>) -> RemoteMcpSession {
    RemoteMcpSession {
        scheduler: testScheduler(),
        httpHost: host,
        endpoint: "https://test.invalid/mcp".into(),
        transport: RemoteTransport::StreamableHttp,
        headers: BTreeMap::new(),
        sessionId: None,
        protocolVersion: None,
        toolHeaders: BTreeMap::new(),
        sseEndpoint: None,
        sseReader: None,
        pendingServerEvents: None,
    }
}

fn request(id: u64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/list"})
}

#[tokio::test]
async fn heldOpenSseReturnsMatchingResultWithoutEofAndCancels() {
    let wire = concat!(": heartbeat\r\n\r\n",
        "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\r\n\r\n",
        "data: {\"jsonrpc\":\"2.0\",\"id\":99,\"result\":{}}\r\n\r\n",
        "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\n",
        "data: \"result\":{\"text\":\"实时读取\"}}\r\n\r\n");
    let host = ResponseHost::with(vec![ScriptedResponse::response(
        "text/event-stream; charset=utf-8",
        wire,
    )]);
    let started = Instant::now();
    let response = sendJsonRpc(&mut session(host.clone()), request(7), Some(7), 1000)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response["result"]["text"], "实时读取");
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    assert!(host.streams.lock().unwrap().is_empty());
}

#[tokio::test]
async fn heldOpenJsonReturnsAsSoonAsComplete() {
    let host = ResponseHost::with(vec![ScriptedResponse::response(
        "application/json",
        "{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{}}",
    )]);
    assert!(
        sendJsonRpc(&mut session(host.clone()), request(7), Some(7), 1000)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn deadlinesCoverHeadersAndIncompleteBodies() {
    for response in [
        ScriptedResponse {
            head: None,
            chunks: Vec::new(),
            closed: None,
        },
        ScriptedResponse::response("text/event-stream", ": heartbeat\n\ndata: {\"id\":7"),
        ScriptedResponse::response("application/json", "{\"jsonrpc\":\"2.0\",\"id\":7"),
    ] {
        let host = ResponseHost::with(vec![response]);
        let started = Instant::now();
        let error = sendJsonRpc(&mut session(host.clone()), request(7), Some(7), 25)
            .await
            .unwrap_err();
        assert!(error.contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_millis(500));
        assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn notificationNeedsOnlyAcceptedStatusAndStillCancelsBody() {
    let mut response = ScriptedResponse::response("", "");
    response.head.as_mut().unwrap().statusCode = 202;
    let host = ResponseHost::with(vec![response]);
    assert_eq!(
        sendJsonRpc(
            &mut session(host.clone()),
            json!({"jsonrpc":"2.0","method":"notifications/cancelled"}),
            None,
            1000
        )
        .await
        .unwrap(),
        None
    );
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn failuresNeverReplayAndAlwaysCancel() {
    for (mut response, needle) in [
        (
            ScriptedResponse::response("application/json", "{\"id\":99,\"result\":{}}"),
            "does not match",
        ),
        (
            ScriptedResponse::response("application/json", "not-json"),
            "Invalid remote MCP JSON",
        ),
        (
            ScriptedResponse::response("text/event-stream", "data: not-json\n\n"),
            "Invalid remote MCP SSE",
        ),
        (
            ScriptedResponse::response("text/plain", "ok"),
            "Unsupported",
        ),
    ] {
        response.closed = Some(Ok(()));
        let host = ResponseHost::with(vec![response]);
        let error = sendJsonRpc(&mut session(host.clone()), request(7), Some(7), 1000)
            .await
            .unwrap_err();
        assert!(error.contains(needle), "{error}");
        assert_eq!(host.requests.lock().unwrap().len(), 1);
        assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn prematureEofAndConnectionErrorsFailImmediately() {
    for (closed, needle) in [
        (Ok(()), "ended before response"),
        (Err("connection lost".into()), "connection lost"),
    ] {
        let mut response = ScriptedResponse::response("text/event-stream", ": heartbeat\n\n");
        response.closed = Some(closed);
        let host = ResponseHost::with(vec![response]);
        let started = Instant::now();
        let error = sendJsonRpc(&mut session(host.clone()), request(7), Some(7), 1000)
            .await
            .unwrap_err();
        assert!(error.contains(needle), "{error}");
        assert!(started.elapsed() < Duration::from_millis(500));
        assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn httpErrorKeepsStatusAndBoundedDiagnosticsWithoutPoisoningSession() {
    let mut response = ScriptedResponse::response("application/json", "authentication required");
    response.head.as_mut().unwrap().statusCode = 401;
    response
        .head
        .as_mut()
        .unwrap()
        .headers
        .push(("mcp-session-id".into(), "untrusted-error-session".into()));
    let host = ResponseHost::with(vec![response]);
    let mut session = session(host.clone());
    session.sessionId = Some("valid-session".into());
    let error = sendJsonRpc(&mut session, request(7), Some(7), 1000)
        .await
        .unwrap_err();
    assert!(error.contains("status 401"), "{error}");
    assert!(error.contains("authentication"), "{error}");
    assert_eq!(session.sessionId.as_deref(), Some("valid-session"));
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn sessionAndNegotiatedVersionSurviveIncrementalHandshake() {
    let mut initialize = ScriptedResponse::response(
        "text/event-stream",
        "data: {\"id\":2,\"result\":{\"protocolVersion\":\"2025-03-26\"}}\n\n",
    );
    initialize
        .head
        .as_mut()
        .unwrap()
        .headers
        .push(("MCP-Session-ID".into(), "new-session".into()));
    let mut notification = ScriptedResponse::response("", "");
    notification.head.as_mut().unwrap().statusCode = 202;
    let tools = ScriptedResponse::response(
        "application/json",
        "{\"id\":3,\"result\":{\"tools\":[{\"name\":\"echo\"}]}}",
    );
    let mut no_events = ScriptedResponse::response("", "");
    no_events.head.as_mut().unwrap().statusCode = 405;
    let host = ResponseHost::with(vec![legacyRejection(), initialize, notification, no_events, tools]);
    let service = RegisteredService {
        name: "fixture".into(),
        serviceType: "remote".into(),
        command: String::new(),
        args: Vec::new(),
        cwd: None,
        endpoint: Some("https://test.invalid/mcp".into()),
        remoteTransport: Some(RemoteTransport::StreamableHttp),
        bearerToken: Some("fixture-token".into()),
        headers: BTreeMap::from([("X-Api-Key".into(), "fixture-key".into())]),
        description: String::new(),
        env: BTreeMap::new(),
        startupGate: Arc::new(tokio::sync::Mutex::new(())),
    };
    let active = startRemoteServiceSession(
        host.clone(),
        &service,
        &StartupDeadline::new(testScheduler(), 1000).unwrap(),
    )
    .await
    .unwrap();
    assert!(active.ready);
    assert_eq!(active.tools[0]["name"], "echo");
    let requests = host.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert_eq!(requests[3].method, "GET");
    let initialize: Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert_eq!(initialize["params"]["protocolVersion"], "2025-11-25");
    assert!(!requests[1].headers.iter().any(|(key, _)| key == "mcp-protocol-version"));
    for (index, request) in requests.iter().enumerate() {
        assert!(request
            .headers
            .iter()
            .any(|(key, value)| key == "authorization" && value == "Bearer fixture-token"));
        assert!(request
            .headers
            .iter()
            .any(|(key, value)| key == "x-api-key" && value == "fixture-key"));
        if index > 1 {
            assert!(request
                .headers
                .iter()
                .any(|(key, value)| key == "mcp-session-id" && value == "new-session"));
            assert!(request
                .headers
                .iter()
                .any(|(key, value)| key == "mcp-protocol-version" && value == "2025-03-26"));
        }
    }
    drop(active);
    assert_eq!(host.cancelled.lock().unwrap().len(), 5);
}

/// Equivalent aliases preserve a stateless session; invalid replacement never cancels it.
#[tokio::test]
async fn stateless_alias_registration_preserves_session_and_failure_state() {
    let init = ScriptedResponse::response("application/json", "{\"id\":2,\"result\":{\"protocolVersion\":\"2024-11-05\"}}");
    let mut notification = ScriptedResponse::response("", "");
    notification.head.as_mut().unwrap().statusCode = 202;
    let mut noEvents = ScriptedResponse::response("", "");
    noEvents.head.as_mut().unwrap().statusCode = 405;
    let tools = ScriptedResponse::response("application/json", "{\"id\":3,\"result\":{\"tools\":[{\"name\":\"echo\"}]}}");
    let mut failedCall = ScriptedResponse::response("text/plain", "session expired");
    failedCall.head.as_mut().unwrap().statusCode = 404;
    let host = ResponseHost::with(vec![legacyRejection(), init, notification, noEvents, tools, failedCall]);
    let context = super::super::startup_tests::testOwnerContext().withHostRuntimeTaskSchedulerHost(testScheduler()).withHttpHost(host.clone());
    let bridge = MCPBridge::getInstance(&context);
    let name = uuid::Uuid::new_v4().to_string();
    let register = |transport: Option<&str>| bridge.registerRemoteMcpService(name.clone(), "https://test.invalid/mcp".into(),
        transport.map(str::to_owned), None, None, BTreeMap::new());
    assert_eq!(register(Some("streamable_http"))["success"], true);
    assert_eq!(bridge.spawnMcpService(&context, &name, Some(1000)).await["success"], true);
    for alias in [None, Some("http"), Some("streamableHttp"), Some(" httpStream "), Some("streamable-http")] {
        assert_eq!(register(alias)["success"], true);
        assert!(bridge.getServiceInfo(&name).unwrap().ready);
    }
    assert_eq!(host.requests.lock().unwrap().len(), 5);
    assert_eq!(register(Some("unknown"))["success"], false);
    assert!(bridge.getServiceInfo(&name).unwrap().ready);
    assert_eq!(host.requests.lock().unwrap().len(), 5);
    for request in host.requests.lock().unwrap().iter() {
        assert!(!request.headers.iter().any(|(key, _)| key == "mcp-session-id"));
    }
    assert_eq!(bridge.callTool(&name, "echo", json!({})).await["success"], false);
    let failed = bridge.getServiceInfo(&name).unwrap();
    assert!(!failed.ready);
    assert!(failed.runtimeState().starts_with("error:"));
    assert!(failed.lastError.unwrap().contains("404"));
    bridge.unregisterMcpService(&name);
    assert_eq!(host.requests.lock().unwrap().len(), 6, "failed tool calls must never be replayed");
}

/// Receives accepted requests on the already open GET channel without a second POST.
#[tokio::test]
async fn acceptedToolResultArrivesOnServerEvents() {
    let events = ScriptedResponse::response(
        "text/event-stream",
        concat!(
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n",
        "data: {\"id\":99,\"result\":{}}\n\n",
        "data: {\"id\":7,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"异步结果\"}]}}\n\n"
    ),
    );
    let mut accepted = ScriptedResponse::response("", "");
    accepted.head.as_mut().unwrap().statusCode = 202;
    let host = ResponseHost::with(vec![events, accepted]);
    let mut session = session(host.clone());
    let deadline = StartupDeadline::new(testScheduler(), 1000).unwrap();
    connectServerEvents(&mut session, &deadline);
    let result = sendJsonRpc(&mut session, request(7), Some(7), 1000)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result["result"]["content"][0]["text"], "异步结果");
    assert_eq!(
        host.requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.method.as_str())
            .collect::<Vec<_>>(),
        ["GET", "POST"]
    );
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
    drop(session);
    assert_eq!(host.cancelled.lock().unwrap().len(), 2);
}

/// Confirms a priming event resumes POST and GET streams without replaying the tool.
#[tokio::test]
async fn disconnectedResultResumesFromEventId() {
    for accepted in [false, true] {
        let mut priming = ScriptedResponse::response("text/event-stream", "id: result-cursor\r\ndata:\r\n\r\n");
        priming.closed = Some(Ok(()));
        let resumed = ScriptedResponse::response(
            "text/event-stream", "data: {\"id\":7,\"result\":{\"text\":\"resumed\"}}\n\n",
        );
        let responses = if accepted {
            let mut acknowledgement = ScriptedResponse::response("", "");
            acknowledgement.head.as_mut().unwrap().statusCode = 202;
            vec![priming, acknowledgement, resumed]
        } else {
            vec![priming, resumed]
        };
        let host = ResponseHost::with(responses);
        let mut session = session(host.clone());
        session.sessionId = Some("fixture-session".into());
        session.protocolVersion = Some("2025-11-25".into());
        session.headers.insert("authorization".into(), "Bearer fixture-token".into());
        if accepted {
            connectServerEvents(&mut session, &StartupDeadline::new(testScheduler(), 1000).unwrap());
        }
        let response = sendJsonRpc(&mut session, request(7), Some(7), 1000)
            .await.unwrap().unwrap();
        assert_eq!(response["result"]["text"], "resumed");
        let requests = host.requests.lock().unwrap();
        assert_eq!(requests.iter().filter(|request| request.method == "POST").count(), 1);
        let resume = requests.last().unwrap();
        assert_eq!(resume.method, "GET");
        for (name, value) in [
            ("last-event-id", "result-cursor"),
            ("mcp-session-id", "fixture-session"),
            ("mcp-protocol-version", "2025-11-25"),
            ("authorization", "Bearer fixture-token"),
        ] {
            assert!(resume.headers.iter().any(|(key, header)| key == name && header == value));
        }
    }
}

/// Rejects unsupported or absent protocol versions before sending initialized or listing tools.
#[tokio::test]
async fn invalidNegotiationStopsRemoteStartup() {
    for result in [json!({}), json!({"protocolVersion": "2030-01-01"})] {
        let body = json!({"id": 2, "result": result}).to_string();
        let host = ResponseHost::with(vec![legacyRejection(), ScriptedResponse::response("application/json", &body)]);
        let mut active = ActiveService {
            stateless: false,
            scheduler: testScheduler(),
            process: None,
            remote: Some(session(host.clone())),
            requestId: 0,
            tools: Vec::new(),
            ready: false,
            logs: String::new(),
        };
        assert!(initializeRemoteService(&mut active, &StartupDeadline::new(testScheduler(), 1000).unwrap()).await.is_err());
        assert!(!active.ready);
        assert_eq!(host.requests.lock().unwrap().len(), 2);
    }
}

/// Preserves the deadline and releases both streams when an accepted result never arrives.
#[tokio::test]
async fn acceptedResultTimeoutDoesNotReplayTheTool() {
    let events = ScriptedResponse::response("text/event-stream", ": heartbeat\n\n");
    let mut accepted = ScriptedResponse::response("", "");
    accepted.head.as_mut().unwrap().statusCode = 202;
    let host = ResponseHost::with(vec![events, accepted]);
    let mut session = session(host.clone());
    connectServerEvents(
        &mut session,
        &StartupDeadline::new(testScheduler(), 1000).unwrap(),
    );
    let error = sendJsonRpc(&mut session, request(7), Some(7), 25)
        .await
        .unwrap_err();
    assert!(error.contains("timed out"), "{error}");
    assert_eq!(host.requests.lock().unwrap().len(), 2);
    drop(session);
    assert_eq!(host.cancelled.lock().unwrap().len(), 2);
}

/// Discovers all remote tools with cursor parameters and unique JSON-RPC request ids.
#[tokio::test]
async fn remoteToolsFollowEveryPage() {
    let init = ScriptedResponse::response(
        "application/json",
        "{\"id\":2,\"result\":{\"protocolVersion\":\"2025-03-26\"}}",
    );
    let mut notification = ScriptedResponse::response("", "");
    notification.head.as_mut().unwrap().statusCode = 202;
    let mut no_events = ScriptedResponse::response("", "");
    no_events.head.as_mut().unwrap().statusCode = 405;
    let first = ScriptedResponse::response(
        "application/json",
        "{\"id\":3,\"result\":{\"tools\":[{\"name\":\"first\"}],\"nextCursor\":\"page2\"}}",
    );
    let second = ScriptedResponse::response(
        "application/json",
        "{\"id\":4,\"result\":{\"tools\":[{\"name\":\"second\"}]}}",
    );
    let host = ResponseHost::with(vec![legacyRejection(), init, notification, no_events, first, second]);
    let mut active = ActiveService {
        stateless: false,
        scheduler: testScheduler(),
        process: None,
        remote: Some(session(host.clone())),
        requestId: 0,
        tools: Vec::new(),
        ready: false,
        logs: String::new(),
    };
    initializeRemoteService(
        &mut active,
        &StartupDeadline::new(testScheduler(), 1000).unwrap(),
    )
    .await
    .unwrap();
    assert!(active.ready);
    assert_eq!(
        active
            .tools
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    let requests = host.requests.lock().unwrap();
    let last: Value = serde_json::from_slice(&requests.last().unwrap().body).unwrap();
    assert_eq!(last["params"]["cursor"], "page2");
    assert_eq!(last["id"], 4);
}

/// Verifies the shared SSE parser on POST responses with split multibyte text and delimiters.
#[tokio::test]
async fn eventReaderAcceptsLfCrLfAndCrAcrossChunkBoundaries() {
    for newline in ["\n", "\r\n", "\r"] {
        let wire = format!("data: {{\"id\":7,\"result\":{{\"text\":\"中文\"}}}}{newline}{newline}");
        let mut scripted = ScriptedResponse::response("text/event-stream", "");
        scripted.chunks = wire.bytes().map(|byte| vec![byte]).collect();
        let host = ResponseHost::with(vec![scripted]);
        let result = sendJsonRpc(&mut session(host), request(7), Some(7), 1000)
            .await.unwrap().unwrap();
        assert_eq!(result["result"]["text"], "中文");
    }
}

#[test]
fn decoderRejectsOversizedOrMismatchedResponses() {
    let mut decoder = ResponseDecoder::new(7);
    assert!(decoder
        .push(&vec![b' '; MAX_RESPONSE_BYTES + 1])
        .unwrap_err()
        .contains("16 MiB"));
    let mut decoder = ResponseDecoder::new(7);
    assert!(decoder
        .push(b"{\"id\":8,\"result\":{}}")
        .unwrap_err()
        .contains("does not match"));
}

#[tokio::test]
async fn streamedNotificationsDoNotRequireBodyOrEof() {
    let host = ResponseHost::with(vec![ScriptedResponse::response("application/json", "")]);
    assert!(sendRemoteJsonRpc(
        &mut session(host.clone()),
        json!({"method":"notifications/initialized"}),
        None,
        1000
    )
    .await
    .unwrap()
    .is_none());
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn droppedPendingResponseCancelsItsHostStream() {
    let host = ResponseHost::with(vec![ScriptedResponse::response(
        "application/json",
        "{\"id\":7",
    )]);
    let mut session = session(host.clone());
    let mut future = Box::pin(sendJsonRpc(&mut session, request(7), Some(7), 1000));
    assert!(futures_util::poll!(&mut future).is_pending());
    drop(future);
    assert_eq!(host.cancelled.lock().unwrap().len(), 1);
}

/// Exercises real bridge registration and header generation over chunked JSON and SSE responses.
#[tokio::test]
async fn statelessHttpMirrorsOnlyDeclaredArguments() {
    let mut discover = ScriptedResponse::response("application/json", &json!({
        "id":1,"result":{"resultType":"complete","supportedVersions":[STATELESS_VERSION],"capabilities":{"tools":{}}}
    }).to_string());
    discover
        .head
        .as_mut()
        .unwrap()
        .headers
        .push(("Mcp-Session-Id".into(), "ignore".into()));
    let tools = ScriptedResponse::response(
        "application/json",
        &json!({
            "id":2,"result":{"resultType":"complete","tools":[
                {"name":"查询","inputSchema":{"type":"object","properties":{
                    "a":{"type":"object","properties":{"region":{"type":"string","x-mcp-header":"Region"}}},
                    "id":{"type":"integer","x-mcp-header":"Number"},
                    "visible":{"type":"boolean","x-mcp-header":"Visible"},
                    "empty":{"type":"string","x-mcp-header":"Empty"}
                }}},
                {"name":"invalid","inputSchema":{"type":"object","properties":{
                    "x":{"type":"string","x-mcp-header":"Tag"},
                    "y":{"type":"string","x-mcp-header":"tag"}
                }}}
            ]}
        })
        .to_string(),
    );
    // The rejected argument consumes request ID 3 before any HTTP stream opens.
    let mut call = ScriptedResponse::response(
        "text/event-stream",
        "data: {\"id\":4,\"result\":{\"resultType\":\"complete\",\"content\":[]}}\n\n",
    );
    call.closed = Some(Ok(()));
    let host = ResponseHost::with(vec![discover, tools, call]);
    let context = super::super::startup_tests::testOwnerContext()
        .withHostRuntimeTaskSchedulerHost(testScheduler())
        .withHttpHost(host.clone());
    let bridge = MCPBridge::getInstance(&context);
    let name = uuid::Uuid::new_v4().to_string();
    let register = || {
        bridge.registerRemoteMcpService(
            name.clone(),
            "https://test.invalid/mcp".into(),
            None,
            None,
            Some("fixture".into()),
            BTreeMap::from([
                ("Mcp-Method".into(), "forged".into()),
                ("Mcp-Session-Id".into(), "stale".into()),
            ]),
        )
    };
    assert_eq!(register()["success"], true);
    let started = bridge.spawnMcpService(&context, &name, Some(2000)).await;
    assert_eq!(started["success"], true, "{started}");
    let args = json!({"a":{"region":"Hello, 世界"},"id":-7,"visible":false,"empty":null,"private":"omit"});
    let invalid = bridge
        .callTool(&name, "查询", json!({"id":9007199254740992_i64}))
        .await;
    assert_eq!(invalid["success"], false);
    assert!(bridge.getServiceInfo(&name).unwrap().active);
    let response = bridge.callTool(&name, "查询", args.clone()).await;
    assert_eq!(response["success"], true, "{response}");
    assert_eq!(register()["success"], true);
    assert!(bridge.getServiceInfo(&name).unwrap().ready);
    bridge.unregisterMcpService(&name);
    let requests = host.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    for (request, method) in requests
        .iter()
        .zip(["server/discover", "tools/list", "tools/call"])
    {
        assert_eq!(request.method, "POST");
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let headers: BTreeMap<_, _> = request.headers.iter().cloned().collect();
        assert_eq!(headers.len(), request.headers.len());
        assert_eq!(headers["mcp-method"], method);
        assert_eq!(body["method"], method);
        assert_eq!(headers["authorization"], "Bearer fixture");
        assert_eq!(
            body["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
            headers["mcp-protocol-version"]
        );
        assert_eq!(headers["mcp-protocol-version"], "2026-07-28");
        assert!(!headers.contains_key("mcp-session-id"));
        if method == "tools/call" {
            assert_eq!(body["params"]["arguments"], args);
            assert_eq!(headers["mcp-name"], "=?base64?5p+l6K+i?=");
            assert_eq!(headers["mcp-param-region"], "=?base64?SGVsbG8sIOS4lueVjA==?=");
            assert_eq!(headers["mcp-param-number"], "-7");
            assert_eq!(headers["mcp-param-visible"], "false");
            assert_eq!(headers.keys().filter(|h| h.starts_with("mcp-param-")).count(), 3);
        } else {
            assert!(!headers.contains_key("mcp-name"));
        }
    }
}

/// Invalid annotations never become callable HTTP tools, even inside an array or composite.
#[test]
fn invalidHeaderSchemasAreExcluded() {
    let mut tools: Vec<_> = [
        json!({"type":"number","x-mcp-header":"n"}),
        json!({"type":"string","x-mcp-header":"n\r\nx"}),
        json!({"items":{"type":"string","x-mcp-header":"n"}}),
        json!({"oneOf":[{"type":"string","x-mcp-header":"n"}]}),
    ]
    .into_iter()
    .map(|prop| json!({"name":"bad","inputSchema":{"properties":{"a":prop}}}))
    .collect();
    assert!(bindToolHeaders(&mut tools).is_empty());
    assert!(tools.is_empty());
    assert_eq!(
        headerValue("=?base64?literal?="),
        "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="
    );
    assert_eq!(headerValue(" padded "), "=?base64?IHBhZGRlZCA=?=");
}

/// A broken stateless stream never opens a legacy GET, even when it supplied an event ID.
#[tokio::test]
async fn statelessHttpCannotResumeEvents() {
    let mut partial = ScriptedResponse::response("text/event-stream", "id: cursor\ndata: {}\n\n");
    partial.closed = Some(Ok(()));
    let host = ResponseHost::with(vec![partial]);
    let mut remote = session(host.clone());
    remote.protocolVersion = Some(STATELESS_VERSION.into());
    assert!(sendJsonRpc(&mut remote, request(1), Some(1), 1000).await.is_err());
    assert_eq!(host.requests.lock().unwrap().len(), 1);
}

/// HTTP rejections with no response body and JSON-RPC method errors select the same handshake.
#[tokio::test]
async fn discoveryRecognizesLegacyHttpEndpoints() {
    for status in [200, 400, 404, 405] {
        let mut rejection = if status == 200 {
            ScriptedResponse::response("application/json",
                r#"{"id":1,"error":{"code":-32601,"message":"method not found"}}"#)
        } else {
            ScriptedResponse::response("", "")
        };
        rejection.head.as_mut().unwrap().statusCode = status;
        rejection.closed = Some(Ok(()));
        let host = ResponseHost::with(vec![rejection]);
        let mut active = ActiveService {
            stateless: false,
            scheduler: testScheduler(),
            process: None,
            remote: Some(session(host.clone())),
            requestId: 0,
            tools: Vec::new(),
            ready: false,
            logs: String::new(),
        };
        let deadline = StartupDeadline::new(testScheduler(), 1000).unwrap();
        assert!(!discoverProtocol(&mut active, &deadline).await.unwrap());
        assert!(active.remote.as_ref().unwrap().protocolVersion.is_none());
        let requests = host.requests.lock().unwrap();
        let probe: Value = serde_json::from_slice(&requests[0].body).unwrap();
        assert_eq!(probe["method"], "server/discover");
    }
}

/// Modern protocol errors, authentication and upstream failures never initiate a handshake.
#[tokio::test]
async fn discoveryErrorsDoNotReplayAgainstLegacy() {
    for (status, code) in [(400, -32020), (400, -32021), (400, -32022), (401, -32000), (403, -32000), (500, -32000)] {
        let mut error = ScriptedResponse::response("application/json",
            &json!({"id":null,"error":{"code":code,"message":"rejected"}}).to_string());
        error.head.as_mut().unwrap().statusCode = status;
        let host = ResponseHost::with(vec![error]);
        let mut active = ActiveService {
            stateless: false,
            scheduler: testScheduler(),
            process: None,
            remote: Some(session(host.clone())),
            requestId: 0,
            tools: Vec::new(),
            ready: false,
            logs: String::new(),
        };
        let deadline = StartupDeadline::new(testScheduler(), 1000).unwrap();
        let failure = initializeRemoteService(&mut active, &deadline).await.unwrap_err();
        let expected = if status == 400 { code } else { status };
        assert!(failure.contains(&expected.to_string()), "{failure}");
        assert_eq!(host.requests.lock().unwrap().len(), 1);
        assert!(!active.ready);
    }
}

/// A timed-out tool call keeps the HTTP session ready and the next call completes without re-handshake.
#[tokio::test]
async fn toolCallTimeoutKeepsSessionReadyForNextCall() {
    let stalled = ScriptedResponse {
        head: Some(HttpResponseHead {
            finalUrl: "https://test.invalid/mcp".into(),
            statusCode: 200,
            statusMessage: "OK".into(),
            headers: vec![("Content-Type".into(), "application/json".into())],
        }),
        chunks: Vec::new(),
        closed: None,
    };
    let ok = ScriptedResponse::response("application/json",
        &json!({"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"ok after timeout"}]}}).to_string());
    let host = ResponseHost::with(vec![stalled, ok]);
    let mut active = ActiveService {
        stateless: false,
        scheduler: testScheduler(),
        process: None,
        remote: Some(session(host.clone())),
        requestId: 0,
        tools: Vec::new(),
        ready: true,
        logs: String::new(),
    };

    let err = inputs::call(&mut active, "srv", "slow", json!({}), 30, None).await.unwrap_err();
    assert!(err.contains("timed out"), "{err}");
    assert!(err.contains("do NOT immediately retry"), "{err}");
    assert!(active.ready, "a request timeout must not mark the session not ready");

    let result = inputs::call(&mut active, "srv", "echo", json!({}), 1000, None).await.unwrap();
    assert_eq!(result["content"][0]["text"], "ok after timeout");
    assert!(active.ready);
    assert_eq!(host.requests.lock().unwrap().len(), 2, "no extra initialize or replay requests");
}

/// Fatal HTTP errors (such as expired sessions) still invalidate the remote session.
#[tokio::test]
async fn toolCallSessionFailureStillInvalidatesSession() {
    let mut gone = ScriptedResponse::response("text/plain", "session expired");
    gone.head.as_mut().unwrap().statusCode = 404;
    let host = ResponseHost::with(vec![gone]);
    let mut active = ActiveService {
        stateless: false,
        scheduler: testScheduler(),
        process: None,
        remote: Some(session(host)),
        requestId: 0,
        tools: Vec::new(),
        ready: true,
        logs: String::new(),
    };

    let err = inputs::call(&mut active, "srv", "slow", json!({}), 1000, None).await.unwrap_err();
    assert!(err.contains("404"), "{err}");
    assert!(!active.ready, "session-not-found errors must still force a reconnect");
}

/// Exercises the production HTTP Host against tools/tests/fixtures/mcp_mrtr_server.mjs.
#[tokio::test]
#[ignore = "requires the official MCP SDK fixture and OPERIT_MCP_TEST_URL"]
async fn officialSdkMultiRoundTrip() {
    struct TestInputs;
    #[async_trait::async_trait]
    impl McpInputHandler for TestInputs {
        /// Offers the three core input methods.
        fn capabilities(&self) -> Value {
            json!({"roots":{},"elicitation":{"form":{}},"sampling":{}})
        }

        /// Supplies deterministic choices in place of the user and model.
        async fn respond(&self, server: &str, method: &str, params: &Value) -> Result<Value, String> {
            assert_eq!(server, "sdk");
            match method {
                "elicitation/create" => {
                    assert_eq!(params["message"], "Choose a room");
                    Ok(json!({"action":"accept","content":{"kind":"double"}}))
                }
                "roots/list" => Ok(json!({"roots":[{"uri":"file:///example"}]})),
                "sampling/createMessage" => {
                    assert_eq!(params["messages"][0]["content"]["text"], "Hangzhou");
                    Ok(json!({"role":"assistant","model":"fixture","content":{"type":"text","text":"visit Hangzhou"},"stopReason":"endTurn"}))
                }
                _ => panic!("unexpected input: {method}"),
            }
        }
    }
    let endpoint = std::env::var("OPERIT_MCP_TEST_URL").unwrap();
    assert_eq!(Url::parse(&endpoint).unwrap().host_str(), Some("127.0.0.1"));
    let context = super::super::startup_tests::testOwnerContext()
        .withHostRuntimeTaskSchedulerHost(testScheduler())
        .withHttpHost(Arc::new(operit_host_native_http::NativeHttpHost::new()));
    let bridge = MCPBridge::getInstance(&context);
    let registered = bridge.registerRemoteMcpService("sdk".into(), endpoint, None, None, None, BTreeMap::new());
    assert_eq!(registered["success"], true, "{registered}");
    let start = bridge.spawnMcpService(&context, "sdk", Some(10000)).await;
    assert_eq!(start["success"], true, "{start}");
    let reply = bridge.callToolWithInputs("sdk", "plan", json!({"city":"Hangzhou"}), Some(&TestInputs)).await;
    bridge.unregisterMcpService("sdk");
    assert_eq!(reply["result"]["content"][0]["text"], "complete Hangzhou", "{reply}");
}
