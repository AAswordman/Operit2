use std::collections::BTreeMap;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{Map, Value};

use operit_host_api::HostManager::HostManager;
use operit_host_api::TimeUtils::tryCurrentTimeMillisU128;
use operit_vfs::VfsPath;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_tools::tools::mcp::MCPManager::MCPManager;
use operit_tools::tools::mcp::MCPToolParameter::MCPToolParameter;
use operit_tools::tools::ToolExecutionLimits::ToolExecutionLimits;
use operit_tools::tools::ToolResultDataClasses::stringResultData;
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{
    AITool, ToolAccessSpec, ToolBoundary, ToolEffect, AsyncToolExecutor, ToolInvocationFuture,
    ToolRuntimeContext, ToolValidationResult,
};
use operit_util::AppLogger::AppLogger;
use operit_util::ImagePoolManager::ImagePoolManager;
use operit_util::MediaLinkBuilder::MediaLinkBuilder;
use operit_util::RuntimeStorageLayout::RUNTIME_CLEAN_ON_EXIT_DIR_PATH;

const TAG: &str = "MCPToolExecutor";
const REPLACEMENT_CHARACTER: char = '\u{FFFD}';

struct ArgumentIntegrityViolation {
    parameter_name: String,
    replacement_character_count: usize,
    character_offset: usize,
    utf8_byte_offset: usize,
}

/// Filesystem destination persisting MCP image payloads into the caller's
/// current file directory (bound workspace or chat output area), so images
/// stay reachable through `read_file` after the in-memory pool recycles them.
struct ImageSaveTarget {
    vfs: VisualFileSystem,
    directory: String,
}

impl ImageSaveTarget {
    /// Resolves the caller's file directory into a writable target; any missing
    /// piece (turn, storage, hosts, roots, directory) disables persistence.
    fn resolve(host: &HostManager, turn: Option<&ToolRuntimeContext>) -> Option<Self> {
        let turn = turn?;
        let storage = host.runtimeStorageHost.clone()?;
        let directory = turn.fileDirectory(storage.clone()).ok()??;
        match (host).vfs() {
            Ok(vfs) => Some(Self { vfs, directory }),
            Err(error) => {
                AppLogger::w(TAG, &format!("MCP image persistence unavailable: {error}"));
                None
            }
        }
    }

    /// Writes image bytes under the target directory and returns the VFS path.
    fn save(&self, extension: &str, bytes: &[u8]) -> Result<String, String> {
        let timestampMs = tryCurrentTimeMillisU128()?;
        let fileName = format!("mcp-{timestampMs}-{}.{extension}", uuid::Uuid::new_v4().simple());
        let path = format!("{}/{}", self.directory.trim_end_matches('/'), fileName);
        self.vfs.writeFileBytes(&path, bytes).map(|()| path)
    }
}

#[derive(Clone)]
/// Tool executor that dispatches package-qualified calls to MCP servers.
pub struct MCPToolExecutor {
    mcpManager: MCPManager,
    host: HostManager,
}

impl MCPToolExecutor {
    /// Creates an MCP tool executor backed by the shared MCP manager; the host
    /// supplies filesystem capability for persisting returned image payloads.
    pub fn new(mcpManager: MCPManager, host: HostManager) -> Self {
        Self { mcpManager, host }
    }

    #[allow(non_snake_case)]
    /// Persists complete oversized text before returning a preview with a readable VFS path.
    fn prepareTextResult(&self, result: String) -> Result<String, String> {
        let maxResultLength = ToolExecutionLimits::MAX_TEXT_RESULT_LENGTH;
        let Some((previewEnd, _)) = result.char_indices().nth(maxResultLength) else {
            return Ok(result);
        };
        let persist = || -> Result<String, String> {
            let vfs = self.host.vfs()?;
            let directory = VfsPath::runtimeDataPath(RUNTIME_CLEAN_ON_EXIT_DIR_PATH)?;
            vfs.makeDirectory(&directory, true)?;
            let path = VfsPath::joinVfsPath(
                &directory,
                &format!("mcp-result-{}.txt", uuid::Uuid::new_v4()),
            )?;
            vfs.writeFile(&path, &result, false)?;
            Ok(path)
        };
        let path = persist().map_err(|error| format!(
            "The MCP call completed, but its full result could not be saved: {error}. Do not repeat the MCP call just to retrieve its output; it may have side effects."
        ))?;
        let preview = &result[..previewEnd];
        let totalLength = maxResultLength + result[previewEnd..].chars().count();
        let nextLine = preview.bytes().filter(|byte| *byte == b'\n').count() + 1;
        Ok(format!(
            "[MCP result preview: showing {maxResultLength} of {totalLength} characters. Full result saved to {path}. Use read_file with path=\"{path}\", offset={nextLine}, limit=200 to read the remaining content (offset is a 1-based line number; the last preview line may be incomplete). Follow read_file's continuation offsets for further pages.]\n\n{preview}"
        ))
    }

    #[allow(non_snake_case)]
    fn extractContentFromResult(
        &self,
        resultData: Option<&Value>,
        saveTarget: Option<&ImageSaveTarget>,
        inlineLimit: usize,
    ) -> String {
        let Some(resultData) = resultData else {
            return "{}".to_string();
        };
        let mut imageBudget = ImagePoolManager::max_pool_size();
        let contentText = resultData
            .get("content")
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .map(|items| {
                items
                    .iter()
                    .map(|contentItem| self.extractContentItem(contentItem, &mut imageBudget, saveTarget, inlineLimit))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();

        let metadataText = resultData
            .as_object()
            .map(|object| {
                let metadata = object
                    .iter()
                    .filter(|(key, _)| key.as_str() != "content")
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect::<Map<String, Value>>();
                if metadata.is_empty() {
                    String::new()
                } else {
                    Value::Object(metadata).to_string()
                }
            })
            .unwrap_or_default();

        match (!metadataText.is_empty(), !contentText.is_empty()) {
            (true, true) => format!("{metadataText}\n\n{contentText}"),
            (true, false) => metadataText,
            (false, true) => contentText,
            (false, false) => resultData.to_string(),
        }
    }

    #[allow(non_snake_case)]
    fn extractContentItem(
        &self,
        contentItem: &Value,
        imageBudget: &mut usize,
        saveTarget: Option<&ImageSaveTarget>,
        inlineLimit: usize,
    ) -> String {
        let contentType = contentItem
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("text");
        match contentType {
            "text" => {
                let text = contentItem
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                match serde_json::from_str::<Value>(text) {
                    Ok(value @ (Value::Object(_) | Value::Array(_))) => value.to_string(),
                    _ => text.to_string(),
                }
            }
            "image" => {
                let mimeType = contentItem
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .unwrap_or("image/png");
                let data = contentItem
                    .get("data")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let attachmentFailure = || {
                    format!(
                        "[Image: {mimeType}, Size: {} bytes; the image data could not be attached]",
                        data.len()
                    )
                };
                let Some((bytes, format)) = Self::decodeValidatedImage(data) else {
                    return attachmentFailure();
                };
                // Oversized payloads stay out of the model context; the persisted
                // file keeps them reachable through on-demand read_file calls.
                if bytes.len() > inlineLimit {
                    return match saveTarget.map(|target| target.save(Self::imageFileExtension(format), &bytes)) {
                        Some(Ok(path)) => format!(
                            "[Image: {mimeType}, Size: {} bytes; saved to {path}; call read_file on it to view]",
                            bytes.len()
                        ),
                        Some(Err(error)) => {
                            AppLogger::w(TAG, &format!("unable to persist oversized MCP image: {error}"));
                            attachmentFailure()
                        }
                        None => attachmentFailure(),
                    };
                }
                if *imageBudget == 0 {
                    return "[Image omitted: attachment limit reached]".to_string();
                }
                let Some(link) = Self::registerImageBytes(&bytes, format) else {
                    return attachmentFailure();
                };
                *imageBudget -= 1;
                match saveTarget.map(|target| target.save(Self::imageFileExtension(format), &bytes)) {
                    Some(Ok(path)) => format!("{link} (saved to {path})"),
                    Some(Err(error)) => {
                        AppLogger::w(TAG, &format!("unable to persist MCP image copy: {error}"));
                        link
                    }
                    None => link,
                }
            }
            "resource" => {
                let Some(resource) = contentItem.get("resource") else {
                    return "[Resource: ]".to_string();
                };
                if let Some(text) = resource.get("text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        return text.to_string();
                    }
                }
                let uri = resource
                    .get("uri")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                format!("[Resource: {uri}]")
            }
            other => format!("[Unknown content type '{other}': {contentItem}]"),
        }
    }

    #[allow(non_snake_case)]
    /// Decodes and validates raw image payload bytes without registering anything.
    fn decodeValidatedImage(data: &str) -> Option<(Vec<u8>, image::ImageFormat)> {
        let bytes = STANDARD.decode(data.trim()).ok()?;
        let format = image::guess_format(&bytes).ok()?;
        match format {
            image::ImageFormat::Png | image::ImageFormat::Jpeg => {
                image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
                    .into_dimensions().ok()?;
            }
            image::ImageFormat::Gif | image::ImageFormat::WebP => {}
            _ => return None,
        }
        Some((bytes, format))
    }

    #[allow(non_snake_case)]
    /// Registers validated image bytes in the process pool and returns its media-link tag.
    fn registerImageBytes(bytes: &[u8], format: image::ImageFormat) -> Option<String> {
        let id = ImagePoolManager::add_image_bytes(bytes, Some(format.to_mime_type()), None);
        (id != "error").then(|| MediaLinkBuilder::image(&id))
    }

    #[allow(non_snake_case)]
    /// Picks a filesystem extension for the decoded image format.
    fn imageFileExtension(format: image::ImageFormat) -> &'static str {
        match format {
            image::ImageFormat::Jpeg => "jpg",
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::WebP => "webp",
            _ => "png",
        }
    }

    #[allow(non_snake_case)]
    fn getToolInfo(&self, serverName: &str, toolName: &str) -> Option<Value> {
        let client = self.mcpManager.getClientForMetadata(serverName)?;
        client
            .getTools()
            .into_iter()
            .find(|tool| tool.get("name").and_then(Value::as_str) == Some(toolName))
    }

    #[allow(non_snake_case)]
    /// Filters top-level arguments against the tool definition before converting their types.
    /// Without usable properties, preserve arguments rather than guessing which are valid.
    fn convertParameterTypes(
        parameters: BTreeMap<String, Value>,
        toolInfo: Option<&Value>,
    ) -> BTreeMap<String, Value> {
        let properties = toolInfo
            .and_then(|tool| tool.get("inputSchema"))
            .and_then(|schema| schema.get("properties"))
            .and_then(Value::as_object);
        let mut result = BTreeMap::new();
        let mut filteredNames = Vec::new();
        for (name, value) in parameters {
            if properties.is_some_and(|properties| !properties.contains_key(&name)) {
                filteredNames.push(name);
                continue;
            }
            let expectedType = properties
                .and_then(|properties| properties.get(&name))
                .and_then(|parameter| parameter.get("type"))
                .and_then(Value::as_str);
            // The legacy boolean converter silently turns any typo into false.
            if expectedType == Some("boolean") && value.as_str().is_some_and(|s| {
                !s.eq_ignore_ascii_case("true") && !s.eq_ignore_ascii_case("false")
            }) {
                result.insert(name, value);
            } else {
                result.insert(name, MCPToolParameter::smartConvert(value, expectedType));
            }
        }
        if !filteredNames.is_empty() {
            AppLogger::v_with_level(
                TAG,
                &format!(
                    "Filtered undeclared MCP arguments: tool={}, parameters={}",
                    toolInfo
                        .and_then(|tool| tool.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("unknown"),
                    filteredNames.join(", "),
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
        }
        result
    }

    /// Returns the first tool parameter whose text already contains replacement characters.
    fn findArgumentIntegrityViolation(&self, tool: &AITool) -> Option<ArgumentIntegrityViolation> {
        let parameter = tool
            .parameters
            .iter()
            .find(|parameter| parameter.value.contains(REPLACEMENT_CHARACTER))?;
        let utf8_byte_offset = parameter.value.find(REPLACEMENT_CHARACTER)?;

        Some(ArgumentIntegrityViolation {
            parameter_name: parameter.name.clone(),
            replacement_character_count: parameter
                .value
                .chars()
                .filter(|character| *character == REPLACEMENT_CHARACTER)
                .count(),
            character_offset: parameter.value[..utf8_byte_offset].chars().count(),
            utf8_byte_offset,
        })
    }

    #[allow(non_snake_case)]
    /// Invokes one MCP tool and converts its structured response into tool result text.
    pub async fn invoke(&self, tool: &AITool, saveTarget: Option<&ImageSaveTarget>) -> ToolResult {
        let toolNameParts = tool.name.split(':').collect::<Vec<_>>();
        if toolNameParts.len() < 2 {
            return ToolResult {
                toolName: tool.name.clone(),
                success: false,
                result: stringResultData(""),
                error: Some(
                    "Invalid MCP tool name format, should be 'server_name:tool_name'".to_string(),
                ),
            };
        }
        let serverName = toolNameParts[0];
        let actualToolName = toolNameParts[1..].join(":");
        let Some(mcpClient) = self.mcpManager.getOrCreateClient(serverName).await else {
            let error = self
                .mcpManager
                .getLastConnectionFailureReason(serverName)
                .map(|reason| format!("Cannot connect to MCP server '{serverName}': {reason}"))
                .unwrap_or_else(|| format!("Cannot connect to MCP server: {serverName}"));
            return ToolResult {
                toolName: tool.name.clone(),
                success: false,
                result: stringResultData(""),
                error: Some(error),
            };
        };
        if !mcpClient.isActive() {
            return ToolResult {
                toolName: tool.name.clone(),
                success: false,
                result: stringResultData(""),
                error: Some(format!(
                    "MCP service '{serverName}' is not activated. Please use the 'use_package' tool with the package name '{serverName}' to activate it first."
                )),
            };
        }
        let parameters = tool
            .parameters
            .iter()
            .map(|parameter| {
                (
                    parameter.name.clone(),
                    Value::String(parameter.value.clone()),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let toolInfo = self.getToolInfo(serverName, &actualToolName);
        let convertedParameters = Self::convertParameterTypes(parameters, toolInfo.as_ref());
        let convertedParameters = if let Some(schema) = toolInfo.as_ref().and_then(|t| t.get("inputSchema")) {
            let mut args = Value::Object(convertedParameters.into_iter().collect());
            let mut issues = Vec::new();
            check_arguments(schema, schema, &mut args, "", 0, &mut issues);
            if !issues.is_empty() {
                return ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(format!("Correct MCP arguments before retrying {}: {}", tool.name, issues.join("; "))),
                };
            }
            match args {
                Value::Object(map) => map.into_iter().collect(),
                _ => unreachable!("MCP argument root is always an object"),
            }
        } else {
            convertedParameters
        };
        let response = mcpClient.callToolWithArguments(&actualToolName, convertedParameters).await;
        if response
            .get("success")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let extractedContent = self.extractContentFromResult(
                response.get("result"),
                saveTarget,
                ToolExecutionLimits::MAX_INLINE_IMAGE_BYTES,
            );
            let result = match self.prepareTextResult(extractedContent) {
                Ok(result) => result,
                Err(error) => return ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(error),
                },
            };
            return ToolResult {
                toolName: tool.name.clone(),
                success: true,
                result: stringResultData(result),
                error: None,
            };
        }
        let errorMessage = response
            .get("error")
            .map(|error| {
                let code = error.get("code").and_then(Value::as_i64).unwrap_or(-1);
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown error");
                format!("[{code}] {message}")
            })
            .unwrap_or_else(|| "Tool call failed but no error message returned".to_string());
        ToolResult {
            toolName: tool.name.clone(),
            success: false,
            result: stringResultData(""),
            error: Some(errorMessage),
        }
    }
}

impl AsyncToolExecutor for MCPToolExecutor {
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        let toolNameParts = tool.name.split(':').collect::<Vec<_>>();
        if toolNameParts.len() < 2 {
            return ToolValidationResult {
                valid: false,
                errorMessage: "Invalid MCP tool name format, should be 'server_name:tool_name'"
                    .to_string(),
            };
        }

        if let Some(violation) = self.findArgumentIntegrityViolation(tool) {
            // U+FFFD means the original argument bytes have already been lost. Sending a write
            // request would silently persist corrupted user content on the remote MCP server.
            AppLogger::e(
                TAG,
                &format!(
                    "Blocked MCP tool call with corrupted argument: tool={}, parameter={}, replacementCount={}, characterOffset={}, utf8ByteOffset={}",
                    tool.name,
                    violation.parameter_name,
                    violation.replacement_character_count,
                    violation.character_offset,
                    violation.utf8_byte_offset,
                ),
            );
            return ToolValidationResult {
                valid: false,
                errorMessage: format!(
                    "MCP tool argument '{}' contains {} invalid UTF-8 replacement character(s) (U+FFFD); the call was blocked before it reached the MCP server. First UTF-8 byte offset: {}",
                    violation.parameter_name,
                    violation.replacement_character_count,
                    violation.utf8_byte_offset,
                ),
            };
        }

        ToolValidationResult {
            valid: true,
            errorMessage: String::new(),
        }
    }

    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: ToolEffect::WRITE,
            boundary: ToolBoundary::None,
        })
    }

    /// Executes an independent request through the owning resource services.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, context: &'a crate::ToolExecutionManager::ToolInvocationContext) -> ToolInvocationFuture<'a> {
        Box::pin(async move {
            let saveTarget = ImageSaveTarget::resolve(&self.host, context.turnSnapshot());
            vec![self.invoke(tool, saveTarget.as_ref()).await]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ImageSaveTarget;
    use super::MCPToolExecutor;
    use crate::tools::mcp::MCPManager::MCPManager;
    use crate::ToolExecutionManager::{ToolRuntimeContext};
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use operit_host_api::HostManager::HostManager;
    use operit_tools::tools::ToolExecutionLimits::ToolExecutionLimits;
    use operit_util::ImagePoolManager::ImagePoolManager;
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    /// Standard 1x1 PNG payload used to exercise real image registration.
    const ONE_PIXEL_PNG_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DQAAAEgQGALFXOsAAAAABJRU5ErkJggg==";

    fn executor() -> MCPToolExecutor {
        let root = std::env::temp_dir().join(format!("operit-mcp-fixture-{}", uuid::Uuid::new_v4()));
        let host = HostManager::default().withRuntimeStorageHost(Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")),
        ));
        MCPToolExecutor::new(MCPManager::getInstance(host.clone()), host)
    }

    /// Real native filesystem/storage hosts rooted in a unique temporary directory.
    struct ImageSaveFixture {
        host: HostManager,
        root: std::path::PathBuf,
    }

    impl ImageSaveFixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("operit-mcp-image-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
                root.join("runtime"),
                root.join("workspaces"),
            ));
            Self {
                host: HostManager {
                    runtimeStorageHost: Some(storage),
                    fileSystemHost: Some(Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new())),
                    ..Default::default()
                },
                root,
            }
        }

        fn runtimeContext(&self) -> ToolRuntimeContext {
            ToolRuntimeContext {
                callerName: None,
                callerChatId: None,
                callerParticipantId: None,
                workspacePath: Some("/operitapp/workspaces/ws1".to_string()),
                workspaceFolders: Vec::new(),

                extensionOwner: "test-owner".to_string(),
                executionData: serde_json::Map::new(),
            }
        }

        /// Native path of a file persisted under the fixture workspace.
        fn persistedPath(&self, vfsPath: &str) -> std::path::PathBuf {
            let relative = vfsPath
                .strip_prefix("/operitapp/workspaces/")
                .expect("workspace path");
            self.root.join("workspaces").join(relative)
        }
    }

    impl Drop for ImageSaveFixture {
        /// Removes only this test's checked unique temporary storage root.
        fn drop(&mut self) {
            assert_eq!(self.root.parent(), Some(std::env::temp_dir().as_path()));
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    fn arguments(value: Value) -> BTreeMap<String, Value> {
        value.as_object().unwrap().clone().into_iter().collect()
    }

    /// Keeps short Unicode results inline without requiring any filesystem capability.
    #[test]
    fn text_at_character_limit_does_not_require_storage() {
        let executor = executor();
        for text in [String::new(), "x".repeat(5_000), "中文😀".repeat(1_666) + "文😀"] {
            assert_eq!(executor.prepareTextResult(text.clone()).unwrap(), text);
        }
    }

    /// Preserves every UTF-8 byte in a unique temporary VFS file and reports a line continuation.
    #[test]
    fn oversized_text_is_saved_completely_with_read_instructions() {
        let fixture = ImageSaveFixture::new();
        let executor = MCPToolExecutor::new(MCPManager::getInstance(fixture.host.clone()), fixture.host.clone());
        let text = "中文😀\n".repeat(2_000) + "remaining tail";
        let vfs = fixture.host.vfs().unwrap();
        let directory = "/operitapp/data/temp/clean_on_exit";
        for _ in 0..2 {
            let output = executor.prepareTextResult(text.clone()).unwrap();
            let (instructions, preview) = output.split_once("\n\n").unwrap();
            assert_eq!(preview, text.chars().take(5_000).collect::<String>());
            assert!(instructions.contains("showing 5000 of 8014 characters"), "{instructions}");
            assert!(instructions.contains("offset=1251, limit=200"), "{instructions}");
            let path = instructions.split("Full result saved to ").nth(1).unwrap()
                .split(". Use read_file").next().unwrap();
            assert!(path.starts_with(&format!("{directory}/mcp-result-")), "{path}");
            assert_eq!(vfs.readFile(path).unwrap(), text);
        }
        assert_eq!(vfs.listFiles(directory).unwrap().len(), 2);
    }

    /// Saves a long single line verbatim even when its tail exceeds the preview budget.
    #[test]
    fn oversized_single_line_text_preserves_the_tail() {
        let fixture = ImageSaveFixture::new();
        let executor = MCPToolExecutor::new(MCPManager::getInstance(fixture.host.clone()), fixture.host.clone());
        let text = "😀".repeat(5_000) + "tail";
        let output = executor.prepareTextResult(text.clone()).unwrap();
        assert!(output.contains("offset=1, limit=200"));
        assert!(output.ends_with(&"😀".repeat(5_000)));
        let vfs = fixture.host.vfs().unwrap();
        let directory = "/operitapp/data/temp/clean_on_exit";
        let entry = vfs.listFiles(directory).unwrap().pop().unwrap();
        assert_eq!(vfs.readFile(&format!("{directory}/{}", entry.name)).unwrap(), text);
    }

    /// Reports persistence failures without pretending the omitted output can be read.
    #[test]
    fn oversized_text_requires_successful_persistence() {
        let error = executor().prepareTextResult("x".repeat(5_001)).unwrap_err();
        assert!(error.contains("MCP call completed"));
        assert!(error.contains("FileSystemHost is required"));
        assert!(error.contains("Do not repeat the MCP call"));

        let fixture = ImageSaveFixture::new();
        let executor = MCPToolExecutor::new(MCPManager::getInstance(fixture.host.clone()), fixture.host.clone());
        fixture.host.vfs().unwrap().writeFile("/operitapp/data/temp", "not a directory", false).unwrap();
        let error = executor.prepareTextResult("x".repeat(5_001)).unwrap_err();
        assert!(error.contains("full result could not be saved"));
    }

    /// Drops unknown top-level arguments while preserving schema-based scalar conversion.
    #[test]
    fn undeclared_arguments_are_filtered_before_conversion() {
        let tool = json!({
            "name": "write_file",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "content": {"type": "string"},
                    "count": {"type": "integer"},
                    "enabled": {"type": "boolean"}
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }
        });
        let actual = MCPToolExecutor::convertParameterTypes(
            arguments(json!({
                "path": "test.txt", "content": "00123", "count": "3", "enabled": "true",
                "extra": "[1,2]", "tool_name": "server:write_file"
            })),
            Some(&tool),
        );
        assert_eq!(
            actual,
            arguments(json!({
                "path": "test.txt", "content": "00123", "count": 3, "enabled": true
            }))
        );
    }

    /// A tool with an explicit empty property map receives no arguments.
    #[test]
    fn parameterless_tool_filters_all_arguments() {
        let tool = json!({"inputSchema": {"type": "object", "properties": {}}});
        assert!(MCPToolExecutor::convertParameterTypes(
            arguments(json!({"extra": "value"})),
            Some(&tool)
        )
        .is_empty());
    }

    /// Missing or unusable definitions must not silently erase all supplied arguments.
    #[test]
    fn unavailable_properties_preserve_arguments() {
        let inputs = arguments(json!({"path": "test.txt", "count": "3"}));
        let expected = arguments(json!({"path": "test.txt", "count": 3}));
        assert_eq!(
            MCPToolExecutor::convertParameterTypes(inputs.clone(), None),
            expected
        );
        for tool in [
            json!({}),
            json!({"inputSchema": {"type": "object"}}),
            json!({"inputSchema": {"properties": null}}),
            json!({"inputSchema": {"properties": []}}),
        ] {
            assert_eq!(
                MCPToolExecutor::convertParameterTypes(inputs.clone(), Some(&tool)),
                expected
            );
        }
    }

    /// Only argument names are filtered; nested payload keys and strings remain intact.
    #[test]
    fn declared_optional_and_nested_arguments_are_preserved() {
        let payload = json!({"extra": "00123", "items": ["true", {"unknown": "false"}]});
        let tool = json!({"inputSchema": {
            "properties": {"payload": {"type": "object"}, "optional": {}},
            "required": ["payload"]
        }});
        assert_eq!(
            MCPToolExecutor::convertParameterTypes(
                arguments(
                    json!({"payload": payload.to_string(), "optional": "note", "extra": "drop"})
                ),
                Some(&tool),
            ),
            arguments(json!({"payload": payload, "optional": "note"})),
        );
    }

    /// Image payloads register into the image pool and surface as canonical
    /// media-link tags that providers resolve into multimodal image parts.
    #[test]
    fn image_content_registers_payload_and_omits_excess() {
        let executor = executor();
        let item = json!({"type": "image", "mimeType": "image/jpeg", "data": ONE_PIXEL_PNG_BASE64});
        let mut budget = 1;
        let result = executor.extractContentItem(&item, &mut budget, None, ToolExecutionLimits::MAX_INLINE_IMAGE_BYTES);
        assert_eq!(
            executor.extractContentItem(&item, &mut budget, None, ToolExecutionLimits::MAX_INLINE_IMAGE_BYTES),
            "[Image omitted: attachment limit reached]"
        );
        let id = result
            .split("id=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default()
            .to_string();
        assert!(result.contains("<link type=\"image\""), "tag: {result}");
        let image = ImagePoolManager::get_image(&id).expect("registered image");
        assert_eq!(image.mime_type, "image/png");
        assert_eq!(image.width, 1);
        assert_eq!(image.height, 1);
        assert!(!image.base64.is_empty());
        ImagePoolManager::remove_image(&id);
    }

    /// Undecodable image data degrades to the informative placeholder instead
    /// of emitting a dead media link.
    #[test]
    fn invalid_image_data_falls_back_to_placeholder() {
        let executor = executor();
        for data in [
            "!!!!!!".to_string(),
            format!("!{ONE_PIXEL_PNG_BASE64}"),
            "aGVsbG8=".to_string(),
            "iVBORw0KGgo=".to_string(),
        ] {
            let item = json!({"type": "image", "mimeType": "image/png", "data": data});
            let result = executor.extractContentItem(&item, &mut 1, None, ToolExecutionLimits::MAX_INLINE_IMAGE_BYTES);
            assert!(result.contains("could not be attached"), "tag: {result}");
            assert!(!result.contains("<link"), "tag: {result}");
        }
    }

    /// Empty image data never reaches the image pool.
    #[test]
    fn empty_image_data_falls_back_to_placeholder() {
        let executor = executor();
        let item = json!({"type": "image", "mimeType": "image/png", "data": "   "});
        let result = executor.extractContentItem(&item, &mut 1, None, ToolExecutionLimits::MAX_INLINE_IMAGE_BYTES);
        assert!(result.contains("[Image: image/png, Size: 3 bytes"), "tag: {result}");
    }

    /// Mixed content keeps text payloads alongside registered image links.
    #[test]
    fn mixed_content_preserves_text_and_image_items() {
        let executor = executor();
        let resultData = json!({
            "content": [
                {"type": "text", "text": "screenshot ready"},
                {"type": "text", "text": " { \"ok\": true } "},
                {"type": "text", "text": " 1 "},
                {"type": "image", "mimeType": "image/png", "data": ONE_PIXEL_PNG_BASE64},
            ]
        });
        let result = executor.extractContentFromResult(
            Some(&resultData),
            None,
            ToolExecutionLimits::MAX_INLINE_IMAGE_BYTES,
        );
        assert!(result.starts_with("screenshot ready\n{\"ok\":true}\n 1 \n"), "tag: {result}");
        assert!(result.contains("<link type=\"image\""), "tag: {result}");
        let id = result
            .split("id=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default()
            .to_string();
        ImagePoolManager::remove_image(&id);
    }

    /// A small image keeps its inline link and additionally persists into the
    /// caller's bound workspace for later reference.
    #[test]
    fn small_image_registers_link_and_persists_file() {
        let fixture = ImageSaveFixture::new();
        let executor = executor();
        let turn = fixture.runtimeContext();
        let target = ImageSaveTarget::resolve(&fixture.host, Some(&turn)).expect("save target");
        let item = json!({"type": "image", "mimeType": "image/png", "data": ONE_PIXEL_PNG_BASE64});
        let result = executor.extractContentItem(
            &item,
            &mut 1,
            Some(&target),
            ToolExecutionLimits::MAX_INLINE_IMAGE_BYTES,
        );
        assert!(result.contains("<link type=\"image\""), "tag: {result}");
        let vfsPath = result
            .split("(saved to ")
            .nth(1)
            .and_then(|rest| rest.split(')').next())
            .unwrap_or_default()
            .to_string();
        assert!(vfsPath.starts_with("/operitapp/workspaces/ws1/mcp-"), "path: {vfsPath}");
        assert_eq!(std::path::Path::new(&vfsPath).extension().unwrap(), "png");
        let persisted = std::fs::read(fixture.persistedPath(&vfsPath)).expect("persisted image file");
        assert_eq!(persisted, STANDARD.decode(ONE_PIXEL_PNG_BASE64).unwrap());
        let id = result
            .split("id=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default()
            .to_string();
        ImagePoolManager::remove_image(&id);
    }

    /// An oversized image stays out of the model context and persists for
    /// on-demand reads through read_file.
    #[test]
    fn oversized_image_persists_file_without_inline_link() {
        let fixture = ImageSaveFixture::new();
        let executor = executor();
        let turn = fixture.runtimeContext();
        let target = ImageSaveTarget::resolve(&fixture.host, Some(&turn)).expect("save target");
        let item = json!({"type": "image", "mimeType": "image/png", "data": ONE_PIXEL_PNG_BASE64});
        let result = executor.extractContentItem(&item, &mut 1, Some(&target), 10);
        assert!(!result.contains("<link"), "tag: {result}");
        assert!(
            result.contains("saved to /operitapp/workspaces/ws1/mcp-"),
            "tag: {result}"
        );
        assert!(result.contains("call read_file on it to view"), "tag: {result}");
        let vfsPath = result
            .split("saved to ")
            .nth(1)
            .and_then(|rest| rest.split(';').next())
            .unwrap_or_default()
            .to_string();
        assert_eq!(std::path::Path::new(&vfsPath).extension().unwrap(), "png");
        let persisted = std::fs::read(fixture.persistedPath(&vfsPath)).expect("persisted image file");
        assert_eq!(persisted, STANDARD.decode(ONE_PIXEL_PNG_BASE64).unwrap());
    }

    /// Without filesystem capability, oversized payloads degrade to the placeholder.
    #[test]
    fn oversized_image_without_filesystem_falls_back_to_placeholder() {
        let executor = executor();
        let item = json!({"type": "image", "mimeType": "image/png", "data": ONE_PIXEL_PNG_BASE64});
        let result = executor.extractContentItem(&item, &mut 1, None, 10);
        assert!(result.contains("could not be attached"), "tag: {result}");
        assert!(!result.contains("<link"), "tag: {result}");
    }

    /// Image persistence needs both a turn snapshot with a file directory and hosts.
    #[test]
    fn save_target_requires_turn_snapshot_and_filesystem() {
        assert!(ImageSaveTarget::resolve(&HostManager::default(), None).is_none());
        let fixture = ImageSaveFixture::new();
        let turn = fixture.runtimeContext();
        assert!(ImageSaveTarget::resolve(&HostManager::default(), Some(&turn)).is_none());
    }
}

/// Check unambiguous constraints only. Leave alternatives and unsupported schema
/// constructs to the server. Bound diagnostics and recursion for recursive schemas.
fn check_arguments(root: &Value, schema: &Value, value: &mut Value, path: &str,
                   depth: usize, issues: &mut Vec<String>) {
    if depth >= 24 || issues.len() >= 8 { return; }
    if let Some(reference) = schema["$ref"].as_str() {
        if let Some(target) = reference.strip_prefix('#').and_then(|p| root.pointer(p)) {
            check_arguments(root, target, value, path, depth + 1, issues);
        }
        return;
    }
    if value.is_null() && schema["nullable"] == true { return; }
    if let Some(kind) = schema["type"].as_str() {
        let valid = match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
            "number" => value.is_number(),
            "null" => value.is_null(),
            _ => true,
        };
        if !valid {
            issues.push(format!("{path}: expected {kind}"));
            return;
        }
    }
    if let (Some(items), Some(item_schema)) = (value.as_array_mut(), schema.get("items")) {
        if item_schema.is_object() && schema.get("prefixItems").is_none() {
            for (index, item) in items.iter_mut().enumerate() {
                if issues.len() >= 8 { break; }
                check_arguments(root, item_schema, item, &format!("{path}/{index}"), depth + 1, issues);
            }
        }
    }
    let Some(fields) = value.as_object_mut() else { return };
    let Some(properties) = schema["properties"].as_object() else { return };
    let required = schema["required"].as_array();
    for (key, child) in properties {
        if issues.len() >= 8 { break; }
        let child_path = format!("{path}/{key}");
        if !fields.contains_key(key) && required.is_some_and(|keys| keys.iter().any(|k| k.as_str() == Some(key.as_str()))) {
            if depth > 0 && child.get("default").is_some_and(|v| !v.is_object() && !v.is_array()) {
                fields.insert(key.clone(), child["default"].clone());
            } else {
                let kind = child.get("type").map(Value::to_string).unwrap_or_else(|| "value".into());
                issues.push(format!("{child_path}: required {kind}"));
                continue;
            }
        }
        if let Some(field) = fields.get_mut(key) {
            check_arguments(root, child, field, &child_path, depth + 1, issues);
        }
    }
}
