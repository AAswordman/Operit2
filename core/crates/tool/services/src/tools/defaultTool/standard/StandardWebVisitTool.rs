use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use operit_host_api::{WebVisitHost, WebVisitRequest, WebVisitResult};
use operit_vfs::VisualFileSystem::VisualFileSystem;
use url::Url;

use operit_tools::tools::ToolResultDataClasses::{
    stringResultData, FromHostResult, LinkData, ToolResultData, VisitWebResultData,
};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{
    AITool, ToolAccessSpec, ToolBoundary, ToolEffect, AsyncToolExecutor, ToolInvocationContext, ToolInvocationFuture, ToolValidationResult,
};

#[derive(Clone)]
/// Web visit tool backed by a host-provided page fetcher and extractor.
pub struct StandardWebVisitTool {
    pub webVisitHost: Option<Arc<dyn WebVisitHost>>,
    fileSystem: VisualFileSystem,
}

struct VisitCache {
    entries: HashMap<String, VisitWebResultData>,
    order: VecDeque<String>,
}
impl VisitCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}
static VISIT_CACHE: OnceLock<Mutex<VisitCache>> = OnceLock::new();
const MAX_CACHED_VISITS: usize = 8;
fn visitCache() -> &'static Mutex<VisitCache> {
    VISIT_CACHE.get_or_init(|| Mutex::new(VisitCache::new()))
}

const USER_AGENT_DESKTOP: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36";
const USER_AGENT_ANDROID: &str = "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36";
const MAX_INLINE_VISIT_CONTENT_CHARS: usize = 12_000;
const MAX_INLINE_VISIT_CONTENT_PREVIEW_CHARS: usize = 8_000;

#[allow(non_snake_case)]
fn webVisitResultToVisitData(value: WebVisitResult) -> VisitWebResultData {
    VisitWebResultData {
        url: value.url,
        title: value.title,
        content: value.content,
        metadata: value.metadata.into_iter().collect(),
        links: value.links.into_iter().map(LinkData::from_host).collect(),
        imageLinks: value.imageLinks,
        visitKey: None,
        contentSavedTo: None,
        contentTruncated: false,
        originalContentLength: None,
    }
}

impl StandardWebVisitTool {
    pub const VISIT_KEY_EXPIRED_MESSAGE: &'static str =
        "Unknown or expired visit key; only the most recent web visits stay available. Visit the page again to get a new key.";

    /// Creates a web visit tool from host-provided visit and file services.
    pub fn new(
        webVisitHost: Option<Arc<dyn WebVisitHost>>,
        fileSystem: VisualFileSystem,
    ) -> Self {
        Self {
            webVisitHost,
            fileSystem,
        }
    }

    #[allow(non_snake_case)]
    /// Returns a cached visit result by visit key.
    pub fn getCachedVisitResult(visitKey: &str) -> Option<VisitWebResultData> {
        if visitKey.trim().is_empty() {
            return None;
        }
        visitCache()
            .lock()
            .expect("visit cache mutex poisoned")
            .entries
            .get(visitKey)
            .cloned()
    }

    #[allow(non_snake_case)]
    fn putCachedVisitResult(result: VisitWebResultData) {
        let Some(key) = result.visitKey.clone() else {
            return;
        };
        let mut cache = visitCache()
            .lock()
            .expect("visit cache mutex poisoned");
        cache.order.retain(|existing| existing != &key);
        cache.order.push_back(key.clone());
        cache.entries.insert(key, result);
        while cache.order.len() > MAX_CACHED_VISITS {
            if let Some(expired) = cache.order.pop_front() {
                cache.entries.remove(&expired);
            }
        }
    }

    #[allow(non_snake_case)]
    async fn visitWebPage(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        userAgent: &str,
        includeImageLinks: bool,
    ) -> Result<VisitWebResultData, String> {
        let Some(host) = self.webVisitHost.as_ref() else {
            return Err("WebVisitHost is not registered for this runtime.".to_string());
        };
        host.visitWeb(WebVisitRequest {
            url: url.to_string(),
            headers: headers
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            userAgent: userAgent.to_string(),
            includeImageLinks,
        })
        .await.map(webVisitResultToVisitData)
        .map_err(|error| error.message)
    }

    #[allow(non_snake_case)]
    fn persistVisitContentIfNeeded(
        &self,
        resultData: VisitWebResultData,
    ) -> Result<VisitWebResultData, String> {
        if resultData.content.len() <= MAX_INLINE_VISIT_CONTENT_CHARS {
            return Ok(resultData);
        }
        let outputFile = writeVisitResultToFile(&self.fileSystem, &resultData)?;
        let preview = buildInlineContentPreview(&resultData.content, &outputFile);
        Ok(resultData.copy_with_preview(preview, outputFile))
    }

    #[allow(non_snake_case)]
    fn buildFullVisitResultText(resultData: &VisitWebResultData) -> String {
        let mut sb = String::new();
        if let Some(visitKey) = &resultData.visitKey {
            sb.push_str(&format!("Visit key: {visitKey}\n"));
        }
        if !resultData.title.trim().is_empty() {
            sb.push_str(&format!("Title: {}\n", resultData.title));
        }
        sb.push_str(&format!("URL: {}\n", resultData.url));
        if !resultData.metadata.is_empty() {
            sb.push('\n');
            sb.push_str("Metadata:\n");
            let mut entries = resultData.metadata.iter().collect::<Vec<_>>();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (key, value) in entries {
                sb.push_str(&format!("{key}: {value}\n"));
            }
        }
        if !resultData.links.is_empty() {
            sb.push('\n');
            sb.push_str("Results:\n");
            for (index, link) in resultData.links.iter().enumerate() {
                sb.push_str(&format!("[{}] {}\n", index + 1, link.text));
                sb.push_str(&format!("    URL: {}\n", link.url));
            }
        }
        if !resultData.imageLinks.is_empty() {
            sb.push('\n');
            sb.push_str("Images:\n");
            for (index, link) in resultData.imageLinks.iter().enumerate() {
                let name = link
                    .rsplit('/')
                    .next()
                    .and_then(|part| part.split('?').next())
                    .filter(|part| !part.is_empty())
                    .unwrap_or("image");
                sb.push_str(&format!("[{}] {}\n", index + 1, name));
                sb.push_str(&format!("    URL: {}\n", link));
            }
        }
        sb.push('\n');
        sb.push_str("Content:\n");
        sb.push_str(&resultData.content);
        sb
    }
}

impl AsyncToolExecutor for StandardWebVisitTool {
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        let url = parameterValue(tool, "url");
        let visitKey = parameterValue(tool, "visit_key");
        let linkNumber = parameterValue(tool, "link_number");
        let isUrlVisit = !url.trim().is_empty();
        let isKeyVisit = !visitKey.trim().is_empty() && !linkNumber.trim().is_empty();
        if isUrlVisit || isKeyVisit {
            ToolValidationResult {
                valid: true,
                errorMessage: String::new(),
            }
        } else {
            ToolValidationResult {
                valid: false,
                errorMessage:
                    "Either 'url' or both 'visit_key' and 'link_number' must be provided."
                        .to_string(),
            }
        }
    }

    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: ToolEffect::READ,
            boundary: ToolBoundary::None,
        })
    }

    /// Executes an independent request through the owning resource services.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, _: &'a ToolInvocationContext) -> ToolInvocationFuture<'a> {
        Box::pin(async move { vec![self.invoke(tool).await] })
    }
}

impl StandardWebVisitTool {
    #[allow(non_snake_case)]
    /// Visits a URL or a cached result link and returns extracted page content.
    pub async fn invoke(&self, tool: &AITool) -> ToolResult {
        let url = parameterValue(tool, "url");
        let visitKey = parameterValue(tool, "visit_key");
        let linkNumberStr = parameterValue(tool, "link_number");
        let includeImageLinks =
            parseBoolean(optionalParameterValue(tool, "include_image_links").as_deref());
        let headersParam = optionalParameterValue(tool, "headers");
        let userAgentParam = optionalParameterValue(tool, "user_agent");
        let userAgentPresetParam = optionalParameterValue(tool, "user_agent_preset");

        let targetUrl = match resolveTargetUrl(&url, &visitKey, &linkNumberStr) {
            Ok(targetUrl) => targetUrl,
            Err(message) => {
                return toolError(tool, String::new(), message);
            }
        };

        let Some(parsedUrl) = Url::parse(&targetUrl).ok() else {
            return toolError(
                tool,
                String::new(),
                format!("Unsupported URL scheme: unknown"),
            );
        };
        if parsedUrl.scheme() != "http" && parsedUrl.scheme() != "https" {
            return toolError(
                tool,
                String::new(),
                format!("Unsupported URL scheme: {}", parsedUrl.scheme()),
            );
        }

        let headers = match parseHeaders(headersParam.as_deref()) {
            Ok(headers) => headers,
            Err(error) => return toolError(tool, String::new(), error),
        };
        let userAgent =
            resolveUserAgent(userAgentPresetParam.as_deref(), userAgentParam.as_deref());

        match self.visitWebPage(&targetUrl, &headers, &userAgent, includeImageLinks).await {
            Ok(resultData) => {
                let visitKey = uuid::Uuid::new_v4().to_string();
                let mut stored = resultData.clone();
                stored.visitKey = Some(visitKey.clone());
                let stored = match self.persistVisitContentIfNeeded(stored.clone()) {
                    Ok(stored) => stored,
                    Err(_) => stored,
                };
                Self::putCachedVisitResult(stored.clone());
                toolResultFromVisitWebData(tool, stored)
            }
            Err(error) => toolError(
                tool,
                String::new(),
                format!("Error visiting web page: {error}"),
            ),
        }
    }
}

#[allow(non_snake_case)]
fn resolveTargetUrl(url: &str, visitKey: &str, linkNumberStr: &str) -> Result<String, String> {
    if !visitKey.trim().is_empty() && !linkNumberStr.trim().is_empty() {
        let linkNumber = linkNumberStr
            .trim()
            .parse::<usize>()
            .map_err(|_| "Invalid link number.".to_string())?;
        let cached = StandardWebVisitTool::getCachedVisitResult(visitKey)
            .ok_or_else(|| StandardWebVisitTool::VISIT_KEY_EXPIRED_MESSAGE.to_string())?;
        let link = cached
            .links
            .get(linkNumber.saturating_sub(1))
            .ok_or_else(|| "Link number out of bounds.".to_string())?;
        return Ok(link.url.clone());
    }
    if !url.trim().is_empty() {
        return Ok(url.trim().to_string());
    }
    Err("Either 'url' or both 'visit_key' and 'link_number' must be provided.".to_string())
}

#[allow(non_snake_case)]
fn toolResultFromVisitWebData(tool: &AITool, result: VisitWebResultData) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: ToolResultData::VisitWebResultData(result),
        error: None,
    }
}

#[allow(non_snake_case)]
fn parseHeaders(headersJson: Option<&str>) -> Result<HashMap<String, String>, String> {
    let Some(raw) = headersJson.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(HashMap::new());
    };
    let value = serde_json::from_str::<serde_json::Value>(raw)
        .map_err(|error| format!("Invalid headers JSON: {error}"))?;
    let Some(object) = value.as_object() else {
        return Err("headers must be a JSON object string".to_string());
    };
    let mut headers = HashMap::new();
    for (key, value) in object {
        let Some(text) = value.as_str() else {
            return Err(format!("headers.{key} must be a string"));
        };
        headers.insert(key.clone(), text.to_string());
    }
    Ok(headers)
}

#[allow(non_snake_case)]
fn resolveUserAgent(preset: Option<&str>, overrideValue: Option<&str>) -> String {
    if let Some(value) = overrideValue
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return value.to_string();
    }
    match preset.map(|value| value.trim().to_lowercase()).as_deref() {
        Some("android") | Some("mobile_android") | Some("mobile") => USER_AGENT_ANDROID.to_string(),
        _ => USER_AGENT_DESKTOP.to_string(),
    }
}

#[allow(non_snake_case)]
fn parseBoolean(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|value| value.trim().to_lowercase()),
        Some(value) if value == "true" || value == "1" || value == "yes" || value == "y" || value == "on"
    )
}

#[allow(non_snake_case)]
fn writeVisitResultToFile(
    vfs: &VisualFileSystem,
    resultData: &VisitWebResultData,
) -> Result<String, String> {
    const VISIT_OUTPUT_DIRECTORY: &str = "/operitapp/data/temp/visit_web";
    vfs
        .makeDirectory(VISIT_OUTPUT_DIRECTORY, true)
        .map_err(|error| error.to_string())?;
    let hostRaw = Url::parse(&resultData.url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| "page".to_string())
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    let host = hostRaw.trim_matches('_').to_string();
    let filePath = format!(
        "{VISIT_OUTPUT_DIRECTORY}/visit_web_{}_{}_{}.txt",
        host,
        operit_host_api::TimeUtils::currentTimeMillis(),
        &uuid::Uuid::new_v4().to_string()[..8]
    );
    let text = StandardWebVisitTool::buildFullVisitResultText(resultData);
    vfs
        .writeFile(&filePath, &text, false)
        .map_err(|error| error.to_string())?;
    Ok(filePath)
}

#[allow(non_snake_case)]
fn buildInlineContentPreview(fullContent: &str, savedPath: &str) -> String {
    let preview = fullContent
        .chars()
        .take(MAX_INLINE_VISIT_CONTENT_PREVIEW_CHARS)
        .collect::<String>();
    format!(
        "{preview}\n\n[Content truncated. Full content saved to file: {}]",
        savedPath
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod storage_tests {
    use super::*;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_vfs::VfsPath;

    #[test]
    fn long_visit_is_saved_through_vfs_and_readable_by_virtual_path() {
        let root = std::env::temp_dir().join(format!("operit-visit-test-{}", uuid::Uuid::new_v4()));

        let host = Arc::new(PosixFileSystemHost::new());
        let tool = StandardWebVisitTool::new(None, VisualFileSystem::builtinOnly(host.clone(), root.clone(), root.join("workspaces")));
        let content = "page content ".repeat(2000);
        let result = webVisitResultToVisitData(WebVisitResult {
            url: "https://example.com/".into(), title: "Example".into(), content: content.clone(),
            metadata: vec![], links: vec![], imageLinks: vec![],
        });
        let result = tool.persistVisitContentIfNeeded(result).unwrap();
        let path = result.contentSavedTo.unwrap();
        assert!(path.starts_with("/operitapp/data/temp/visit_web/"));
        assert!(result.contentTruncated);
        let vfs = VisualFileSystem::builtinOnly(host, root.clone(), root.join("workspaces"));
        assert!(vfs.readFile(&path).unwrap().contains(&content));
        std::fs::remove_dir_all(root).unwrap();
    }
}

trait VisitWebResultPreview {
    /// Replaces full content with its persisted inline preview metadata.
    fn copy_with_preview(self, preview: String, savedPath: String) -> Self;
}

impl VisitWebResultPreview for VisitWebResultData {
    /// Replaces full content with its persisted inline preview metadata.
    fn copy_with_preview(mut self, preview: String, savedPath: String) -> Self {
        let originalLength = self.content.chars().count();
        self.content = preview;
        self.contentSavedTo = Some(savedPath);
        self.contentTruncated = true;
        self.originalContentLength = Some(originalLength);
        self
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
