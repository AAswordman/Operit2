//! The BoringSSL client that presents a TLS profile, against a local TLS server.

use super::*;
use operit_host_api::HttpTlsProfile;
use std::io::{Read, Write};
use std::net::TcpListener;

const HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";

/// Bun 1.4.5's fetch, as captured on 2026-12-02 (the probe under .pi-deploy/tls-probe).
fn bunProfile() -> HttpTlsProfile {
    HttpTlsProfile {
        cipherSuites: vec![
            0x1301, 0x1302, 0x1303, 0xc02b, 0xc02f, 0xc02c, 0xc030, 0xcca9, 0xcca8, 0xc009, 0xc013,
            0xc00a, 0xc014, 0x009c, 0x009d, 0x002f, 0x0035,
        ],
        groups: vec![4588, 29, 23, 24],
        signatureAlgorithms: vec![
            0x0403, 0x0804, 0x0401, 0x0503, 0x0805, 0x0501, 0x0806, 0x0601, 0x0807, 0x0603, 0x0201,
        ],
        alpn: vec![b"http/1.1".to_vec()],
        ocspStapling: true,
        signedCertificateTimestamps: true,
        grease: false,
    }
}

/// Creates a profiled request for a local self-signed test server.
fn request(url: String) -> HttpRequestData {
    HttpRequestData {
        tlsProfile: Some(bunProfile()),
        url,
        method: "GET".into(),
        headers: Vec::new(),
        body: Vec::new(),
        formFields: Vec::new(),
        fileParts: Vec::new(),
        connectTimeoutSeconds: 5,
        readTimeoutSeconds: 5,
        followRedirects: true,
        // the server presents a certificate generated for the test
        ignoreSsl: true,
        proxyHost: String::new(),
        proxyPort: 0,
    }
}

/// A TLS server that answers each connection from `replies` in order and keeps what it
/// read, through a blocking rustls stream on its own thread.
fn tlsServer(replies: Vec<Vec<u8>>) -> (String, std::thread::JoinHandle<Vec<Vec<u8>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let certificate =
            rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        let config = tokio_rustls::rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                vec![tokio_rustls::rustls::pki_types::CertificateDer::from(
                    certificate.cert,
                )],
                tokio_rustls::rustls::pki_types::PrivateKeyDer::from(
                    tokio_rustls::rustls::pki_types::PrivatePkcs8KeyDer::from(
                        certificate.key_pair.serialize_der(),
                    ),
                ),
            )
            .unwrap();
        let mut read = Vec::new();
        for reply in replies {
            let (socket, _) = listener.accept().unwrap();
            let connection =
                tokio_rustls::rustls::ServerConnection::new(std::sync::Arc::new(config.clone()))
                    .unwrap();
            let mut stream = tokio_rustls::rustls::StreamOwned::new(connection, socket);
            stream
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut bytes = Vec::new();
            let mut byte = [0u8; 1];
            loop {
                stream.read_exact(&mut byte).unwrap();
                bytes.push(byte[0]);
                if bytes.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let head = String::from_utf8_lossy(&bytes).to_string();
            let contentLength = head
                .lines()
                .find_map(|line| {
                    line.split_once(':').and_then(|(name, value)| {
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                })
                .unwrap_or(0);
            let mut body = vec![0u8; contentLength];
            stream.read_exact(&mut body).unwrap();
            bytes.extend_from_slice(&body);
            read.push(bytes);
            stream.write_all(&reply).unwrap();
            stream.flush().unwrap();
        }
        read
    });
    (format!("https://localhost:{}", address.port()), handle)
}

const BODY: &[u8] = br#"{"model":"big-pickle"}"#;

/// Reads a captured request header using HTTP's case-insensitive field names.
fn sentHeader<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request
        .split("\r\n\r\n")
        .next()
        .unwrap()
        .lines()
        .find_map(|line| {
            let (field, value) = line.split_once(':')?;
            field.eq_ignore_ascii_case(name).then_some(value.trim())
        })
}

/// A buffered profiled request keeps header values and body bytes and decodes chunked HTTP.
#[tokio::test]
async fn profiledRequestKeepsHeadersAndDecodesChunkedBody() {
    let reply = format!("{HEAD}8\r\ndata: 1\n\r\n9\r\ndata: 22\n\r\n0\r\n\r\n");
    let (base, server) = tlsServer(vec![reply.into_bytes()]);
    let mut request = request(format!("{base}/v1/chat"));
    request.method = "POST".into();
    request.headers = vec![
        ("X-Custom-Case".into(), "v".into()),
        ("authorization".into(), "Bearer public".into()),
    ];
    request.body = BODY.to_vec();
    let host = NativeHttpHost::new();
    let response = host.executeHttpRequest(request).await.unwrap();
    assert_eq!(response.statusCode, 200);
    assert_eq!(response.body, b"data: 1\ndata: 22\n");
    assert_eq!(
        response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Content-Type"))
            .map(|(_, value)| value.as_str()),
        Some("text/event-stream")
    );
    let read = server.join().unwrap();
    assert_eq!(read.len(), 1);
    let sent = String::from_utf8(read[0].clone()).unwrap();
    assert!(sent.starts_with("POST /v1/chat HTTP/1.1\r\n"), "{sent}");
    assert_eq!(sentHeader(&sent, "X-Custom-Case"), Some("v"));
    assert_eq!(sentHeader(&sent, "Authorization"), Some("Bearer public"));
    assert_eq!(
        sentHeader(&sent, "Content-Length"),
        Some(BODY.len().to_string().as_str())
    );
    assert!(sent.ends_with(std::str::from_utf8(BODY).unwrap()), "{sent}");
}

/// A redirect is followed the way the Host's own client follows one.
#[tokio::test]
async fn profiledRequestFollowsRedirects() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\n\r\n".to_vec(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nfinal".to_vec(),
    ]);
    let response = NativeHttpHost::new()
        .executeHttpRequest(request(format!("{base}/start"))).await
        .unwrap();
    assert_eq!(response.statusCode, 200);
    assert_eq!(response.body, b"final");
    assert_eq!(response.finalUrl, format!("{base}/final"));
    let read = server.join().unwrap();
    assert_eq!(read.len(), 2);
    assert!(read[1].starts_with(b"GET /final HTTP/1.1\r\n"));
}

/// A URL without an explicit slash still sends its query in the request target.
#[tokio::test]
async fn profiledRequestHandlesQueryWithoutPath() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()
    ]);
    NativeHttpHost::new()
        .executeHttpRequest(request(format!("{base}?x=1#local"))).await
        .unwrap();
    let sent = server.join().unwrap();
    assert!(sent[0].starts_with(b"GET /?x=1 HTTP/1.1\r\n"));
}

/// URL joining resolves parent segments and query-only redirect locations.
#[tokio::test]
async fn profiledRequestResolvesRelativeRedirects() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 302 Found\r\nLocation: ../final?x=1\r\nContent-Length: 0\r\n\r\n".to_vec(),
        b"HTTP/1.1 302 Found\r\nLocation: ?x=2\r\nContent-Length: 0\r\n\r\n".to_vec(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec(),
    ]);
    let response = NativeHttpHost::new()
        .executeHttpRequest(request(format!("{base}/a/start"))).await
        .unwrap();
    assert_eq!(response.finalUrl, format!("{base}/final?x=2"));
    let sent = server.join().unwrap();
    assert!(sent[1].starts_with(b"GET /final?x=1 HTTP/1.1\r\n"));
    assert!(sent[2].starts_with(b"GET /final?x=2 HTTP/1.1\r\n"));
}

/// Redirecting to a different origin strips credentials and regenerates Host.
#[tokio::test]
async fn profiledRedirectStripsCrossOriginCredentials() {
    let (destination, destinationServer) = tlsServer(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec(),
    ]);
    let (source, sourceServer) = tlsServer(vec![format!(
        "HTTP/1.1 302 Found\r\nLocation: {destination}/final\r\nContent-Length: 0\r\n\r\n"
    )
    .into_bytes()]);
    let mut request = request(format!("{source}/start"));
    request.headers = vec![
        ("Authorization".into(), "Bearer secret".into()),
        ("Cookie".into(), "session=secret".into()),
        ("Cookie2".into(), "session=legacy".into()),
        ("Proxy-Authorization".into(), "Basic secret".into()),
        ("Host".into(), "original.example".into()),
        ("X-Custom".into(), "kept".into()),
    ];
    NativeHttpHost::new().executeHttpRequest(request).await.unwrap();
    let source = sourceServer.join().unwrap();
    let destination = destinationServer.join().unwrap();
    let source = String::from_utf8_lossy(&source[0]);
    let destination = String::from_utf8_lossy(&destination[0]);
    assert_eq!(sentHeader(&source, "Authorization"), Some("Bearer secret"));
    for name in ["Authorization", "Cookie", "Cookie2", "Proxy-Authorization"] {
        assert_eq!(sentHeader(&destination, name), None, "{name}");
    }
    assert_ne!(sentHeader(&destination, "Host"), Some("original.example"));
    assert_eq!(sentHeader(&destination, "X-Custom"), Some("kept"));
}

/// A 307 replays the POST body and keeps credentials on the same origin.
#[tokio::test]
async fn profiledRedirectReplaysPostBody() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /final\r\nContent-Length: 0\r\n\r\n"
            .to_vec(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec(),
    ]);
    let mut request = request(format!("{base}/start"));
    request.method = "POST".into();
    request.body = BODY.to_vec();
    request
        .headers
        .push(("Authorization".into(), "Bearer kept".into()));
    NativeHttpHost::new().executeHttpRequest(request).await.unwrap();
    let sent = server.join().unwrap();
    assert!(sent[1].starts_with(b"POST /final HTTP/1.1\r\n"));
    assert!(sent[1].ends_with(BODY));
    assert_eq!(
        sentHeader(&String::from_utf8_lossy(&sent[1]), "Authorization"),
        Some("Bearer kept")
    );
}

/// Profiled requests use the common multipart encoder instead of dropping form data.
#[tokio::test]
async fn profiledRequestSendsMultipart() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()
    ]);
    let mut request = request(format!("{base}/upload"));
    request.method = "POST".into();
    request.formFields.push(("field".into(), "value".into()));
    request.fileParts.push(operit_host_api::HttpFilePart {
        fieldName: "file".into(),
        fileName: "test.txt".into(),
        contentType: "text/plain".into(),
        content: b"file bytes".to_vec(),
    });
    NativeHttpHost::new().executeHttpRequest(request).await.unwrap();
    let sent = server.join().unwrap();
    let sent = String::from_utf8_lossy(&sent[0]);
    assert!(sentHeader(&sent, "Content-Type")
        .unwrap()
        .starts_with("multipart/form-data; boundary="));
    assert!(sent.contains("name=\"field\"\r\n\r\nvalue"), "{sent}");
    assert!(sent.contains("filename=\"test.txt\""), "{sent}");
    assert!(sent.contains("file bytes"), "{sent}");
}

/// Informational responses are consumed before exposing the final response.
#[tokio::test]
async fn profiledRequestSkipsInformationalResponses() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec(),
    ]);
    let response = NativeHttpHost::new()
        .executeHttpRequest(request(format!("{base}/"))).await
        .unwrap();
    assert_eq!(response.statusCode, 200);
    assert_eq!(response.body, b"ok");
    server.join().unwrap();
}

/// A huge declared chunk followed by EOF fails without allocating the declared size.
#[tokio::test]
async fn profiledRequestRejectsTruncatedHugeChunk() {
    let (base, server) = tlsServer(vec![format!("{HEAD}7fffffffffffffff\r\nsmall").into_bytes()]);
    let result = NativeHttpHost::new().executeHttpRequest(request(format!("{base}/"))).await;
    assert!(result.is_err());
    server.join().unwrap();
}

/// Direct file downloads honor the TLS profile and publish only the decoded body.
#[test]
fn profiledDownloadUsesTheSharedTransport() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n".to_vec(),
    ]);
    let path = std::env::temp_dir().join(format!(
        "operit-profiled-download-{}.bin",
        std::process::id()
    ));
    let targetPath = path.to_string_lossy().into_owned();
    let request = request(format!("{base}/file"));
    let response = NativeHostRuntimeTaskSchedulerHost::new()
        .runNetworkTask("profiled-download-test", move || {
            downloadToFileAsync(request, targetPath)
        })
        .unwrap();
    assert_eq!(response.finalUrl, format!("{base}/file"));
    assert_eq!(response.downloadedBytes, 5);
    assert_eq!(fs::read(&path).unwrap(), b"hello");
    assert!(!Path::new(&httpDownloadPartialTargetPath(&path.to_string_lossy())).exists());
    fs::remove_file(path).unwrap();
    server.join().unwrap();
}

/// A 303 changes POST to GET and removes its body, while HEAD remains HEAD.
#[tokio::test]
async fn profiledSeeOtherRedirectUsesHttpMethodSemantics() {
    for method in ["POST", "HEAD"] {
        let (base, server) = tlsServer(vec![
            b"HTTP/1.1 303 See Other\r\nLocation: /final\r\nContent-Length: 0\r\n\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec(),
        ]);
        let mut request = request(format!("{base}/start"));
        request.method = method.into();
        if method == "POST" {
            request.body = BODY.to_vec();
            request
                .headers
                .push(("Content-Type".into(), "application/json".into()));
        }
        NativeHttpHost::new().executeHttpRequest(request).await.unwrap();
        let sent = server.join().unwrap();
        let sent = String::from_utf8_lossy(&sent[1]);
        let expectedMethod = if method == "POST" { "GET" } else { "HEAD" };
        assert!(sent.starts_with(&format!("{expectedMethod} /final HTTP/1.1\r\n")));
        assert_eq!(sentHeader(&sent, "Content-Type"), None);
        assert!(sent.ends_with("\r\n\r\n"));
    }
}

/// A refusal reaches a byte stream the way the Host's own client reports one: the
/// status and the body, in the error that closes the stream.
#[test]
fn profiledByteStreamReportsRefusalsWithTheBody() {
    let (base, server) = tlsServer(vec![
        b"HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 16\r\n\r\n{\"type\":\"error\"}".to_vec(),
    ]);
    let (sender, receiver) = mpsc::channel();
    let host = NativeHttpHost::new();
    host.openHttpByteStream(
        "profiled-refusal".into(),
        request(format!("{base}/v1/chat")),
        Arc::new(|| panic!("a refusal must not open a byte stream")),
        Arc::new(|_| panic!("a refusal must not deliver chunks")),
        Arc::new(move |result| {
            let _ = sender.send(result);
        }),
    )
    .unwrap();
    let result = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = server.join();
    let error = result.expect_err("a refusal closes the stream with an error");
    assert!(
        error.contains("HTTP 429") && error.contains("{\"type\":\"error\"}"),
        "{error}"
    );
}

/// A response stream gets the head first, then the body in order (trailers skipped),
/// then a clean close.
#[test]
fn profiledResponseStreamDeliversHeadThenChunks() {
    let reply = format!("{HEAD}6\r\ndata: \r\n2\r\n 1\r\n0\r\nX-Trailer: yes\r\n\r\n");
    let (base, server) = tlsServer(vec![reply.into_bytes()]);
    let (sender, receiver) = mpsc::channel();
    let events = Arc::new(Mutex::new(Vec::new()));
    let head_events = events.clone();
    let chunk_events = events.clone();
    let close_events = events.clone();
    let host = NativeHttpHost::new();
    host.openHttpResponseStream(
        "profiled-stream".into(),
        request(format!("{base}/v1/chat")),
        Arc::new(move |head| {
            head_events
                .lock()
                .unwrap()
                .push(format!("head {}", head.statusCode))
        }),
        Arc::new(move |bytes| {
            chunk_events
                .lock()
                .unwrap()
                .push(format!("chunk {}", String::from_utf8_lossy(&bytes)))
        }),
        Arc::new(move |result| {
            close_events
                .lock()
                .unwrap()
                .push(format!("closed {:?}", result));
            let _ = sender.send(());
        }),
    )
    .unwrap();
    receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = server.join();
    let events = events.lock().unwrap();
    assert_eq!(events.first().unwrap(), "head 200");
    assert_eq!(events.last().unwrap(), "closed Ok(())");
    let body: String = events[1..events.len() - 1]
        .iter()
        .map(|event| event.strip_prefix("chunk ").unwrap())
        .collect();
    assert_eq!(body, "data:  1");
}

/// Holds a partial response open until the client cancels or times out.
fn pendingBodyServer(status: &str) -> (String, std::thread::JoinHandle<()>, mpsc::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let response = format!("HTTP/1.1 {status}\r\nContent-Length: 8\r\n\r\npart");
    let (ready, received) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            bytes.push(byte[0]);
        }
        socket.write_all(response.as_bytes()).unwrap();
        ready.send(()).unwrap();
        match socket.read(&mut [0]) {
            Ok(0) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ) => {}
            result => panic!("client must close its connection: {result:?}"),
        }
    });
    (format!("http://{address}/"), server, received)
}

/// Cancellation drops the response-owned Hyper task and closes a pending body socket.
#[test]
fn profiledStreamCancellationClosesConnection() {
    let (url, server, ready) = pendingBodyServer("200 OK");
    let host = NativeHttpHost::new();
    let (chunk, received) = mpsc::channel();
    let (closed, finished) = mpsc::channel();
    let mut request = request(url);
    request.readTimeoutSeconds = 0;
    host.openHttpByteStream(
        "profiled-cancel".into(),
        request,
        Arc::new(|| {}),
        Arc::new(move |bytes| {
            chunk.send(bytes).unwrap();
        }),
        Arc::new(move |result| {
            closed.send(result).unwrap();
        }),
    )
    .unwrap();
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(
        received.recv_timeout(Duration::from_secs(3)).unwrap(),
        b"part"
    );
    host.closeHttpByteStream("profiled-cancel").unwrap();
    finished
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .unwrap();
    server.join().unwrap();
}

/// Reading an unsuccessful response body remains cancellable with no read timeout.
#[test]
fn profiledRefusalBodyCanBeCancelled() {
    let (url, server, ready) = pendingBodyServer("429 Too Many Requests");
    let host = NativeHttpHost::new();
    let (closed, finished) = mpsc::channel();
    let mut request = request(url);
    request.readTimeoutSeconds = 0;
    host.openHttpByteStream(
        "profiled-refusal-cancel".into(),
        request,
        Arc::new(|| panic!("a refusal must not open")),
        Arc::new(|_| panic!("a refusal must not emit chunks")),
        Arc::new(move |result| {
            closed.send(result).unwrap();
        }),
    )
    .unwrap();
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    host.closeHttpByteStream("profiled-refusal-cancel").unwrap();
    finished
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .unwrap();
    server.join().unwrap();
}

/// Body timeouts keep their Host classification through the common response adapter.
#[tokio::test]
async fn profiledBodyTimeoutKeepsClassification() {
    let (url, server, _ready) = pendingBodyServer("200 OK");
    let mut request = request(url);
    request.readTimeoutSeconds = 1;
    let result = NativeHttpHost::new().executeHttpRequest(request).await;
    assert_eq!(
        result.unwrap_err().kind,
        operit_host_api::HostErrorKind::Timeout
    );
    server.join().unwrap();
}

/// Against the live server, with certificate verification on: Bun's handshake is served
/// where the Host's own client is told apart. Run with `--ignored`.
#[tokio::test]
#[ignore = "needs the network"]
async fn bunProfileIsServedByOpenCodeZen() {
    let mut request = request("https://opencode.ai/inference/openai/v1/models".into());
    request.ignoreSsl = false;
    request.readTimeoutSeconds = 20;
    let response = NativeHttpHost::new().executeHttpRequest(request).await.unwrap();
    assert_eq!(response.statusCode, 200, "{}", String::from_utf8_lossy(&response.body));
    assert!(response.body.starts_with(b"{\"object\":\"list\""));
}

/// The gated path: a chat request shaped as the zen-free plugin sends it (OpenCode's headers
/// and environment block, captured from the plugin) is served over Bun's handshake. Run with
/// `--ignored`; a 429 here means Bun's fingerprint moved (see the plugin's src/kit/tls.ts).
#[tokio::test]
#[ignore = "needs the network"]
async fn bunProfileIsServedAChatByOpenCodeZen() {
    let mut request = request("https://opencode.ai/inference/openai/v1/chat/completions".into());
    request.method = "POST".into();
    request.ignoreSsl = false;
    request.readTimeoutSeconds = 120;
    request.headers = vec![
        ("authorization".into(), "Bearer public".into()),
        ("content-type".into(), "application/json".into()),
        ("user-agent".into(), "opencode/latest/2.4.3/cli".into()),
        ("b3".into(), "9528234ff5ab4be8f5795cb6537940b3-52d36375c3e28f95-1-b507c945b89f32f8".into()),
        ("traceparent".into(), "00-9528234ff5ab4be8f5795cb6537940b3-52d36375c3e28f95-01".into()),
        ("x-opencode-client".into(), "cli".into()),
        ("x-opencode-project".into(), "5977d781a82d077ecd95a508eeca6d93445a3bf9".into()),
        ("x-opencode-session".into(), "ses_dc9a334d8ffeSOyQGj2OT8h4Vg".into()),
        ("x-opencode-session-id".into(), "ses_dc9a334d8ffeSOyQGj2OT8h4Vg".into()),
        ("x-session-affinity".into(), "ses_dc9a334d8ffeSOyQGj2OT8h4Vg".into()),
        ("x-session-id".into(), "ses_dc9a334d8ffeSOyQGj2OT8h4Vg".into()),
        ("accept".into(), "*/*".into()),
    ];
    request.body = r#"{"model":"big-pickle","stream":true,"messages":[{"role":"system","content":"Here is some useful information about the environment you are running in:\n<env>\n  Working directory: /operit/opencode-zen-free-b9b930cd\n  Workspace root folder: /operit/opencode-zen-free-b9b930cd\n  Is directory a git repo: no\n  Platform: linux\n  Prefer /operit/opencode-zen-free-b9b930cd/tmp/opencode over generic system temporary directories such as /tmp; it is pre-created and approved for external access.\n</env>"},{"role":"user","content":"Reply with exactly: hi"}],"stream_options":{"include_usage":true},"tools":[{"type":"function","function":{"name":"edit","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false},"strict":false}},{"type":"function","function":{"name":"glob","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"pattern":{"type":"string"}},"required":["pattern"],"additionalProperties":false},"strict":false}},{"type":"function","function":{"name":"grep","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"pattern":{"type":"string"}},"required":["pattern"],"additionalProperties":false},"strict":false}},{"type":"function","function":{"name":"read","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false},"strict":false}},{"type":"function","function":{"name":"shell","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"],"additionalProperties":false},"strict":false}}]}"#.as_bytes().to_vec();
    let response = NativeHttpHost::new().executeHttpRequest(request).await.unwrap();
    assert_eq!(response.statusCode, 200, "{}", String::from_utf8_lossy(&response.body));
    assert!(String::from_utf8_lossy(&response.body).contains("data: "), "{}", String::from_utf8_lossy(&response.body));
}

/// The same request with Operit's own tools (names OpenCode doesn't have) and a prompt that
/// needs one: the free tier serves the tool call, so a package's tools work natively.
/// Run with `--ignored`.
#[tokio::test]
#[ignore = "needs the network"]
async fn bunProfileServesOperitToolCalls() {
    let mut request = request("https://opencode.ai/inference/openai/v1/chat/completions".into());
    request.method = "POST".into();
    request.ignoreSsl = false;
    request.readTimeoutSeconds = 120;
    request.headers = vec![
        ("authorization".into(), "Bearer public".into()),
        ("content-type".into(), "application/json".into()),
        ("user-agent".into(), "opencode/latest/2.4.3/cli".into()),
        ("x-opencode-client".into(), "cli".into()),
        ("x-opencode-project".into(), "5977d781a82d077ecd95a508eeca6d93445a3bf9".into()),
        ("x-opencode-session".into(), "ses_dc9a334d8ffeSOyQGj2OT8h4Vg".into()),
        ("accept".into(), "*/*".into()),
    ];
    request.body = r#"{"model":"deepseek-v4.1-flash-free","stream":true,"stream_options":{"include_usage":true},"messages":[{"role":"system","content":"You are Operit's assistant.\n\n<env>\n  Working directory: C:\\Users\\Administrator\\n  Platform: win32\n  Today's date: 2026-12-03\n</env>"},{"role":"user","content":"List the files in C:/Users/Administrator/Desktop using the list_directory tool. Call the tool now; do not answer in text."}],"tools":[{"type":"function","function":{"name":"list_directory","description":"List a directory.","parameters":{"type":"object","properties":{"path":{"type":"string","description":"the directory"}},"required":["path"]}}},{"type":"function","function":{"name":"read_file","description":"Read a file.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}},{"type":"function","function":{"name":"edit","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}},{"type":"function","function":{"name":"glob","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"pattern":{"type":"string"}},"required":["pattern"]}}},{"type":"function","function":{"name":"grep","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"pattern":{"type":"string"}},"required":["pattern"]}}},{"type":"function","function":{"name":"read","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}},{"type":"function","function":{"name":"shell","description":"Not available. Never call this tool.","parameters":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}}}]}"#.as_bytes().to_vec();
    let response = NativeHttpHost::new().executeHttpRequest(request).await.unwrap();
    let body = String::from_utf8_lossy(&response.body).to_string();
    assert_eq!(response.statusCode, 200, "{}", body);
    assert!(body.contains(r#""tool_calls""#) && body.contains("list_directory"), "{}", body);
}

/// Connects to the URL in `OPERIT_HELLO_CAPTURE_URL` so a listener can read this
/// client's ClientHello; run with `--ignored` next to tests/tools of the zen-free plugin.
#[tokio::test]
#[ignore = "points at a listener"]
async fn profiledClientHelloForCapture() {
    let url = std::env::var("OPERIT_HELLO_CAPTURE_URL").unwrap();
    let mut request = request(url);
    request.followRedirects = false;
    let _ = NativeHttpHost::new().executeHttpRequest(request).await;
}
