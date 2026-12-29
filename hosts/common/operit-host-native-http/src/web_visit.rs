use std::collections::{BTreeMap, BTreeSet};

use encoding_rs::{Encoding, UTF_8};
use operit_host_api::{
    HostError, HostResult, HostRuntimeTaskSchedulerHost, HttpRequestData, WebVisitHost,
    WebVisitLinkData, WebVisitRequest, WebVisitResult,
};
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use reqwest::Url;
use scraper::{Html, Selector};

use super::{httpError, sendHttpRequestAsync, NativeHttpHost};

const MAX_RESPONSE_BYTES: usize = 5 * 1024 * 1024;
const REQUEST_TIMEOUT_MS: u64 = 30_000;

/// Retrieves readable pages over HTTP without requiring a browser installation.
#[derive(Default)]
pub struct NativeHttpWebVisitHost {
    http: NativeHttpHost,
}

impl NativeHttpWebVisitHost {
    /// Creates an HTTP page visitor with its own reusable native connection pool.
    pub fn new() -> Self {
        Self::default()
    }
}

impl WebVisitHost for NativeHttpWebVisitHost {
    /// Fetches one textual resource and extracts HTML content without executing JavaScript.
    fn visitWeb(&self, request: WebVisitRequest) -> operit_host_api::HostOperationFuture<'_, WebVisitResult> {
        Box::pin(async move {
            validate_url(&request.url)?;
            let clients = self.http.state.httpClients.clone();
            let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
            tokio::select! {
                result = async {
                    let (url, content_type, body) = fetch_page(request.clone(), clients).await?;
                    extract_page(&url, &content_type, &body, request.includeImageLinks)
                } => result,
                result = scheduler.waitForHostRuntimeDelay(REQUEST_TIMEOUT_MS) => {
                    result?;
                    Err(HostError::timeout("Web visit timed out after 30 seconds"))
                }
            }
        })
    }
}

/// Rejects non-web URLs and embedded credentials before issuing any network request.
fn validate_url(value: &str) -> HostResult<Url> {
    let url =
        Url::parse(value).map_err(|error| HostError::new(format!("Invalid web URL: {error}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(HostError::new("Web visits require an HTTP or HTTPS URL"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(HostError::new(
            "Web URLs must not contain credentials; use request headers",
        ));
    }
    Ok(url)
}

/// Fetches a response on the existing HTTP executor and bounds the decoded body while streaming.
async fn fetch_page(
    request: WebVisitRequest,
    clients: std::sync::Arc<std::sync::Mutex<BTreeMap<super::HttpClientPolicy, reqwest::Client>>>,
) -> HostResult<(Url, mime::Mime, Vec<u8>)> {
    let mut headers = request.headers;
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
    {
        headers.push(("Accept".into(), "text/markdown, text/plain;q=0.9, text/html;q=0.8, application/xhtml+xml;q=0.8, application/json;q=0.7, application/xml;q=0.7".into()));
    }
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
    {
        headers.push(("User-Agent".into(), request.userAgent));
    }
    let mut response = sendHttpRequestAsync(
        HttpRequestData {
            tlsProfile: None,
            url: request.url,
            method: "GET".into(),
            headers,
            body: Vec::new(),
            formFields: Vec::new(),
            fileParts: Vec::new(),
            connectTimeoutSeconds: 30,
            readTimeoutSeconds: 30,
            followRedirects: true,
            ignoreSsl: false,
            proxyHost: String::new(),
            proxyPort: 0,
        },
        clients,
    )
    .await?;
    let url = validate_url(response.url().as_str())?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        if status == 429 || status == 403 && (response.headers().contains_key("retry-after")
            || response.headers().get("x-ratelimit-remaining").is_some_and(|v| v == "0")) {
            return Err(HostError::new(format!("WEB_RATE_LIMITED: HTTP {status}")));
        }
        return Err(HostError::new(format!(
            "HTTP {} visiting {url}",
            response.status()
        )));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .ok_or_else(|| HostError::new("Web response is missing Content-Type"))?
        .to_str()
        .map_err(|error| HostError::new(format!("Invalid Content-Type: {error}")))?
        .parse::<mime::Mime>()
        .map_err(|error| HostError::new(format!("Invalid Content-Type: {error}")))?;
    validate_content_type(&content_type)?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(response_too_large());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(httpError)? {
        append_body(&mut body, &chunk)?;
    }
    Ok((url, content_type, body))
}

/// Allows text, structured textual resources and XHTML while rejecting binary downloads.
fn validate_content_type(content_type: &mime::Mime) -> HostResult<()> {
    let textual = content_type.type_() == mime::TEXT
        || (content_type.type_() == mime::APPLICATION
            && (matches!(
                content_type.subtype().as_str(),
                "json" | "xml" | "javascript"
            ) || matches!(
                content_type.suffix().map(|suffix| suffix.as_str()),
                Some("json" | "xml")
            )));
    if !textual {
        return Err(HostError::new(format!(
            "Unsupported web content type: {content_type}; visit_web reads textual resources"
        )));
    }
    Ok(())
}

/// Reports the same limit for declared sizes and streamed or decompressed bodies.
fn response_too_large() -> HostError {
    HostError::new("Web response exceeds the 5 MiB limit")
}

/// Checks each chunk before extending the bounded response buffer.
fn append_body(body: &mut Vec<u8>, chunk: &[u8]) -> HostResult<()> {
    if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
        return Err(response_too_large());
    }
    body.extend_from_slice(chunk);
    Ok(())
}

/// Decodes textual responses and keeps the existing visit result contract for CLI callers.
fn extract_page(
    url: &Url,
    content_type: &mime::Mime,
    body: &[u8],
    include_images: bool,
) -> HostResult<WebVisitResult> {
    let html = matches!(
        content_type.essence_str(),
        "text/html" | "application/xhtml+xml"
    );
    let text = decode_body(body, content_type, html)?;
    let mut result = WebVisitResult {
        url: url.to_string(),
        title: String::new(),
        content: text.clone(),
        metadata: vec![("http.content_type".into(), content_type.to_string())],
        links: Vec::new(),
        imageLinks: Vec::new(),
    };
    if !html {
        return Ok(result);
    }
    let document = Html::parse_document(&text);
    result.title = document
        .select(&selector("title"))
        .next()
        .map(|element| clean_text(&element.text().collect::<String>()))
        .unwrap_or_default();
    let base = match document.select(&selector("base[href]")).next() {
        Some(element) => url
            .join(element.attr("href").expect("Selected base has href"))
            .map_err(|error| HostError::new(format!("Invalid HTML base URL: {error}")))?,
        None => url.clone(),
    };
    let mut metadata = BTreeMap::new();
    for element in document.select(&selector("meta[content]")) {
        if let Some(name) = element.attr("name").or_else(|| element.attr("property")) {
            metadata
                .entry(name.to_string())
                .or_insert_with(|| element.attr("content").unwrap().to_string());
        }
    }
    result.metadata.extend(metadata);
    let mut seen = BTreeSet::new();
    for element in document.select(&selector("a[href]")) {
        if let Some(target) = resolve_link(&base, element.attr("href").unwrap()) {
            let label = clean_text(&element.text().collect::<String>());
            let label = if label.is_empty() {
                target.clone()
            } else {
                label
            };
            if seen.insert((target.clone(), label.clone())) {
                result.links.push(WebVisitLinkData {
                    url: target,
                    text: label,
                });
            }
        }
    }
    if include_images {
        let mut seen = BTreeSet::new();
        for element in document.select(&selector("img[src]")) {
            if let Some(target) = resolve_link(&base, element.attr("src").unwrap()) {
                if seen.insert(target.clone()) {
                    result.imageLinks.push(target);
                }
            }
        }
    }
    result.content = html2text::config::plain()
        .no_link_wrapping()
        .link_footnotes(false)
        .string_from_read(text.as_bytes(), 120)
        .map_err(|error| HostError::new(format!("Failed to extract HTML text: {error}")))?;
    Ok(result)
}

/// Uses BOM, declared HTTP/HTML charset, then the visitor's UTF-8 default for text decoding.
fn decode_body(body: &[u8], content_type: &mime::Mime, html: bool) -> HostResult<String> {
    if let Some((encoding, offset)) = Encoding::for_bom(body) {
        return Ok(encoding.decode(&body[offset..]).0.into_owned());
    }
    let declared = match content_type.get_param(mime::CHARSET) {
        Some(charset) => Some(charset.as_str().to_string()),
        None if html => {
            let prefix = String::from_utf8_lossy(&body[..body.len().min(1024)]);
            let document = Html::parse_document(&prefix);
            document.select(&selector("meta")).find_map(|element| {
                if let Some(charset) = element.attr("charset") {
                    return Some(charset.to_string());
                }
                if element
                    .attr("http-equiv")
                    .is_some_and(|value| value.eq_ignore_ascii_case("content-type"))
                {
                    let content_type = element.attr("content")?.parse::<mime::Mime>().ok()?;
                    return content_type
                        .get_param(mime::CHARSET)
                        .map(|value| value.as_str().to_string());
                }
                None
            })
        }
        None => None,
    };
    let encoding = match declared {
        Some(label) => Encoding::for_label(label.as_bytes())
            .ok_or_else(|| HostError::new(format!("Unsupported web charset: {label}")))?,
        None => UTF_8,
    };
    Ok(encoding.decode(body).0.into_owned())
}

/// Compiles constant selectors that are owned by this implementation.
fn selector(value: &str) -> Selector {
    Selector::parse(value).expect("Web visitor selectors are valid")
}

/// Normalizes HTML text labels without changing the raw text of non-HTML resources.
fn clean_text(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Resolves web navigation targets against the final document URL and its HTML base.
fn resolve_link(base: &Url, value: &str) -> Option<String> {
    base.join(value)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map(|url| url.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// Supplies the unchanged public visit request used by native CLI callers.
    fn request(url: &str) -> WebVisitRequest {
        WebVisitRequest {
            url: url.into(),
            headers: Vec::new(),
            userAgent: "Operit-WebVisit-Test".into(),
            includeImageLinks: true,
        }
    }

    /// Extracts readable HTML and resolves navigation targets without executing page scripts.
    #[test]
    fn extracts_html_links_metadata_and_optional_images() {
        let url = Url::parse("https://example.org/docs/page").unwrap();
        let body = br#"<!doctype html><html><head><title>Example &amp; Guide</title>
            <base href="/assets/"><meta name="description" content="Useful guide">
            <style>body { color: red; }</style></head><body><h1>Heading</h1>
            <p>Useful <strong>content</strong>.</p><script>DO_NOT_EXECUTE()</script>
            <a href="next">Next page</a><a href="next">Next page</a>
            <a href="javascript:alert(1)">Ignore navigation</a>
            <img src="figure.png" alt="Figure"><img src="figure.png"><img src="data:image/png,x">
            </body></html>"#;
        let result = extract_page(
            &url,
            &"text/html; charset=utf-8".parse().unwrap(),
            body,
            true,
        )
        .unwrap();
        assert_eq!(result.title, "Example & Guide");
        assert!(result.content.contains("Heading"));
        assert!(result.content.contains("content"));
        assert!(!result.content.contains("DO_NOT_EXECUTE"));
        assert!(!result.content.contains("color: red"));
        assert_eq!(
            result.links,
            vec![WebVisitLinkData {
                url: "https://example.org/assets/next".into(),
                text: "Next page".into(),
            }]
        );
        assert_eq!(result.imageLinks, ["https://example.org/assets/figure.png"]);
        assert!(result
            .metadata
            .contains(&("description".into(), "Useful guide".into())));
        let without_images =
            extract_page(&url, &"text/html".parse().unwrap(), body, false).unwrap();
        assert!(without_images.imageLinks.is_empty());
    }

    /// Preserves literal angle brackets and whitespace in Markdown, plain text and JSON responses.
    #[test]
    fn preserves_non_html_text() {
        let url = Url::parse("https://example.org/readme").unwrap();
        let body = b"# Document\n\n  <literal>\n{\"key\": 1}\n";
        for content_type in [
            "text/plain",
            "text/markdown",
            "application/json",
            "application/problem+json",
        ] {
            let result = extract_page(&url, &content_type.parse().unwrap(), body, true).unwrap();
            assert_eq!(result.content.as_bytes(), body);
            assert!(result.links.is_empty());
        }
    }

    /// Decodes Chinese pages using their HTTP or HTML declaration and honors a Unicode BOM.
    #[test]
    fn decodes_declared_charsets() {
        let body = encoding_rs::GBK
            .encode("<title>中文页面</title><p>内容</p>")
            .0
            .into_owned();
        let url = Url::parse("https://example.org/").unwrap();
        let result = extract_page(
            &url,
            &"text/html; charset=gbk".parse().unwrap(),
            &body,
            false,
        )
        .unwrap();
        assert_eq!(result.title, "中文页面");
        assert!(result.content.contains("内容"));
        let html_body = encoding_rs::GBK
            .encode("<meta charset=gbk><p>中文内容</p>")
            .0
            .into_owned();
        assert!(
            extract_page(&url, &"text/html".parse().unwrap(), &html_body, false)
                .unwrap()
                .content
                .contains("中文内容")
        );
        let legacy_body = encoding_rs::GBK
            .encode(
                "<meta http-equiv='Content-Type' content='text/html; charset=gbk'><p>旧式声明</p>",
            )
            .0
            .into_owned();
        assert!(
            extract_page(&url, &"text/html".parse().unwrap(), &legacy_body, false)
                .unwrap()
                .content
                .contains("旧式声明")
        );
        assert_eq!(
            decode_body(b"\xef\xbb\xbfhello", &"text/plain".parse().unwrap(), false).unwrap(),
            "hello"
        );
        assert!(decode_body(
            b"hello",
            &"text/plain; charset=unknown-encoding".parse().unwrap(),
            false
        )
        .is_err());
    }

    /// Rejects binary media, non-web schemes and URL credentials before page extraction.
    #[test]
    fn rejects_unsupported_inputs() {
        for value in ["image/png", "application/pdf", "application/octet-stream"] {
            assert!(validate_content_type(&value.parse().unwrap()).is_err());
        }
        for value in [
            "file:///tmp/page.html",
            "data:text/html,hello",
            "https://user:secret@example.org/",
        ] {
            assert!(validate_url(value).is_err());
        }
    }

    /// Enforces the same limit across chunk boundaries without appending excess bytes.
    #[test]
    fn rejects_oversized_streamed_bodies() {
        let mut body = vec![0; MAX_RESPONSE_BYTES - 2];
        append_body(&mut body, &[1, 2]).unwrap();
        assert!(append_body(&mut body, &[3]).is_err());
        assert_eq!(body.len(), MAX_RESPONSE_BYTES);
    }

    /// Reads one local fixture request up to the end of its headers.
    fn read_request(stream: &mut std::net::TcpStream) -> String {
        let mut bytes = Vec::new();
        let mut byte = [0];
        while !bytes.ends_with(b"\r\n\r\n") {
            assert_eq!(stream.read(&mut byte).unwrap(), 1);
            bytes.push(byte[0]);
        }
        String::from_utf8(bytes).unwrap()
    }

    /// Exercises native HTTP redirects, request headers and final-URL link resolution without Chromium.
    #[tokio::test]
    async fn visits_redirected_page_through_native_http() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let headers = read_request(&mut first).to_ascii_lowercase();
            assert!(headers.starts_with("get /start "));
            assert!(headers.contains("x-visit-test: present"));
            assert!(headers.contains("user-agent: custom-agent"));
            first.write_all(b"HTTP/1.1 302 Found\r\nLocation: /docs/page\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            drop(first);
            let (mut second, _) = listener.accept().unwrap();
            assert!(read_request(&mut second).starts_with("GET /docs/page "));
            let body = "<title>HTTP fixture</title><p>Readable page</p><a href='next'>Next</a>";
            write!(second, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let mut input = request(&format!("http://{address}/start"));
        input.headers = vec![
            ("X-Visit-Test".into(), "present".into()),
            ("User-Agent".into(), "custom-agent".into()),
        ];
        let result = NativeHttpWebVisitHost::new().visitWeb(input).await.unwrap();
        server.join().unwrap();
        assert_eq!(result.url, format!("http://{address}/docs/page"));
        assert_eq!(result.title, "HTTP fixture");
        assert_eq!(result.links[0].url, format!("http://{address}/docs/next"));
    }

    /// Reports HTTP failures and unsupported response media as tool errors instead of page content.
    #[tokio::test]
    async fn reports_http_and_media_errors() {
        for (status, content_type, expected) in [
            ("401 Unauthorized", "text/plain", "401"),
            ("429 Too Many Requests", "text/plain", "WEB_RATE_LIMITED"),
            ("200 OK", "image/png", "Unsupported web content type"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                read_request(&mut stream);
                write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            });
            let error = NativeHttpWebVisitHost::new()
                .visitWeb(request(&format!("http://{address}/"))).await
                .unwrap_err();
            server.join().unwrap();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    /// Applies the size limit to decompressed bytes rather than accepting an oversized compressed page.
    #[tokio::test]
    async fn rejects_oversized_compressed_response() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder
            .write_all(&vec![b'x'; MAX_RESPONSE_BYTES + 1])
            .unwrap();
        let body = encoder.finish().unwrap();
        assert!(body.len() < MAX_RESPONSE_BYTES);
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            stream.write_all(&body).unwrap();
        });
        let error = NativeHttpWebVisitHost::new()
            .visitWeb(request(&format!("http://{address}/"))).await
            .unwrap_err();
        server.join().unwrap();
        assert!(error.to_string().contains("5 MiB"), "{error}");
    }

    /// Times out a trickling/open response under the overall Host budget, independently of read timeouts.
    #[tokio::test]
    async fn enforces_overall_request_budget() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (release, released) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\nx",
                )
                .unwrap();
            released.recv().unwrap();
        });
        let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
        let started = scheduler.monotonicTimeMillis().unwrap();
        let result = NativeHttpWebVisitHost::new().visitWeb(request(&format!("http://{address}/"))).await;
        release.send(()).unwrap();
        server.join().unwrap();
        let elapsed = scheduler.monotonicTimeMillis().unwrap() - started;
        assert!(result.unwrap_err().to_string().contains("30 seconds"));
        assert!(
            elapsed >= REQUEST_TIMEOUT_MS,
            "deadline fired early: {elapsed}"
        );
    }
}
