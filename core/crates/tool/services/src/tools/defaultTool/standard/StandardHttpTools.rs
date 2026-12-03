use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use operit_host_api::{
    HttpFilePart, HttpHost, HttpRequestData, HttpTlsProfile, RuntimeStorageHost,
    HttpResponseData as HostHttpResponseData,
};
use serde_json::{json, Map, Value};
use url::Url;
use operit_vfs::VisualFileSystem::VisualFileSystem;

use operit_tools::tools::ToolResultDataClasses::{
    stringResultData, HttpResponseData, ToolResultData,
};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{
    AITool, AsyncToolExecutor, ToolAccessSpec, ToolBoundary, ToolEffect,
    ToolInvocationContext, ToolInvocationFuture, ToolValidationResult,
};

#[derive(Clone, Debug)]
struct CookieRecord {
    name: String,
    value: String,
    domain: String,
    path: String,
    expiresAt: Option<i64>,
    secure: bool,
    httpOnly: bool,
}

#[derive(Clone)]
/// Defines built-in HTTP tools and host bindings.
pub struct StandardHttpTools {
    httpHost: Arc<dyn HttpHost>,
    fileSystem: VisualFileSystem,
    runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// Operations supported by the standard HTTP tool executor.
pub enum HttpToolOperation {
    HttpRequest,
    MultipartRequest,
    ManageCookies,
}

/// Dispatches HTTP tool calls through host networking services.
pub struct HttpToolExecutor {
    pub tools: StandardHttpTools,
    pub operation: HttpToolOperation,
}

static COOKIE_STORE: OnceLock<Mutex<HashMap<String, Vec<CookieRecord>>>> = OnceLock::new();

const USER_AGENT_VALUE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";

impl StandardHttpTools {
    /// Creates HTTP tools backed by host HTTP and file-system services.
    pub fn new(
        httpHost: Arc<dyn HttpHost>,
        fileSystem: VisualFileSystem,
        runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
    ) -> Self {
        Self { httpHost, fileSystem, runtimeStorageHost }
    }

    #[allow(non_snake_case)]
    /// Sends a standard HTTP request through the host.
    pub async fn httpRequest(&self, tool: &AITool) -> ToolResult {
        match self.prepareHttpRequest(tool) {
            Ok(request) => self.executeRequest(tool, request, "Error executing HTTP request").await,
            Err(error) => errorResult(
                tool.name.as_str(),
                &format!("Error executing HTTP request: {error}"),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Reads, writes, or clears cookies for a domain.
    pub fn manageCookies(&self, tool: &AITool) -> ToolResult {
        let action = parameterValue(tool, "action").to_lowercase();
        let action = if action.trim().is_empty() {
            "get".to_string()
        } else {
            action
        };
        let domain = parameterValue(tool, "domain");
        let cookiesJson =
            optionalParameterValue(tool, "cookies").unwrap_or_else(|| "{}".to_string());

        match action.as_str() {
            "get" => {
                let cookies = {
                    let store = cookieStore().lock().expect("cookie store mutex poisoned");
                    if domain.trim().is_empty() {
                        store.values().flatten().cloned().collect::<Vec<_>>()
                    } else {
                        store.get(domain.trim()).cloned().unwrap_or_default()
                    }
                };
                let mut object = Map::new();
                for cookie in cookies {
                    object.insert(
                        cookie.name,
                        json!({
                            "value": cookie.value,
                            "domain": cookie.domain,
                            "path": cookie.path,
                            "expires": cookie.expiresAt,
                            "secure": cookie.secure,
                            "httpOnly": cookie.httpOnly
                        }),
                    );
                }
                let jsonResult = serde_json::to_string_pretty(&Value::Object(object))
                    .unwrap_or_else(|_| "{}".to_string());
                success(tool, format!("Current cookie status:\n{jsonResult}"))
            }
            "set" => {
                if domain.trim().is_empty() {
                    return toolError(
                        tool,
                        String::new(),
                        "setCookie requires domain parameter".to_string(),
                    );
                }
                match parseCookies(&cookiesJson, &format!("https://{}", domain.trim())) {
                    Some(cookies) => {
                        let count = cookies.len();
                        cookieStore()
                            .lock()
                            .expect("cookie store mutex poisoned")
                            .insert(domain.trim().to_string(), cookies);
                        success(
                            tool,
                            format!(
                                "Successfully set {count} cookies to domain {}",
                                domain.trim()
                            ),
                        )
                    }
                    None => toolError(
                        tool,
                        String::new(),
                        "Cookie format error, cannot parse".to_string(),
                    ),
                }
            }
            "clear" => {
                if domain.trim().is_empty() {
                    cookieStore()
                        .lock()
                        .expect("cookie store mutex poisoned")
                        .clear();
                    success(tool, "Cleared all cookies".to_string())
                } else {
                    cookieStore()
                        .lock()
                        .expect("cookie store mutex poisoned")
                        .remove(domain.trim());
                    success(
                        tool,
                        format!("Cleared cookies for domain {}", domain.trim()),
                    )
                }
            }
            _ => toolError(
                tool,
                String::new(),
                format!("Unsupported action: {action}, supported actions are: get, set, clear"),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Sends a multipart HTTP request with form fields and file parts.
    pub async fn multipartRequest(&self, tool: &AITool) -> ToolResult {
        match self.prepareMultipartRequest(tool) {
            Ok(request) => {
                self.executeRequest(tool, request, "Error executing multipart form request").await
            }
            Err(error) => toolError(tool, String::new(), error),
        }
    }

    #[allow(non_snake_case)]
    /// Collects the Host response asynchronously and cancels it when the invocation is dropped.
    async fn executeRequest(
        &self,
        tool: &AITool,
        request: HttpRequestData,
        messagePrefix: &str,
    ) -> ToolResult {
        let url = request.url.clone();
        match response::request(self.httpHost.clone(), request).await {
            Ok(response) => successData(tool, responseToData(&url, response)),
            Err(error) => toolError(tool, String::new(), format!("{messagePrefix}: {error}")),
        }
    }

    #[allow(non_snake_case)]
    /// Builds the shared Host request used by both the ordinary HTTP tool and
    /// the provider-only streaming bridge.
    pub(crate) fn prepareHttpRequest(&self, tool: &AITool) -> Result<HttpRequestData, String> {
        let url = parameterValue(tool, "url");
        let method = optionalParameterValue(tool, "method")
            .map(|value| value.to_uppercase())
            .unwrap_or_else(|| "GET".to_string());
        let headersParam =
            optionalParameterValue(tool, "headers").unwrap_or_else(|| "{}".to_string());
        let bodyParam = parameterValue(tool, "body");
        let bodyType = optionalParameterValue(tool, "body_type")
            .map(|value| value.to_lowercase())
            .unwrap_or_else(|| "json".to_string());
        let useCookies = optionalParameterValue(tool, "use_cookies")
            .map(|value| value.to_lowercase() != "false")
            .unwrap_or(true);

        validateRequestBase(&url, &method)?;
        applyCustomCookies(tool, useCookies, &url);

        let mut headers = parseHeaders(&headersParam)?;
        // A caller that names its own client (a plugin's vendor UA) keeps it.
        if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("user-agent")) {
            headers.push(("User-Agent".to_string(), USER_AGENT_VALUE.to_string()));
        }
        if useCookies {
            pushCookieHeader(&mut headers, &url);
        }

        let mut body = Vec::new();
        if method != "GET" && method != "HEAD" && !bodyParam.trim().is_empty() {
            body = encodeRequestBody(&bodyType, &bodyParam, &mut headers)?;
        }

        buildHostRequest(tool, url, method, headers, body, Vec::new(), Vec::new())
    }

    #[allow(non_snake_case)]
    fn prepareMultipartRequest(&self, tool: &AITool) -> Result<HttpRequestData, String> {
        let url = parameterValue(tool, "url");
        let method = optionalParameterValue(tool, "method")
            .map(|value| value.to_uppercase())
            .unwrap_or_else(|| "POST".to_string());
        let headersParam =
            optionalParameterValue(tool, "headers").unwrap_or_else(|| "{}".to_string());
        let formDataParam =
            optionalParameterValue(tool, "form_data").unwrap_or_else(|| "{}".to_string());
        let filesParam = optionalParameterValue(tool, "files").unwrap_or_else(|| "[]".to_string());

        if url.trim().is_empty() {
            return Err("URL parameter cannot be empty".to_string());
        }
        if !isValidUrl(&url) {
            return Err(format!("Invalid URL format: {url}"));
        }
        if method != "POST" && method != "PUT" {
            return Err(format!(
                "Multipart form requests only support POST and PUT methods, not supported: {method}"
            ));
        }

        let mut headers = parseHeaders(&headersParam)?;
        // A caller that names its own client (a plugin's vendor UA) keeps it.
        if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("user-agent")) {
            headers.push(("User-Agent".to_string(), USER_AGENT_VALUE.to_string()));
        }
        let useCookies = optionalParameterValue(tool, "use_cookies")
            .map(|value| value.to_lowercase() != "false")
            .unwrap_or(true);
        applyCustomCookies(tool, useCookies, &url);
        if useCookies {
            pushCookieHeader(&mut headers, &url);
        }

        let formFields = parseFormFields(&formDataParam)?;
        let fileParts = self.parseFileParts(&filesParam)?;

        buildHostRequest(
            tool,
            url,
            method,
            headers,
            Vec::new(),
            formFields,
            fileParts,
        )
    }

    #[allow(non_snake_case)]
    fn parseFileParts(&self, filesParam: &str) -> Result<Vec<HttpFilePart>, String> {
        let files = match serde_json::from_str::<Value>(filesParam) {
            Ok(Value::Array(array)) => array,
            Ok(_) => return Err("Error parsing file data: files must be a JSON array".to_string()),
            Err(error) => return Err(format!("Error parsing file data: {error}")),
        };
        let mut parts = Vec::new();
        for value in files {
            let Some(object) = value.as_object() else {
                return Err("Error parsing file data: file entry must be a JSON object".to_string());
            };
            let fieldName = object
                .get("field_name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let filePath = object
                .get("file_path")
                .and_then(Value::as_str)
                .unwrap_or("");
            let contentType = object
                .get("content_type")
                .and_then(Value::as_str)
                .unwrap_or("application/octet-stream");
            let fileName = object
                .get("file_name")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    Path::new(filePath)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("")
                        .to_string()
                });
            if fieldName.is_empty() || filePath.is_empty() {
                return Err(
                    "Error parsing file data: field_name and file_path are required".to_string(),
                );
            }
            let context = operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
            let directory = context.as_ref()
                .map(|context| context.fileDirectory(self.runtimeStorageHost.clone()))
                .transpose()?.flatten();
            let content = readUploadFile(&self.fileSystem, directory.as_deref(), filePath)
                .map_err(|error| {
                    format!("File does not exist or cannot be read: {filePath}: {error}")
                })?;
            parts.push(HttpFilePart {
                fieldName: fieldName.to_string(),
                fileName,
                contentType: contentType.to_string(),
                content,
            });
        }
        Ok(parts)
    }
}

#[allow(non_snake_case)]
fn readUploadFile(vfs: &VisualFileSystem, directory: Option<&str>, path: &str) -> Result<Vec<u8>, String> {
    operit_host_api::FileSource::readBytes(&vfs.fileResource(directory, path)?).map_err(|error| error.message)
}

impl AsyncToolExecutor for HttpToolExecutor {
    /// Validates operation arguments before opening a Host request.
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        let required = match self.operation {
            HttpToolOperation::HttpRequest => &["url", "method"][..],
            HttpToolOperation::MultipartRequest => &["url", "method"][..],
            HttpToolOperation::ManageCookies => &["action"][..],
        };
        for name in required {
            if parameterValue(tool, name).trim().is_empty() {
                return ToolValidationResult {
                    valid: false,
                    errorMessage: format!("{name} parameter is required"),
                };
            }
        }
        ToolValidationResult {
            valid: true,
            errorMessage: String::new(),
        }
    }

    /// Declares the effect of the selected HTTP or cookie operation.
    fn accessSpec(&self, tool: &AITool) -> Result<ToolAccessSpec, String> {
        let effect = match self.operation {
            HttpToolOperation::HttpRequest => httpMethodEffect(
                optionalParameterValue(tool, "method")
                    .unwrap_or_else(|| "GET".to_string())
                    .as_str(),
            ),
            HttpToolOperation::MultipartRequest => ToolEffect::WRITE,
            HttpToolOperation::ManageCookies => {
                match parameterValue(tool, "action").to_lowercase().as_str() {
                    "get" | "" => ToolEffect::READ,
                    _ => ToolEffect::WRITE,
                }
            }
        };
        Ok(ToolAccessSpec {
            effect,
            boundary: ToolBoundary::None,
        })
    }

    /// Awaits network callbacks without blocking the caller's runtime thread.
    fn invokeAndStreamAsync<'a>(
        &'a self,
        tool: &'a AITool,
        _context: &'a ToolInvocationContext,
    ) -> ToolInvocationFuture<'a> {
        Box::pin(async move {
            let result = match self.operation {
                HttpToolOperation::HttpRequest => self.tools.httpRequest(tool).await,
                HttpToolOperation::MultipartRequest => self.tools.multipartRequest(tool).await,
                HttpToolOperation::ManageCookies => self.tools.manageCookies(tool),
            };
            vec![result]
        })
    }
}

fn httpMethodEffect(method: &str) -> ToolEffect {
    match method.trim().to_uppercase().as_str() {
        "GET" | "HEAD" | "OPTIONS" | "TRACE" => ToolEffect::READ,
        _ => ToolEffect::WRITE,
    }
}

#[allow(non_snake_case)]
fn validateRequestBase(url: &str, method: &str) -> Result<(), String> {
    if url.trim().is_empty() {
        return Err("URL parameter cannot be empty".to_string());
    }
    if !isValidUrl(url) {
        return Err(format!("Invalid URL format: {url}"));
    }
    if !matches!(
        method,
        "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "OPTIONS" | "PATCH" | "TRACE"
    ) {
        return Err(format!("Unsupported HTTP method: {method}"));
    }
    Ok(())
}

#[allow(non_snake_case)]
fn buildHostRequest(
    tool: &AITool,
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    formFields: Vec<(String, String)>,
    fileParts: Vec<HttpFilePart>,
) -> Result<HttpRequestData, String> {
    let tlsProfile = match optionalParameterValue(tool, "tls_profile") {
        Some(raw) => Some(parseTlsProfile(&raw)?),
        None => None,
    };
    Ok(HttpRequestData {
        tlsProfile,
        url,
        method,
        headers,
        body,
        formFields,
        fileParts,
        connectTimeoutSeconds: optionalParameterValue(tool, "connect_timeout")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(15),
        readTimeoutSeconds: optionalParameterValue(tool, "read_timeout")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(20),
        followRedirects: optionalParameterValue(tool, "follow_redirects")
            .map(|value| value.to_lowercase() != "false")
            .unwrap_or(true),
        ignoreSsl: optionalParameterValue(tool, "ignore_ssl")
            .map(|value| value.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
        proxyHost: parameterValue(tool, "proxy_host"),
        proxyPort: optionalParameterValue(tool, "proxy_port")
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or(0),
    })
}

/// Reads the `tls_profile` parameter: the ClientHello a package asks the Host to present.
///
/// The object names TLS cipher suites, key exchange groups and signature algorithms by
/// IANA id, the ALPN list, and the OCSP-stapling, SCT and GREASE switches. The Host speaks
/// HTTP/1.1 with such a client, so the ALPN list is `http/1.1` alone.
fn parseTlsProfile(raw: &str) -> Result<HttpTlsProfile, String> {
    let value: Value = serde_json::from_str(raw).map_err(|error| format!("tls_profile must be a JSON object: {error}"))?;
    let object = value.as_object().ok_or("tls_profile must be a JSON object")?;
    let ids = |name: &str| -> Result<Vec<u16>, String> {
        let list = object.get(name).and_then(Value::as_array).ok_or_else(|| format!("tls_profile.{name} must be a list of IANA ids"))?;
        if list.is_empty() || list.len() > 64 {
            return Err(format!("tls_profile.{name} must name 1 to 64 ids"));
        }
        list.iter().map(|id| id.as_u64().filter(|id| *id <= u16::MAX as u64).map(|id| id as u16).ok_or_else(|| format!("tls_profile.{name} must be a list of IANA ids"))).collect()
    };
    let alpn = object.get("alpn").and_then(Value::as_array).ok_or("tls_profile.alpn must be a list of protocol ids")?;
    if alpn.len() != 1 || alpn[0].as_str() != Some("http/1.1") {
        return Err("tls_profile.alpn must be [\"http/1.1\"]: the Host speaks HTTP/1.1 with a profile".to_string());
    }
    let switch = |name: &str| -> Result<bool, String> {
        object.get(name).and_then(Value::as_bool).ok_or_else(|| format!("tls_profile.{name} must be true or false"))
    };
    Ok(HttpTlsProfile {
        cipherSuites: ids("cipherSuites")?,
        groups: ids("groups")?,
        signatureAlgorithms: ids("signatureAlgorithms")?,
        alpn: vec![b"http/1.1".to_vec()],
        ocspStapling: switch("ocspStapling")?,
        signedCertificateTimestamps: switch("signedCertificateTimestamps")?,
        grease: switch("grease")?,
    })
}

#[allow(non_snake_case)]
fn isValidUrl(urlString: &str) -> bool {
    Url::parse(urlString)
        .map(|url| url.scheme() == "http" || url.scheme() == "https")
        .unwrap_or(false)
}

#[allow(non_snake_case)]
/// Encodes the request body the way `body_type` names it and gives the request
/// the matching `Content-Type` unless the caller already stated one.
fn encodeRequestBody(
    body_type: &str,
    body_param: &str,
    headers: &mut Vec<(String, String)>,
) -> Result<Vec<u8>, String> {
    // The body type names a default only; a caller that states its own
    // Content-Type (a plugin signing a JSON body it serialised itself, a
    // vendor client with its charset) keeps it instead of sending two.
    let has_content_type = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    let content_type = |default: &str| {
        if has_content_type {
            None
        } else {
            Some(("Content-Type".to_string(), default.to_string()))
        }
    };
    match body_type {
        "base64" => decodeBinaryRequestBody(body_param),
        "json" => {
            headers.extend(content_type("application/json; charset=utf-8"));
            Ok(body_param.as_bytes().to_vec())
        },
        "form" => {
            headers.extend(content_type(
                "application/x-www-form-urlencoded; charset=utf-8",
            ));
            let formObject =
                serde_json::from_str::<Value>(body_param).map_err(|error| error.to_string())?;
            let Some(object) = formObject.as_object() else {
                return Err("form body must be a JSON object".to_string());
            };
            Ok(formUrlEncoded(object).into_bytes())
        },
        "text" => {
            headers.extend(content_type("text/plain; charset=utf-8"));
            Ok(body_param.as_bytes().to_vec())
        },
        "xml" => {
            headers.extend(content_type("application/xml; charset=utf-8"));
            Ok(body_param.as_bytes().to_vec())
        },
        "multipart" => Err(
            "multipart request body type requires dedicated multipart_request tool".to_string(),
        ),
        _ => Err(format!("Unsupported request body type: {body_type}")),
    }
}

fn parseHeaders(headersJson: &str) -> Result<Vec<(String, String)>, String> {
    if headersJson.trim().is_empty() {
        return Ok(Vec::new());
    }
    let value = serde_json::from_str::<Value>(headersJson)
        .map_err(|error| format!("Invalid headers JSON: {error}"))?;
    let Some(object) = value.as_object() else {
        return Err("headers must be a JSON object string".to_string());
    };
    let mut headers = Vec::new();
    for (key, value) in object {
        if key.trim().is_empty() {
            return Err("Invalid header name: empty".to_string());
        }
        headers.push((key.clone(), jsonValueToString(value)));
    }
    Ok(headers)
}

#[allow(non_snake_case)]
fn parseFormFields(formDataParam: &str) -> Result<Vec<(String, String)>, String> {
    let formData = match serde_json::from_str::<Value>(formDataParam) {
        Ok(Value::Object(object)) => object,
        Ok(_) => return Err("Error parsing form data: form_data must be a JSON object".to_string()),
        Err(error) => return Err(format!("Error parsing form data: {error}")),
    };
    Ok(formData
        .into_iter()
        .map(|(key, value)| (key, jsonValueToString(&value)))
        .collect())
}

#[allow(non_snake_case)]
fn formUrlEncoded(object: &Map<String, Value>) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in object {
        serializer.append_pair(key, &jsonValueToString(value));
    }
    serializer.finish()
}

#[allow(non_snake_case)]
fn parseCookies(cookiesJson: &str, urlString: &str) -> Option<Vec<CookieRecord>> {
    let url = Url::parse(urlString).ok()?;
    let host = url.host_str()?.to_string();
    let value = serde_json::from_str::<Value>(cookiesJson).ok()?;
    let object = value.as_object()?;
    let mut cookies = Vec::new();
    for (name, value) in object {
        if let Some(text) = value.as_str() {
            cookies.push(CookieRecord {
                name: name.clone(),
                value: text.to_string(),
                domain: host.clone(),
                path: "/".to_string(),
                expiresAt: None,
                secure: false,
                httpOnly: false,
            });
        } else if let Some(cookieObject) = value.as_object() {
            cookies.push(CookieRecord {
                name: name.clone(),
                value: cookieObject
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                domain: cookieObject
                    .get("domain")
                    .and_then(Value::as_str)
                    .filter(|domain| !domain.trim().is_empty())
                    .unwrap_or(&host)
                    .to_string(),
                path: cookieObject
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|path| !path.trim().is_empty())
                    .unwrap_or("/")
                    .to_string(),
                expiresAt: cookieObject.get("expiresAt").and_then(Value::as_i64),
                secure: cookieObject
                    .get("secure")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                httpOnly: cookieObject
                    .get("httpOnly")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
    }
    Some(cookies)
}

#[allow(non_snake_case)]
fn applyCustomCookies(tool: &AITool, useCookies: bool, url: &str) {
    if let Some(customCookies) =
        optionalParameterValue(tool, "custom_cookies").filter(|value| !value.trim().is_empty())
    {
        if useCookies {
            if let Some(cookies) = parseCookies(&customCookies, url) {
                if let Some(host) = Url::parse(url)
                    .ok()
                    .and_then(|parsed| parsed.host_str().map(str::to_string))
                {
                    cookieStore()
                        .lock()
                        .expect("cookie store mutex poisoned")
                        .insert(host, cookies);
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn saveResponseCookies(url: &str, headers: &[(String, String)]) {
    let Ok(parsedUrl) = Url::parse(url) else {
        return;
    };
    let Some(host) = parsedUrl.host_str() else {
        return;
    };
    let mut cookies = Vec::new();
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("set-cookie") {
            if let Some(cookie) = parseSetCookie(value, host) {
                cookies.push(cookie);
            }
        }
    }
    if !cookies.is_empty() {
        cookieStore()
            .lock()
            .expect("cookie store mutex poisoned")
            .insert(host.to_string(), cookies);
    }
}

#[allow(non_snake_case)]
fn parseSetCookie(raw: &str, host: &str) -> Option<CookieRecord> {
    let mut parts = raw.split(';').map(str::trim);
    let first = parts.next()?;
    let (name, value) = first.split_once('=')?;
    let mut cookie = CookieRecord {
        name: name.to_string(),
        value: value.to_string(),
        domain: host.to_string(),
        path: "/".to_string(),
        expiresAt: None,
        secure: false,
        httpOnly: false,
    };
    for part in parts {
        if part.eq_ignore_ascii_case("secure") {
            cookie.secure = true;
        } else if part.eq_ignore_ascii_case("httponly") {
            cookie.httpOnly = true;
        } else if let Some((key, value)) = part.split_once('=') {
            match key.trim().to_lowercase().as_str() {
                "domain" => cookie.domain = value.trim().trim_start_matches('.').to_string(),
                "path" => cookie.path = value.trim().to_string(),
                "max-age" => cookie.expiresAt = value.trim().parse::<i64>().ok(),
                _ => {}
            }
        }
    }
    Some(cookie)
}

#[allow(non_snake_case)]
fn pushCookieHeader(headers: &mut Vec<(String, String)>, url: &str) {
    let cookieHeader = cookiesForUrl(url)
        .into_iter()
        .map(|cookie| format!("{}={}", cookie.name, cookie.value))
        .collect::<Vec<_>>()
        .join("; ");
    if !cookieHeader.is_empty() {
        headers.push(("Cookie".to_string(), cookieHeader));
    }
}

#[allow(non_snake_case)]
fn cookiesForUrl(url: &str) -> Vec<CookieRecord> {
    let Some(host) = Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
    else {
        return Vec::new();
    };
    cookieStore()
        .lock()
        .expect("cookie store mutex poisoned")
        .get(&host)
        .cloned()
        .unwrap_or_default()
}

#[allow(non_snake_case)]
fn cookiesMapForUrl(url: &str) -> HashMap<String, String> {
    cookiesForUrl(url)
        .into_iter()
        .map(|cookie| (cookie.name, cookie.value))
        .collect()
}

#[allow(non_snake_case)]
fn responseToData(requestUrl: &str, response: HostHttpResponseData) -> ToolResultData {
    saveResponseCookies(requestUrl, &response.headers);
    let contentType = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    let content = String::from_utf8(response.body.clone())
        .unwrap_or_else(|_| "[Binary Content, decoding failed]".to_string());
    ToolResultData::HttpResponseData(HttpResponseData {
        url: response.finalUrl,
        statusCode: response.statusCode,
        statusMessage: response.statusMessage,
        headers: response.headers.into_iter().collect(),
        contentType,
        content,
        contentBase64: Some(STANDARD.encode(&response.body)),
        size: response.body.len() as i32,
        cookies: cookiesMapForUrl(requestUrl),
    })
}

fn successData(tool: &AITool, data: ToolResultData) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: data,
        error: None,
    }
}

#[allow(non_snake_case)]
fn buildHttpResponseData(
    url: &str,
    statusCode: i32,
    statusMessage: &str,
    contentType: &str,
    content: &str,
    _contentBase64: Option<&str>,
    size: usize,
    cookies: &HashMap<String, String>,
) -> String {
    let mut text = String::new();
    text.push_str("HTTP Response:\n");
    text.push_str(&format!("URL: {url}\n"));
    text.push_str(&format!("Status: {statusCode} {statusMessage}\n"));
    text.push_str(&format!("Content-Type: {contentType}\n"));
    text.push_str(&format!("Size: {size} bytes\n"));
    if !cookies.is_empty() {
        text.push_str(&format!("Cookies: {}\n", cookies.len()));
        let mut entries = cookies.iter().collect::<Vec<_>>();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (name, value) in entries.into_iter().take(5) {
            let suffix = if value.chars().count() > 30 {
                "..."
            } else {
                ""
            };
            let preview = value.chars().take(30).collect::<String>();
            text.push_str(&format!("  {name}: {preview}{suffix}\n"));
        }
        if cookies.len() > 5 {
            text.push_str(&format!("  ... and {} more cookies\n", cookies.len() - 5));
        }
    }
    text.push('\n');
    text.push_str("Content Summary:\n");
    text.push_str(content);
    text
}

#[allow(non_snake_case)]
fn cookieStore() -> &'static Mutex<HashMap<String, Vec<CookieRecord>>> {
    COOKIE_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[allow(non_snake_case)]
fn jsonValueToString(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

fn success(tool: &AITool, result: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: stringResultData(result),
        error: None,
    }
}

#[allow(non_snake_case)]
fn errorResult(toolName: &str, message: &str) -> ToolResult {
    ToolResult {
        toolName: toolName.to_string(),
        success: false,
        result: stringResultData(""),
        error: Some(message.to_string()),
    }
}

#[allow(non_snake_case)]
fn toolError(tool: &AITool, result: String, message: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: false,
        result: stringResultData(result),
        error: Some(message),
    }
}

#[allow(non_snake_case)]
fn parameterValue(tool: &AITool, name: &str) -> String {
    optionalParameterValue(tool, name).unwrap_or_default()
}

#[allow(non_snake_case)]
fn optionalParameterValue(tool: &AITool, name: &str) -> Option<String> {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.clone())
}

/// Decodes an explicitly selected binary request body without adding a textual content type.
#[allow(non_snake_case)]
fn decodeBinaryRequestBody(value: &str) -> Result<Vec<u8>, String> {
    STANDARD
        .decode(value)
        .map_err(|error| format!("Invalid base64 request body: {error}"))
}

#[cfg(test)]
mod request_body_tests {
    use super::encodeRequestBody;

    fn body_type_headers(
        body_type: &str,
        headers: &[(&str, &str)],
    ) -> Vec<(String, String)> {
        let mut headers = headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        encodeRequestBody(body_type, "{\"a\":1}", &mut headers).unwrap();
        headers
    }

    /// A plugin that serialises and signs its own JSON keeps the Content-Type it
    /// sends; the text body type must not add a second, conflicting one.
    #[test]
    fn caller_content_type_wins_over_the_body_type_default() {
        let headers = body_type_headers(
            "text",
            &[("content-type", "application/json"), ("Accept", "application/json")],
        );
        assert_eq!(
            headers,
            vec![
                ("content-type".to_string(), "application/json".to_string()),
                ("Accept".to_string(), "application/json".to_string()),
            ]
        );
    }

    #[test]
    fn body_type_names_the_content_type_when_the_caller_does_not() {
        assert_eq!(
            body_type_headers("text", &[]),
            vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())]
        );
        assert_eq!(
            body_type_headers("json", &[]),
            vec![(
                "Content-Type".to_string(),
                "application/json; charset=utf-8".to_string()
            )]
        );
        assert_eq!(
            body_type_headers("form", &[]),
            vec![(
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded; charset=utf-8".to_string()
            )]
        );
    }

    #[test]
    fn form_bodies_are_url_encoded_and_unknown_types_rejected() {
        let mut headers = Vec::new();
        let body = encodeRequestBody("form", "{\"a\":\"x y\"}", &mut headers).unwrap();
        assert_eq!(body, b"a=x+y");
        assert!(encodeRequestBody("multipart", "{}", &mut headers).is_err());
        assert!(encodeRequestBody("yaml", "{}", &mut headers).is_err());
    }
}

#[cfg(test)]
mod binary_body_tests {
    use super::decodeBinaryRequestBody;

    /// Preserves non-UTF-8 bytes instead of uploading their base64 text representation.
    #[test]
    fn decodes_exact_binary_body() {
        assert_eq!(decodeBinaryRequestBody("AP+A/w==").unwrap(), [0, 255, 128, 255]);
        assert!(decodeBinaryRequestBody("").unwrap().is_empty());
    }

    /// Rejects invalid binary input before any HTTP host request is executed.
    #[test]
    fn rejects_malformed_binary_body() {
        assert!(decodeBinaryRequestBody("not base64?").is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn multipart_reads_virtual_paths_from_runtime_storage() {
        use super::*;
        use operit_host_native_filesystem::PosixFileSystemHost;
        let root = std::env::temp_dir().join(format!("operit-upload-test-{}", uuid::Uuid::new_v4()));

        let host = Arc::new(PosixFileSystemHost::new());
        let vfs = VisualFileSystem::builtinOnly(host.clone(), root.clone(), root.join("workspaces"));
        vfs.makeDirectory("/operitapp/data/uploads", true).unwrap();
        vfs.writeFileBytes("/operitapp/data/uploads/file.bin", &[0, 255, 1]).unwrap();
        for path in ["/operitapp/data/uploads/file.bin", "/app/data/uploads/file.bin", "file.bin", "./file.bin", "../uploads/file.bin"] {
            assert_eq!(readUploadFile(&vfs, Some("/operitapp/data/uploads"), path).unwrap(), [0, 255, 1]);
        }
        assert!(readUploadFile(&vfs, None, "file.bin").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}

mod response {
    //! Buffered HTTP results collected from cancellable Host response callbacks.

    use operit_host_api::{HttpHost, HttpRequestData, HttpResponseData, HttpResponseHead};
    use std::sync::{Arc, Mutex};
    use tokio::sync::oneshot;

    struct ResponseState {
        response: Option<HttpResponseData>,
        completion: Option<oneshot::Sender<Result<HttpResponseData, String>>>,
    }

    impl ResponseState {
        /// Accepts exactly one response head before any body bytes.
        fn head(&mut self, head: HttpResponseHead) {
            if self.completion.is_none() {
                return;
            }
            if self.response.is_some() {
                self.finish(Err("HTTP Host sent duplicate response headers".into()));
                return;
            }
            self.response = Some(HttpResponseData {
                finalUrl: head.finalUrl,
                statusCode: head.statusCode,
                statusMessage: head.statusMessage,
                headers: head.headers,
                body: Vec::new(),
            });
        }

        /// Appends ordered chunks directly without retaining an unconsumed event queue.
        fn bytes(&mut self, bytes: Vec<u8>) {
            if self.completion.is_none() {
                return;
            }
            match &mut self.response {
                Some(response) => response.body.extend_from_slice(&bytes),
                None => self.finish(Err(
                    "HTTP Host sent body bytes before response headers".into()
                )),
            }
        }

        /// Completes a fully read response or preserves the Host's transport error.
        fn closed(&mut self, result: Result<(), String>) {
            let response = result.and_then(|()| {
                self.response
                    .take()
                    .ok_or_else(|| "HTTP Host closed without response headers".into())
            });
            self.finish(response);
        }

        /// Releases partial data before waking the asynchronous caller.
        fn finish(&mut self, result: Result<HttpResponseData, String>) {
            self.response = None;
            if let Some(completion) = self.completion.take() {
                let _ = completion.send(result);
            }
        }
    }

    struct RequestGuard {
        host: Arc<dyn HttpHost>,
        id: String,
        state: Arc<Mutex<ResponseState>>,
    }

    impl Drop for RequestGuard {
        /// Cancels connection and body reads on completion, error, or dropped invocation.
        fn drop(&mut self) {
            self.state
                .lock()
                .expect("HTTP response state poisoned")
                .finish(Err("HTTP request dropped".into()));
            let _ = self.host.closeHttpByteStream(&self.id);
        }
    }

    /// Awaits a buffered response through the Host's asynchronous stream and timeout policy.
    pub(super) async fn request(
        host: Arc<dyn HttpHost>,
        request: HttpRequestData,
    ) -> Result<HttpResponseData, String> {
        let (completion, receiver) = oneshot::channel();
        let state = Arc::new(Mutex::new(ResponseState {
            response: None,
            completion: Some(completion),
        }));
        let guard = RequestGuard {
            host,
            id: format!("http-tool-{}", uuid::Uuid::new_v4()),
            state: state.clone(),
        };
        let headState = state.clone();
        let bytesState = state.clone();
        guard
            .host
            .openHttpResponseStream(
                guard.id.clone(),
                request,
                Arc::new(move |head| {
                    headState
                        .lock()
                        .expect("HTTP response state poisoned")
                        .head(head)
                }),
                Arc::new(move |bytes| {
                    bytesState
                        .lock()
                        .expect("HTTP response state poisoned")
                        .bytes(bytes)
                }),
                Arc::new(move |result| {
                    state
                        .lock()
                        .expect("HTTP response state poisoned")
                        .closed(result)
                }),
            )
            .map_err(|error| error.to_string())?;
        receiver
            .await
            .map_err(|_| "HTTP Host disconnected without completion".to_string())?
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use operit_host_api::{
            HostError, HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
            HttpDownloadResult, HttpImageDelivery, HttpStreamChunkCallback, HttpStreamClosedCallback,
            HttpStreamHost, HttpStreamOpenedCallback, HttpStreamResponseCallback,
        };
        use std::task::Poll;

        struct Callbacks {
            head: HttpStreamResponseCallback,
            bytes: HttpStreamChunkCallback,
            closed: HttpStreamClosedCallback,
        }

        #[derive(Default)]
        struct PendingHost {
            callbacks: Mutex<Option<Callbacks>>,
            requests: Mutex<Vec<HttpRequestData>>,
            cancelled: Mutex<Vec<String>>,
            rejectOpen: bool,
        }

        impl HttpStreamHost for PendingHost {
            /// Rejects the byte-only API because buffered tools need HTTP error metadata too.
            fn openHttpByteStream(
                &self,
                _id: String,
                _request: HttpRequestData,
                _opened: HttpStreamOpenedCallback,
                _bytes: HttpStreamChunkCallback,
                _closed: HttpStreamClosedCallback,
            ) -> HostResult<()> {
                panic!("HTTP tools must request response metadata")
            }

            /// Retains callbacks while allowing the caller's first poll to return immediately.
            fn openHttpResponseStream(
                &self,
                _id: String,
                request: HttpRequestData,
                head: HttpStreamResponseCallback,
                bytes: HttpStreamChunkCallback,
                closed: HttpStreamClosedCallback,
            ) -> HostResult<()> {
                self.requests.lock().unwrap().push(request);
                if self.rejectOpen {
                    return Err(HostError::new("cannot open stream"));
                }
                *self.callbacks.lock().unwrap() = Some(Callbacks {
                    head,
                    bytes,
                    closed,
                });
                Ok(())
            }

            /// Calls close reentrantly to verify cancellation does not retain the response mutex.
            fn closeHttpByteStream(&self, id: &str) -> HostResult<()> {
                self.cancelled.lock().unwrap().push(id.to_string());
                if let Some(callbacks) = self.callbacks.lock().unwrap().take() {
                    (callbacks.closed)(Err("cancelled".into()));
                }
                Ok(())
            }
        }

        impl HttpHost for PendingHost {
            /// Declares byte delivery for this deterministic Host.
            fn imageDelivery(&self) -> HttpImageDelivery {
                HttpImageDelivery::Bytes
            }

            /// Fails immediately if the synchronous request path is ever reintroduced.
            fn executeHttpRequest(&self, _request: HttpRequestData) -> HostResult<HttpResponseData> {
                panic!("HTTP tools must not execute blocking requests")
            }

            /// Rejects unrelated download operations.
            fn downloadFiles(
                &self,
                _request: HttpDownloadRequest,
                _control: HttpDownloadControl,
                _progress: HttpDownloadProgressCallback,
            ) -> HostResult<HttpDownloadResult> {
                panic!("unexpected download")
            }
        }

        /// Builds a request with explicit timeout and transport settings to verify forwarding.
        fn input() -> HttpRequestData {
            HttpRequestData {
                tlsProfile: None,
                url: "https://test.invalid/upload".into(),
                method: "POST".into(),
                headers: vec![("authorization".into(), "fixture".into())],
                body: vec![0, 255],
                formFields: vec![],
                fileParts: vec![],
                connectTimeoutSeconds: 7,
                readTimeoutSeconds: 11,
                followRedirects: false,
                ignoreSsl: false,
                proxyHost: String::new(),
                proxyPort: 0,
            }
        }

        /// Builds response metadata, including a final URL different from the request URL.
        fn head() -> HttpResponseHead {
            HttpResponseHead {
                finalUrl: "https://test.invalid/final".into(),
                statusCode: 403,
                statusMessage: "Forbidden".into(),
                headers: vec![("x-fixture".into(), "value".into())],
            }
        }

        /// Returns Pending during header and body waits, preserving status, binary bytes and policy.
        #[tokio::test(flavor = "current_thread")]
        async fn response_waits_yield_and_preserve_http_results() {
            let host = Arc::new(PendingHost::default());
            let mut response = Box::pin(request(host.clone(), input()));
            assert!(matches!(
                futures_util::poll!(response.as_mut()),
                Poll::Pending
            ));
            let sent = host.requests.lock().unwrap()[0].clone();
            assert_eq!(sent, input());
            {
                let callbacks = host.callbacks.lock().unwrap();
                let callbacks = callbacks.as_ref().unwrap();
                (callbacks.head)(head());
                (callbacks.bytes)(vec![0, 255]);
            }
            assert!(matches!(
                futures_util::poll!(response.as_mut()),
                Poll::Pending
            ));
            {
                let callbacks = host.callbacks.lock().unwrap();
                let callbacks = callbacks.as_ref().unwrap();
                (callbacks.bytes)(vec![128, 1]);
                (callbacks.closed)(Ok(()));
            }
            assert_eq!(
                response.await.unwrap(),
                HttpResponseData {
                    finalUrl: head().finalUrl,
                    statusCode: 403,
                    statusMessage: head().statusMessage,
                    headers: head().headers,
                    body: vec![0, 255, 128, 1],
                }
            );
            assert_eq!(host.cancelled.lock().unwrap().len(), 1);
        }

        /// Dropping either a header wait or a partial-body wait cancels the Host immediately.
        #[tokio::test(flavor = "current_thread")]
        async fn dropping_invocation_cancels_header_and_body_reads() {
            for partialBody in [false, true] {
                let host = Arc::new(PendingHost::default());
                let mut response = Box::pin(request(host.clone(), input()));
                assert!(futures_util::poll!(response.as_mut()).is_pending());
                if partialBody {
                    let callbacks = host.callbacks.lock().unwrap();
                    let callbacks = callbacks.as_ref().unwrap();
                    (callbacks.head)(head());
                    (callbacks.bytes)(vec![42; 4096]);
                }
                drop(response);
                assert_eq!(host.cancelled.lock().unwrap().len(), 1);
                assert!(host.callbacks.lock().unwrap().is_none());
            }
        }

        /// Host timeout and network errors terminate without returning a partial success or retrying.
        #[tokio::test(flavor = "current_thread")]
        async fn host_failures_preserve_cause_and_never_replay() {
            for cause in ["response body timed out", "connection reset"] {
                let host = Arc::new(PendingHost::default());
                let mut response = Box::pin(request(host.clone(), input()));
                assert!(futures_util::poll!(response.as_mut()).is_pending());
                {
                    let callbacks = host.callbacks.lock().unwrap();
                    let callbacks = callbacks.as_ref().unwrap();
                    (callbacks.head)(head());
                    (callbacks.bytes)(vec![42]);
                    (callbacks.closed)(Err(cause.into()));
                }
                assert_eq!(response.await.unwrap_err(), cause);
                assert_eq!(host.requests.lock().unwrap().len(), 1);
                assert_eq!(host.cancelled.lock().unwrap().len(), 1);
            }
        }

        /// Invalid callback ordering and opening failures release the request on every exit path.
        #[tokio::test(flavor = "current_thread")]
        async fn invalid_responses_and_open_failures_cancel() {
            for mode in 0..3 {
                let host = Arc::new(PendingHost::default());
                let mut response = Box::pin(request(host.clone(), input()));
                assert!(futures_util::poll!(response.as_mut()).is_pending());
                {
                    let callbacks = host.callbacks.lock().unwrap();
                    let callbacks = callbacks.as_ref().unwrap();
                    match mode {
                        0 => (callbacks.bytes)(vec![42]),
                        1 => (callbacks.closed)(Ok(())),
                        _ => {
                            (callbacks.head)(head());
                            (callbacks.head)(head());
                        }
                    }
                }
                assert!(response.await.is_err());
                assert_eq!(host.cancelled.lock().unwrap().len(), 1);
            }
            let host = Arc::new(PendingHost {
                rejectOpen: true,
                ..PendingHost::default()
            });
            assert_eq!(
                request(host.clone(), input()).await.unwrap_err(),
                "cannot open stream"
            );
            assert_eq!(host.requests.lock().unwrap().len(), 1);
            assert_eq!(host.cancelled.lock().unwrap().len(), 1);
        }
    }
}
