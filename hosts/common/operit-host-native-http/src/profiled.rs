//! Presents another program's TLS client for a request that names a TLS profile.
//!
//! The profile is the ClientHello of the client being imitated as its TLS library sends
//! it; the clients worth imitating (Chrome, Bun, the browsers' fetch) all run BoringSSL,
//! so the handshake is BoringSSL's and the profile picks what BoringSSL lets a caller
//! pick: the cipher suites, the key exchange groups, the signature algorithms offered for
//! the server's certificate, ALPN, OCSP stapling, signed certificate timestamps and
//! GREASE. Hyper handles HTTP/1.1 framing; all response consumers use the same
//! reqwest response adapter as ordinary Host requests. Header casing and ordering
//! are controlled by Hyper, rather than emulated. A profile never pools connections.

use axum::body::Bytes;
use boring::ssl::{SslConnector, SslMethod, SslVerifyMode, SslVersion};
use boring::x509::store::X509StoreBuilder;
use boring::x509::X509;
use boring_sys::{
    SSL_CTX_enable_ocsp_stapling, SSL_CTX_enable_signed_cert_timestamps,
    SSL_CTX_set_grease_enabled, SSL_CTX_set_verify_algorithm_prefs,
};
use foreign_types::ForeignTypeRef;
use futures_util::TryStreamExt;
use http_body_util::{BodyExt, Full};
use hyper::header::{
    AUTHORIZATION, CONNECTION, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HOST,
    LOCATION, PROXY_AUTHORIZATION, TRANSFER_ENCODING,
};
use hyper_util::rt::TokioIo;
use operit_host_api::{HostError, HostResult, HttpRequestData, HttpTlsProfile};
use reqwest::{Method, ResponseBuilderExt, Url};
use std::future::Future;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::task::JoinSet;

const MAX_REDIRECTS: usize = 10;
const MAX_HEAD_BYTES: usize = 256 * 1024;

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
const DEFAULT_CIPHER_LIST: &str =
    "DEFAULT:!aNULL:!eNULL:!MD5:!3DES:!DES:!RC4:!IDEA:!SEED:!aDSS:!SRP:!PSK";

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

/// Resolves a profile's IANA identifier to BoringSSL's configuration name.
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

/// Converts a BoringSSL configuration error into a Host error.
fn tlsError(error: boring::error::ErrorStack) -> HostError {
    HostError::new(error.to_string())
}

/// Android keeps its CA certificates as PEM files, under `/system` and, since Android 14, in
/// the Conscrypt module it mounts over that directory; there is no store rustls-native-certs reads.
#[cfg(target_os = "android")]
fn loadAndroidRoots(store: &mut X509StoreBuilder) -> HostResult<()> {
    let mut loaded = 0usize;
    for directory in [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ] {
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
        && DEFAULT_TLS12_CIPHERS
            .iter()
            .all(|name| tls12.contains(name));
    if sameSetAsDefault {
        builder
            .set_cipher_list(DEFAULT_CIPHER_LIST)
            .map_err(tlsError)?;
    } else if !tls12.is_empty() {
        builder
            .set_cipher_list(&tls12.join(":"))
            .map_err(tlsError)?;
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

/// A transport selected before Hyper takes ownership of HTTP framing.
trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}

/// Applies the request's timeout while retaining typed I/O errors for response consumers.
async fn withTimeout<T, E>(
    seconds: u64,
    operation: impl Future<Output = Result<T, E>>,
) -> std::io::Result<T>
where
    E: std::error::Error + Send + Sync + 'static,
{
    let result = if seconds == 0 {
        operation.await
    } else {
        tokio::time::timeout(Duration::from_secs(seconds), operation)
            .await
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, "HTTP operation timed out")
            })?
    };
    result.map_err(std::io::Error::other)
}

/// Connects directly using the requested TLS client; unsupported schemes fail explicitly.
async fn connect(
    url: &Url,
    profile: &HttpTlsProfile,
    ignoreSsl: bool,
) -> HostResult<Box<dyn Socket>> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(HostError::new(format!(
            "Unsupported URL scheme: {}",
            url.scheme()
        )));
    }
    // Url retains IPv6 brackets; the socket resolver expects an unbracketed address.
    let host = url
        .host_str()
        .ok_or_else(|| HostError::new("HTTP URL has no host"))?
        .trim_matches(['[', ']']);
    let port = url
        .port_or_known_default()
        .ok_or_else(|| HostError::new("HTTP URL has no port"))?;
    let socket = TcpStream::connect((host, port))
        .await
        .map_err(super::httpIoError)?;
    socket.set_nodelay(true).map_err(super::httpIoError)?;
    if url.scheme() == "http" {
        return Ok(Box::new(socket));
    }
    let configuration = buildConnector(profile, ignoreSsl)?
        .configure()
        .map_err(tlsError)?;
    let socket = tokio_boring::connect(configuration, host, socket)
        .await
        .map_err(|error| HostError::new(error.to_string()))?;
    Ok(Box::new(socket))
}

/// Drives one Hyper connection and ties its lifetime to the returned response body.
async fn sendOnce(
    request: &reqwest::Request,
    body: Bytes,
    profile: &HttpTlsProfile,
    connectTimeout: u64,
    readTimeout: u64,
    ignoreSsl: bool,
) -> HostResult<reqwest::Response> {
    let socket = withTimeout(connectTimeout, connect(request.url(), profile, ignoreSsl))
        .await
        .map_err(super::httpIoError)?;
    let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(MAX_HEAD_BYTES)
        .handshake(TokioIo::new(socket))
        .await
        .map_err(|error| HostError::new(error.to_string()))?;
    let mut tasks = JoinSet::new();
    tasks.spawn(connection);
    let mut url = request.url().clone();
    url.set_fragment(None);
    let uri = url
        .as_str()
        .parse::<hyper::Uri>()
        .map_err(|error| HostError::new(error.to_string()))?;
    let authority = uri
        .authority()
        .ok_or_else(|| HostError::new("HTTP URL has no authority"))?;
    let mut outgoing = hyper::Request::builder()
        .method(request.method())
        .uri(
            uri.path_and_query()
                .ok_or_else(|| HostError::new("HTTP URL has no request target"))?
                .clone(),
        )
        .body(Full::new(body))
        .map_err(|error| HostError::new(error.to_string()))?;
    *outgoing.headers_mut() = request.headers().clone();
    if !outgoing.headers().contains_key(HOST) {
        outgoing.headers_mut().insert(
            HOST,
            authority
                .as_str()
                .parse()
                .map_err(|error: hyper::header::InvalidHeaderValue| {
                    HostError::new(error.to_string())
                })?,
        );
    }
    outgoing
        .headers_mut()
        .entry(CONNECTION)
        .or_insert(hyper::header::HeaderValue::from_static("close"));
    let response = withTimeout(readTimeout, sender.send_request(outgoing))
        .await
        .map_err(super::httpIoError)?;
    let (parts, incoming) = response.into_parts();
    let stream = futures_util::stream::try_unfold(
        (incoming.into_data_stream(), tasks),
        move |(mut incoming, tasks)| async move {
            let chunk = withTimeout(readTimeout, incoming.try_next()).await?;
            Ok::<_, std::io::Error>(chunk.map(|chunk| (chunk, (incoming, tasks))))
        },
    );
    let mut response = hyper::Response::builder()
        .url(url)
        .body(reqwest::Body::wrap_stream(stream))
        .map_err(|error| HostError::new(error.to_string()))?;
    *response.status_mut() = parts.status;
    *response.version_mut() = parts.version;
    *response.headers_mut() = parts.headers;
    Ok(response.into())
}

/// Sends profiled HTTP through Hyper and reuses the Host's body encoding and consumers.
pub(super) async fn send(
    mut request: HttpRequestData,
    client: &reqwest::Client,
) -> HostResult<reqwest::Response> {
    let profile = request
        .tlsProfile
        .take()
        .ok_or_else(|| HostError::new("No TLS profile on the request"))?;
    if profile.alpn != [b"http/1.1".to_vec()] {
        return Err(HostError::new("TLS profiles require ALPN http/1.1"));
    }
    if !request.proxyHost.trim().is_empty() {
        return Err(HostError::new(
            "A TLS profile cannot be presented through a proxy",
        ));
    }
    let connectTimeout = request.connectTimeoutSeconds;
    let readTimeout = request.readTimeoutSeconds;
    let followRedirects = request.followRedirects;
    let ignoreSsl = request.ignoreSsl;
    let mut outgoing = super::buildHttpRequest(client, request)?
        .build()
        .map_err(super::httpError)?;
    let mut body = match outgoing.body_mut().take() {
        Some(body) => body.collect().await.map_err(super::httpError)?.to_bytes(),
        None => Bytes::new(),
    };
    let mut redirects = 0;
    loop {
        let response = sendOnce(
            &outgoing,
            body.clone(),
            &profile,
            connectTimeout,
            readTimeout,
            ignoreSsl,
        )
        .await?;
        if !followRedirects || !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(response);
        }
        let Some(location) = response.headers().get(LOCATION) else {
            return Ok(response);
        };
        if redirects == MAX_REDIRECTS {
            return Err(HostError::new("Too many redirects"));
        }
        redirects += 1;
        let next = outgoing
            .url()
            .join(
                location
                    .to_str()
                    .map_err(|error| HostError::new(error.to_string()))?,
            )
            .map_err(|error| HostError::new(error.to_string()))?;
        if next.origin() != outgoing.url().origin() {
            for name in [AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION] {
                outgoing.headers_mut().remove(name);
            }
            outgoing.headers_mut().remove("cookie2");
        }
        outgoing.headers_mut().remove(HOST);
        let status = response.status().as_u16();
        if (status == 303 && outgoing.method() != Method::HEAD)
            || (matches!(status, 301 | 302) && outgoing.method() == Method::POST)
        {
            *outgoing.method_mut() = Method::GET;
            body = Bytes::new();
            for name in [
                CONTENT_LENGTH,
                CONTENT_TYPE,
                CONTENT_ENCODING,
                TRANSFER_ENCODING,
            ] {
                outgoing.headers_mut().remove(name);
            }
        }
        *outgoing.url_mut() = next;
    }
}
