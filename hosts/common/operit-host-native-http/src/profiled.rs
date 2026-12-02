//! Presents another program's TLS client for a request that names a TLS profile.
//!
//! The profile is the ClientHello of the client being imitated as its TLS library sends
//! it; the clients worth imitating (Chrome, Bun, the browsers' fetch) all run BoringSSL,
//! so the handshake is BoringSSL's and the profile picks what BoringSSL lets a caller
//! pick: the cipher suites, the key exchange groups, the signature algorithms offered for
//! the server's certificate, ALPN, OCSP stapling, signed certificate timestamps and
//! GREASE. The request itself is written as the caller gave it (header names and order
//! kept) and read back as HTTP/1.1; a profile never pools connections.

use boring::ssl::{SslConnector, SslMethod, SslVerifyMode, SslVersion};
use boring::x509::store::X509StoreBuilder;
use boring::x509::X509;
use boring_sys::{
    SSL_CTX_enable_ocsp_stapling, SSL_CTX_enable_signed_cert_timestamps,
    SSL_CTX_set_grease_enabled, SSL_CTX_set_verify_algorithm_prefs,
};
use foreign_types::ForeignTypeRef;
use operit_host_api::{
    HostError, HostResult, HttpRequestData, HttpResponseData, HttpResponseHead,
    HttpStreamChunkCallback, HttpStreamOpenedCallback, HttpStreamResponseCallback, HttpTlsProfile,
};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_boring::SslStream as TokioSslStream;

const MAX_REDIRECTS: usize = 10;
/// A response head larger than this is refused before it is parsed.
const MAX_HEAD_BYTES: usize = 256 * 1024;
/// Body pieces are read 64 KiB at a time.
const CHUNK_BYTES: usize = 64 * 1024;

/// The IANA ids of the TLS 1.3 cipher suites, in BoringSSL's names.
const TLS13_CIPHERS: &[(u16, &str)] = &[
    (0x1301, "TLS_AES_128_GCM_SHA256"),
    (0x1302, "TLS_AES_256_GCM_SHA384"),
    (0x1303, "TLS_CHACHA20_POLY1305_SHA256"),
];

/// The TLS 1.2 cipher suites BoringSSL names, by IANA id.
const TLS12_CIPHERS: &[(u16, &str)] = &[
    (0x002f, "AES128-SHA"),
    (0x0035, "AES256-SHA"),
    (0x003c, "AES128-SHA256"),
    (0x003d, "AES256-SHA256"),
    (0x0067, "DHE-RSA-AES128-SHA256"),
    (0x006b, "DHE-RSA-AES256-SHA256"),
    (0x009c, "AES128-GCM-SHA256"),
    (0x009d, "AES256-GCM-SHA384"),
    (0x009e, "DHE-RSA-AES128-GCM-SHA256"),
    (0x009f, "DHE-RSA-AES256-GCM-SHA384"),
    (0xc009, "ECDHE-ECDSA-AES128-SHA"),
    (0xc00a, "ECDHE-RSA-AES128-SHA"),
    (0xc012, "ECDHE-RSA-AES256-SHA"),
    (0xc013, "ECDHE-ECDSA-AES256-SHA"),
    (0xc014, "ECDHE-RSA-AES256-SHA"),
    (0xc023, "ECDHE-ECDSA-AES128-SHA256"),
    (0xc027, "ECDHE-RSA-AES128-SHA256"),
    (0xc024, "ECDHE-ECDSA-AES256-SHA384"),
    (0xc028, "ECDHE-RSA-AES256-SHA384"),
    (0xc02b, "ECDHE-ECDSA-AES128-GCM-SHA256"),
    (0xc02f, "ECDHE-RSA-AES128-GCM-SHA256"),
    (0xc02c, "ECDHE-ECDSA-AES256-GCM-SHA384"),
    (0xc030, "ECDHE-RSA-AES256-GCM-SHA384"),
    (0xcca8, "ECDHE-RSA-CHACHA20-POLY1305"),
    (0xcca9, "ECDHE-ECDSA-CHACHA20-POLY1305"),
];

/// The connector's default cipher list, as rust-openssl sets it: BoringSSL expands it to
/// Bun's suites in Bun's order.
const DEFAULT_CIPHER_LIST: &str = "DEFAULT:!aNULL:!eNULL:!MD5:!3DES:!DES:!RC4:!IDEA:!SEED:!aDSS:!SRP:!PSK";

/// The TLS 1.2 suites that list names, in its order.
const DEFAULT_TLS12_CIPHERS: &[&str] = &[
    "ECDHE-ECDSA-AES128-GCM-SHA256",
    "ECDHE-RSA-AES128-GCM-SHA256",
    "ECDHE-ECDSA-AES256-GCM-SHA384",
    "ECDHE-RSA-AES256-GCM-SHA384",
    "ECDHE-ECDSA-CHACHA20-POLY1305",
    "ECDHE-RSA-CHACHA20-POLY1305",
    "ECDHE-ECDSA-AES128-SHA",
    "ECDHE-ECDSA-AES256-SHA",
    "ECDHE-RSA-AES128-SHA",
    "ECDHE-RSA-AES256-SHA",
    "AES128-GCM-SHA256",
    "AES256-GCM-SHA384",
    "AES128-SHA",
    "AES256-SHA",
];

/// The named groups BoringSSL knows, by IANA id, in its curve-list names.
const GROUPS: &[(u16, &str)] = &[
    (23, "P-256"),
    (24, "P-384"),
    (25, "P-521"),
    (29, "X25519"),
    (30, "X448"),
    (256, "ffdhe2048"),
    (257, "ffdhe3072"),
    (4588, "X25519MLKEM768"),
    (4589, "SecP256r1MLKEM768"),
    (0xfe0d, "X25519Kyber768Draft00"),
];

fn lookup<'a>(table: &'a [(u16, &'a str)], id: u16, what: &str) -> HostResult<&'a str> {
    table
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, name)| *name)
        .ok_or_else(|| {
            HostError::new(format!(
                "tls_profile {what} names {id:#06x}, which BoringSSL does not offer"
            ))
        })
}

fn tlsError(error: boring::error::ErrorStack) -> HostError {
    HostError::new(error.to_string())
}

/// Android keeps its CA certificates as PEM files, under `/system` and, since Android 14, in
/// the Conscrypt module it mounts over that directory; there is no store rustls-native-certs reads.
#[cfg(target_os = "android")]
fn loadAndroidRoots(store: &mut X509StoreBuilder) -> HostResult<()> {
    let mut loaded = 0usize;
    for directory in ["/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts"] {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(pem) = std::fs::read(entry.path()) else {
                continue;
            };
            if let Ok(certificate) = X509::from_pem(&pem) {
                store.add_cert(certificate).map_err(tlsError)?;
                loaded += 1;
            }
        }
    }
    if loaded == 0 {
        return Err(HostError::new("Android's CA store is empty"));
    }
    Ok(())
}

/// Builds the TLS client a profile describes.
fn buildConnector(profile: &HttpTlsProfile, ignoreSsl: bool) -> HostResult<SslConnector> {
    let mut builder = SslConnector::builder(SslMethod::tls()).map_err(tlsError)?;
    builder
        .set_min_proto_version(Some(SslVersion::TLS1_2))
        .map_err(tlsError)?;
    builder.set_verify(if ignoreSsl {
        SslVerifyMode::NONE
    } else {
        SslVerifyMode::PEER
    });
    if !ignoreSsl {
        // The operating system's own trust store: BoringSSL has none on Windows, and the
        // Host's own client trusts the same roots.
        let mut store = X509StoreBuilder::new().map_err(tlsError)?;
        #[cfg(target_os = "android")]
        loadAndroidRoots(&mut store)?;
        #[cfg(not(target_os = "android"))]
        {
            let roots = rustls_native_certs::load_native_certs();
            if roots.certs.is_empty() {
                return Err(HostError::new("The operating system's CA store is empty"));
            }
            for root in roots.certs {
                let certificate = X509::from_der(root.as_ref()).map_err(tlsError)?;
                store.add_cert(certificate).map_err(tlsError)?;
            }
        }
        builder.set_cert_store(store.build());
    }
    // BoringSSL offers its three TLS 1.3 suites ahead of the TLS 1.2 ones and orders the
    // TLS 1.2 suites by its own rules, which differ between an explicit list and its
    // default one (the default keeps ECDSA-SHA ahead of RSA-SHA, an explicit list does
    // not). A profile naming exactly the default's TLS 1.2 suites is given the default
    // list itself, which is Bun's order; any other set is named explicitly and ordered
    // as BoringSSL orders it.
    let mut tls12 = Vec::new();
    for id in &profile.cipherSuites {
        if TLS13_CIPHERS.iter().any(|(known, _)| known == id) {
            continue;
        }
        tls12.push(lookup(TLS12_CIPHERS, *id, "cipherSuites")?);
    }
    let sameSetAsDefault = tls12.len() == DEFAULT_TLS12_CIPHERS.len()
        && DEFAULT_TLS12_CIPHERS.iter().all(|name| tls12.contains(name));
    if sameSetAsDefault {
        builder.set_cipher_list(DEFAULT_CIPHER_LIST).map_err(tlsError)?;
    } else if !tls12.is_empty() {
        builder.set_cipher_list(&tls12.join(":")).map_err(tlsError)?;
    }
    let groups = profile
        .groups
        .iter()
        .map(|id| lookup(GROUPS, *id, "groups"))
        .collect::<HostResult<Vec<_>>>()?
        .join(":");
    builder.set_curves_list(&groups).map_err(tlsError)?;
    let mut alpn = Vec::new();
    for protocol in &profile.alpn {
        if protocol.is_empty() || protocol.len() > 255 {
            return Err(HostError::new(
                "tls_profile.alpn names an empty or oversized protocol",
            ));
        }
        alpn.push(protocol.len() as u8);
        alpn.extend_from_slice(protocol);
    }
    builder.set_alpn_protos(&alpn).map_err(tlsError)?;
    let connector = builder.build();
    // BoringSSL has these switches as C functions only
    let signatureAlgorithms = profile.signatureAlgorithms.clone();
    unsafe {
        let context = connector.context().as_ptr();
        SSL_CTX_set_verify_algorithm_prefs(
            context,
            signatureAlgorithms.as_ptr(),
            signatureAlgorithms.len(),
        );
        if profile.ocspStapling {
            SSL_CTX_enable_ocsp_stapling(context);
        }
        if profile.signedCertificateTimestamps {
            SSL_CTX_enable_signed_cert_timestamps(context);
        }
        if profile.grease {
            SSL_CTX_set_grease_enabled(context, 1);
        }
    }
    Ok(connector)
}

/// The target of one hop: scheme, host, port and the path with its query.
struct Target {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

impl Target {
    fn parse(url: &str) -> HostResult<Self> {
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| HostError::new(format!("URL without a scheme: {url}")))?;
        let secure = match scheme {
            "https" => true,
            "http" => false,
            _ => return Err(HostError::new(format!("Unsupported URL scheme: {scheme}"))),
        };
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        let authority = authority.rsplit('@').next().unwrap_or(authority);
        let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
            let (host, after) = bracketed
                .split_once(']')
                .ok_or_else(|| HostError::new(format!("Invalid URL authority: {url}")))?;
            let port = match after.strip_prefix(':') {
                Some(port) => port
                    .parse()
                    .map_err(|_| HostError::new(format!("Invalid URL port: {url}")))?,
                None => defaultPort(secure),
            };
            (host.to_string(), port)
        } else if let Some((host, port)) = authority.rsplit_once(':') {
            (
                host.to_string(),
                port.parse()
                    .map_err(|_| HostError::new(format!("Invalid URL port: {url}")))?,
            )
        } else {
            (authority.to_string(), defaultPort(secure))
        };
        if host.is_empty() {
            return Err(HostError::new(format!("URL without a host: {url}")));
        }
        Ok(Self {
            secure,
            host,
            port,
            path: path.to_string(),
        })
    }

    /// The `Host` header value, as HTTP/1.1 writes it.
    fn hostHeader(&self) -> String {
        if (self.secure && self.port == 443) || (!self.secure && self.port == 80) {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

fn defaultPort(secure: bool) -> u16 {
    if secure {
        443
    } else {
        80
    }
}

/// The request as it goes on the wire: the caller's headers in its names and order,
/// `Host`, `Connection: close` and `Content-Length` when the caller gave none.
fn requestBytes(method: &str, target: &Target, request: &HttpRequestData) -> HostResult<Vec<u8>> {
    let mut bytes = Vec::with_capacity(512 + request.body.len());
    bytes.extend_from_slice(method.as_bytes());
    bytes.push(b' ');
    bytes.extend_from_slice(target.path.as_bytes());
    bytes.extend_from_slice(b" HTTP/1.1\r\n");
    let mut hostSeen = false;
    for (name, value) in &request.headers {
        if name.eq_ignore_ascii_case("host") {
            hostSeen = true;
        }
        if name.is_empty()
            || name
                .bytes()
                .any(|byte| matches!(byte, b':' | b' ' | b'\r' | b'\n'))
            || value.contains(['\r', '\n'])
        {
            return Err(HostError::new(format!(
                "Invalid header on the wire: {name:?}"
            )));
        }
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(b": ");
        bytes.extend_from_slice(value.as_bytes());
        bytes.extend_from_slice(b"\r\n");
    }
    if !hostSeen {
        bytes.extend_from_slice(b"Host: ");
        bytes.extend_from_slice(target.hostHeader().as_bytes());
        bytes.extend_from_slice(b"\r\n");
    }
    let names = |name: &str| request.headers.iter().any(|(known, _)| known.eq_ignore_ascii_case(name));
    if !names("connection") {
        bytes.extend_from_slice(b"Connection: close\r\n");
    }
    if !request.body.is_empty() && !names("content-length") && !names("transfer-encoding") {
        bytes.extend_from_slice(format!("Content-Length: {}\r\n", request.body.len()).as_bytes());
    }
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(&request.body);
    Ok(bytes)
}

/// A plain or TLS socket the response is read from.
enum Wire {
    Plain(BufReader<TcpStream>),
    Tls(BufReader<TokioSslStream<TcpStream>>),
}

impl AsyncBufRead for Wire {
    fn poll_fill_buf(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<std::io::Result<&[u8]>> {
        match self.get_mut() {
            Wire::Plain(reader) => Pin::new(reader).poll_fill_buf(cx),
            Wire::Tls(reader) => Pin::new(reader).poll_fill_buf(cx),
        }
    }

    fn consume(self: Pin<&mut Self>, amount: usize) {
        match self.get_mut() {
            Wire::Plain(reader) => Pin::new(reader).consume(amount),
            Wire::Tls(reader) => Pin::new(reader).consume(amount),
        }
    }
}

impl AsyncRead for Wire {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match &mut *self {
            Wire::Plain(reader) => Pin::new(reader).poll_read(cx, buf),
            Wire::Tls(reader) => Pin::new(reader).poll_read(cx, buf),
        }
    }
}

/// Opens the connection: TCP, then the profile's TLS handshake, never through a proxy.
async fn connect(target: &Target, profile: &HttpTlsProfile, request: &HttpRequestData) -> HostResult<Wire> {
    if !request.proxyHost.trim().is_empty() {
        return Err(HostError::new(
            "A TLS profile cannot be presented through a proxy",
        ));
    }
    let connectTimeout = Duration::from_secs(request.connectTimeoutSeconds.max(1));
    let tcp = tokio::time::timeout(
        connectTimeout,
        TcpStream::connect((target.host.as_str(), target.port)),
    )
    .await
    .map_err(|_| {
        HostError::timeout(format!(
            "Timed out connecting to {}:{}",
            target.host, target.port
        ))
    })?
    .map_err(|error| HostError::new(error.to_string()))?;
    tcp.set_nodelay(true)
        .map_err(|error| HostError::new(error.to_string()))?;
    if !target.secure {
        return Ok(Wire::Plain(BufReader::new(tcp)));
    }
    let connector = buildConnector(profile, request.ignoreSsl)?;
    let configuration = connector.configure().map_err(tlsError)?;
    let handshake =
        tokio_boring::connect(configuration, target.host.as_str(), tcp);
    let stream = tokio::time::timeout(connectTimeout, handshake)
        .await
        .map_err(|_| {
            HostError::timeout(format!(
                "Timed out in the TLS handshake with {}",
                target.host
            ))
        })?
        .map_err(|error| HostError::new(error.to_string()))?;
    Ok(Wire::Tls(BufReader::with_capacity(16 * 1024, stream)))
}

/// The response head, as read from the wire.
struct Head {
    status: u16,
    reason: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Whether the status carries no body at all.
    fn bodiless(&self, method: &str) -> bool {
        method == "HEAD" || self.status == 204 || self.status == 304 || (100..200).contains(&self.status)
    }
}

fn readTimeout(request: &HttpRequestData) -> Option<Duration> {
    (request.readTimeoutSeconds > 0).then(|| Duration::from_secs(request.readTimeoutSeconds))
}

/// Reads one line into `line`; 0 when the server closed the connection.
async fn readLine(reader: &mut Wire, line: &mut Vec<u8>, timeout: Option<Duration>) -> HostResult<usize> {
    let read = reader.read_until(b'\n', line);
    match timeout {
        Some(timeout) => tokio::time::timeout(timeout, read)
            .await
            .map_err(|_| HostError::timeout("Timed out reading the response"))?
            .map_err(|error| HostError::new(error.to_string())),
        None => read.await.map_err(|error| HostError::new(error.to_string())),
    }
}

/// Reads into `buf`; 0 when the server closed the connection.
async fn readSome(reader: &mut Wire, buf: &mut [u8], timeout: Option<Duration>) -> HostResult<usize> {
    let read = reader.read(buf);
    match timeout {
        Some(timeout) => tokio::time::timeout(timeout, read)
            .await
            .map_err(|_| HostError::timeout("Timed out reading the response"))?
            .map_err(|error| HostError::new(error.to_string())),
        None => read.await.map_err(|error| HostError::new(error.to_string())),
    }
}

async fn readExact(reader: &mut Wire, buf: &mut [u8], timeout: Option<Duration>) -> HostResult<()> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = readSome(reader, &mut buf[filled..], timeout).await?;
        if n == 0 {
            return Err(HostError::new(
                "The server closed the connection inside a chunked body",
            ));
        }
        filled += n;
    }
    Ok(())
}

/// Reads one response head, leaving the body in the reader.
async fn readHead(reader: &mut Wire, timeout: Option<Duration>) -> HostResult<Head> {
    let mut head = Vec::new();
    loop {
        let mut line = Vec::new();
        let n = readLine(reader, &mut line, timeout).await?;
        if n == 0 {
            return Err(HostError::new(
                "The server closed the connection before a response head",
            ));
        }
        head.extend_from_slice(&line);
        if head.len() > MAX_HEAD_BYTES {
            return Err(HostError::new("The response head is too large"));
        }
        if line == b"\r\n" || line == b"\n" {
            break;
        }
    }
    let text = String::from_utf8_lossy(&head);
    let mut lines = text
        .split("\r\n")
        .flat_map(|line| line.split('\n'))
        .filter(|line| !line.is_empty());
    let statusLine = lines.next().ok_or_else(|| HostError::new("Empty response head"))?;
    let mut parts = statusLine.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/1.") {
        return Err(HostError::new(format!("Not an HTTP/1 response: {statusLine}")));
    }
    let status = parts
        .next()
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| HostError::new(format!("Invalid status line: {statusLine}")))?;
    let reason = parts.next().unwrap_or("").trim().to_string();
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        .collect();
    Ok(Head { status, reason, headers })
}

/// How a body ends: at a byte count, at the last chunk, or at the close.
enum Body {
    Fixed(usize),
    Chunked,
    UntilClose,
}

impl Body {
    fn of(head: &Head) -> HostResult<Self> {
        if head
            .header("transfer-encoding")
            .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"))
        {
            return Ok(Self::Chunked);
        }
        match head.header("content-length") {
            Some(value) => value
                .trim()
                .parse::<usize>()
                .map(Self::Fixed)
                .map_err(|_| HostError::new(format!("Invalid content-length: {value}"))),
            None => Ok(Self::UntilClose),
        }
    }

    /// The next piece of the body; `None` once it ended.
    async fn next(&mut self, reader: &mut Wire, timeout: Option<Duration>) -> HostResult<Option<Vec<u8>>> {
        match self {
            Body::Fixed(remaining) => {
                if *remaining == 0 {
                    return Ok(None);
                }
                let mut chunk = vec![0u8; (*remaining).min(CHUNK_BYTES)];
                let n = readSome(reader, &mut chunk, timeout).await?;
                if n == 0 {
                    return Err(HostError::new(
                        "The server closed the connection before the body ended",
                    ));
                }
                chunk.truncate(n);
                *remaining -= n;
                Ok(Some(chunk))
            }
            Body::Chunked => {
                let mut sizeLine = Vec::new();
                if readLine(reader, &mut sizeLine, timeout).await? == 0 {
                    return Err(HostError::new(
                        "The server closed the connection inside a chunked body",
                    ));
                }
                let sizeText = String::from_utf8_lossy(&sizeLine);
                let sizeText = sizeText.trim().split(';').next().unwrap_or("").trim();
                let size = usize::from_str_radix(sizeText, 16)
                    .map_err(|_| HostError::new(format!("Invalid chunk size: {sizeText:?}")))?;
                if size == 0 {
                    // the trailers end at an empty line
                    loop {
                        let mut line = Vec::new();
                        let n = readLine(reader, &mut line, timeout).await?;
                        if n == 0 || line == b"\r\n" || line == b"\n" {
                            break;
                        }
                    }
                    *self = Body::Fixed(0);
                    return Ok(None);
                }
                let mut chunk = vec![0u8; size];
                readExact(reader, &mut chunk, timeout).await?;
                let mut end = [0u8; 2];
                readExact(reader, &mut end, timeout).await?;
                if &end != b"\r\n" {
                    return Err(HostError::new("A chunked body chunk does not end with CRLF"));
                }
                Ok(Some(chunk))
            }
            Body::UntilClose => {
                let mut chunk = vec![0u8; CHUNK_BYTES];
                let n = readSome(reader, &mut chunk, timeout).await?;
                if n == 0 {
                    *self = Body::Fixed(0);
                    return Ok(None);
                }
                chunk.truncate(n);
                Ok(Some(chunk))
            }
        }
    }
}

/// Reads a whole body.
async fn readBody(body: &mut Body, reader: &mut Wire, timeout: Option<Duration>) -> HostResult<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = body.next(reader, timeout).await? {
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn send(reader: &mut Wire, bytes: &[u8]) -> HostResult<()> {
    match reader {
        Wire::Plain(stream) => stream.get_mut().write_all(bytes).await,
        Wire::Tls(stream) => stream.get_mut().write_all(bytes).await,
    }
    .map_err(|error| HostError::new(error.to_string()))
}

fn resolveLocation(current: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_string();
    }
    let Ok(target) = Target::parse(current) else {
        return location.to_string();
    };
    let scheme = if target.secure { "https" } else { "http" };
    let authority = target.hostHeader();
    if location.starts_with('/') {
        format!("{scheme}://{authority}{location}")
    } else {
        let base = target
            .path
            .trim_end_matches('/')
            .rsplit_once('/')
            .map_or("/", |(base, _)| base);
        format!("{scheme}://{authority}{base}/{location}")
    }
}

/// One hop of a request, following redirects as the request's policy says.
async fn sendFollowingRedirects(request: &mut HttpRequestData) -> HostResult<(Wire, Head)> {
    let profile = request
        .tlsProfile
        .clone()
        .ok_or_else(|| HostError::new("No TLS profile on the request"))?;
    let timeout = readTimeout(request);
    let mut redirects = 0;
    loop {
        let target = Target::parse(&request.url)?;
        let method = request.method.to_uppercase();
        let bytes = requestBytes(&method, &target, request)?;
        let mut reader = connect(&target, &profile, request).await?;
        send(&mut reader, &bytes).await?;
        let head = readHead(&mut reader, timeout).await?;
        let location = if request.followRedirects && matches!(head.status, 301 | 302 | 303 | 307 | 308) {
            head.header("location")
        } else {
            None
        };
        if let Some(location) = location {
            redirects += 1;
            if redirects > MAX_REDIRECTS {
                return Err(HostError::new("Too many redirects"));
            }
            let next = resolveLocation(&request.url, location);
            if head.status == 303
                || ((head.status == 301 || head.status == 302) && method != "GET" && method != "HEAD")
            {
                request.method = "GET".to_string();
                request.body.clear();
                request.headers.retain(|(name, _)| {
                    !name.eq_ignore_ascii_case("content-length")
                        && !name.eq_ignore_ascii_case("content-type")
                        && !name.eq_ignore_ascii_case("transfer-encoding")
                });
            }
            request.url = next;
            continue;
        }
        return Ok((reader, head));
    }
}

/// Executes one buffered request with the profile's TLS client.
pub(crate) async fn executeBuffered(mut request: HttpRequestData) -> HostResult<HttpResponseData> {
    let (mut reader, head) = sendFollowingRedirects(&mut request).await?;
    let timeout = readTimeout(&request);
    let body = if head.bodiless(&request.method.to_uppercase()) {
        Vec::new()
    } else {
        let mut body = Body::of(&head)?;
        readBody(&mut body, &mut reader, timeout).await?
    };
    Ok(HttpResponseData {
        finalUrl: request.url,
        statusCode: i32::from(head.status),
        statusMessage: head.reason,
        headers: head.headers,
        body,
    })
}

/// Streams one response to the Host's stream callbacks the way the Host's own client
/// does: the head first (or a refusal with the body), then body chunks, then close,
/// with cancellation racing every read.
#[allow(non_snake_case)]
pub(crate) async fn stream(
    mut request: HttpRequestData,
    mut cancelReceiver: tokio::sync::watch::Receiver<bool>,
    onOpened: HttpStreamOpenedCallback,
    onResponse: Option<HttpStreamResponseCallback>,
    onChunk: HttpStreamChunkCallback,
) -> HostResult<()> {
    let (mut reader, head) = tokio::select! {
        changed = cancelReceiver.changed() => {
            return changed.map_err(|error| HostError::new(error.to_string()));
        }
        sent = sendFollowingRedirects(&mut request) => sent?,
    };
    let timeout = readTimeout(&request);
    if let Some(onResponse) = &onResponse {
        onResponse(HttpResponseHead {
            finalUrl: request.url,
            statusCode: i32::from(head.status),
            statusMessage: head.reason.clone(),
            headers: head.headers.clone(),
        });
    } else if !(200..300).contains(&head.status) {
        let status = head.status;
        let reason = head.reason.clone();
        let mut body = Body::of(&head)?;
        let bytes = readBody(&mut body, &mut reader, timeout).await?;
        return Err(HostError::new(format!(
            "HTTP {status} {reason}: {}",
            String::from_utf8_lossy(&bytes)
        )));
    }
    onOpened();
    if head.bodiless(&request.method.to_uppercase()) {
        return Ok(());
    }
    let mut body = Body::of(&head)?;
    loop {
        tokio::select! {
            changed = cancelReceiver.changed() => {
                return changed.map_err(|error| HostError::new(error.to_string()));
            }
            chunk = body.next(&mut reader, timeout) => {
                match chunk? {
                    Some(bytes) => onChunk(bytes),
                    None => return Ok(()),
                }
            }
        }
    }
}
