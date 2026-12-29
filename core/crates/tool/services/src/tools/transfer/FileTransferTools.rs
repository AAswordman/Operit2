//! Internal chunked file-transfer endpoints for cross-node copies.
//!
//! These string-named tools are transport plumbing, never model-facing: the
//! orchestrating device streams a source file through `__fs_read_chunk` or
//! pushes chunks with `__fs_transfer_chunk`, and the receiving device keeps
//! per-transfer sessions that finalize into the destination only after the
//! byte size and SHA-256 both match.

use std::collections::HashMap;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha2::{Digest, Sha256};

use operit_plugin_sdk::javascript::{
    JsDeviceToolAction, JsDeviceToolCall, JsToolCallRequest, JsToolCallResultData,
};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{
    AITool, ToolAccessSpec, ToolBoundary, ToolEffect, ToolExecutionManager, ToolInvocationContext, ToolInvocationFuture,
    ToolParameter, ToolValidationResult,
};
use crate::tools::ToolResultDataClasses::{JsonResultData, StringResultData, ToolResultData};

use crate::files::RemoteFileGateway::toolRuntimeFileGateway;
use crate::tools::defaultTool::standard::StandardFileSystemTools::StandardFileSystemTools;

/// Chunk payload cap; base64 encoding stays far below the peer message limit.
pub const TRANSFER_CHUNK_BYTES: usize = 512 * 1024;
const SESSION_TIMEOUT_MS: i64 = 10 * 60 * 1000;

pub const FS_TRANSFER_BEGIN_TOOL: &str = "__fs_transfer_begin";
pub const FS_TRANSFER_CHUNK_TOOL: &str = "__fs_transfer_chunk";
pub const FS_TRANSFER_COMMIT_TOOL: &str = "__fs_transfer_commit";
pub const FS_READ_CHUNK_TOOL: &str = "__fs_read_chunk";
pub const FS_PUSH_FILE_TOOL: &str = "__fs_push_file";

struct TransferSession {
    _staging: operit_vfs::FileCache::PendingFile,
    owner: Weak<dyn crate::runtime_support::ToolRuntimeSupport>,
    ai: bool,
    filesystem: VisualFileSystem,
    tempPath: String,
    destinationPath: String,
    expectedSize: i64,
    received: i64,
    hasher: Sha256,
    createdMs: i64,
}

fn ai_transfer() -> bool {
    ToolExecutionManager::currentToolInvocationContext().is_some_and(|context| context.isAiCall())
}

impl TransferSession {
    fn open(tools: &StandardFileSystemTools, destination: &str, size: i64) -> Result<(String, Self), String> {
        if size < 0 { return Err("expected_size must not be negative".into()); }
        let filesystem = tools.transferVfs();
        let file = filesystem.fileResource(None, destination)?;
        let destination = operit_host_api::FileTarget::vfsPath(&file);
        let (parent, _) = destination.rsplit_once('/').filter(|(parent, _)| !parent.is_empty())
            .ok_or("Invalid destination parent")?;
        filesystem.makeDirectory(parent, true)
            .map_err(|error| format!("Cannot create destination directory: {error}"))?;
        let id = uuid::Uuid::new_v4().to_string();
        let session = Self {
            _staging: filesystem.stageCacheFile(&format!("{parent}/operit-part-{id}"))?,
            owner: Arc::downgrade(&tools.transferRuntimeSupport()),
            ai: ai_transfer(),
            filesystem,
            tempPath: format!("{parent}/operit-part-{id}"),
            destinationPath: destination.to_owned(),
            expectedSize: size,
            received: 0,
            hasher: Sha256::new(),
            createdMs: nowMs(),
        };
        session.filesystem.writeFileBytes(&session.tempPath, &[])
            .map_err(|error| format!("Cannot create transfer temp file: {error}"))?;
        Ok((id, session))
    }

    fn append(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() || bytes.len() > TRANSFER_CHUNK_BYTES
            || bytes.len() as i64 > self.expectedSize - self.received
        {
            return Err("Chunk exceeds the declared size or is empty".into());
        }
        self.filesystem.appendFileBytes(&self.tempPath, bytes)
            .map_err(|error| format!("Cannot append chunk: {error}"))?;
        self.hasher.update(bytes);
        self.received += bytes.len() as i64;
        self.createdMs = nowMs();
        Ok(())
    }

    async fn publish(mut self, tools: &StandardFileSystemTools, expected: Option<&str>) -> Result<(i64, String), String> {
        if self.received != self.expectedSize {
            return Err(format!("Transfer incomplete: received {} of {} bytes", self.received, self.expectedSize));
        }
        let digest = format!("{:x}", std::mem::take(&mut self.hasher).finalize());
        if let Some(expected) = expected {
            if expected != digest {
                return Err(format!("SHA-256 mismatch: expected {expected}, received {digest}"));
            }
        }
        // Check the file that the Host actually staged, not just the network buffer.
        let staged = self.filesystem.fileExists(&self.tempPath)?;
        if !staged.exists || staged.isDirectory || staged.size != self.expectedSize {
            return Err("[transfer_unverified] Staged file size mismatch".into());
        }
        let destination = &self.destinationPath;
        tools.synchronizeMappedChanges(&[destination], || {
            self.filesystem.moveFile(&self.tempPath, destination)?;
            self.tempPath.clear();
            Ok(())
        }).await?;
        let published = self.filesystem.fileExists(destination)?;
        if !published.exists || published.isDirectory || published.size != self.expectedSize {
            return Err("[transfer_unverified] Published file size mismatch".into());
        }
        Ok((self.received, digest))
    }
}

impl Drop for TransferSession {
    fn drop(&mut self) {
        if !self.tempPath.is_empty() {
            let _ = self.filesystem.deleteFile(&self.tempPath, false);
        }
    }
}

fn decode_chunk(content: &str) -> Result<Vec<u8>, String> {
    if content.len() > 4 * TRANSFER_CHUNK_BYTES.div_ceil(3) {
        return Err("Encoded chunk exceeds the transfer limit".into());
    }
    let bytes = STANDARD.decode(content.as_bytes()).map_err(|error| format!("Invalid chunk base64: {error}"))?;
    if bytes.len() > TRANSFER_CHUNK_BYTES {
        return Err("Decoded chunk exceeds the transfer limit".into());
    }
    Ok(bytes)
}

fn sessions() -> &'static Mutex<HashMap<String, TransferSession>> {
    static SESSIONS: OnceLock<Mutex<HashMap<String, TransferSession>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn nowMs() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

fn takeSession(tools: &StandardFileSystemTools, id: &str) -> Result<TransferSession, String> {
    let unknown = || format!("Unknown or finished transfer session: {id}");
    let owner = Arc::downgrade(&tools.transferRuntimeSupport());
    let mut sessions = sessions().lock().expect("transfer sessions mutex poisoned");
    if !sessions.get(id).is_some_and(|session| session.owner.ptr_eq(&owner) && session.ai == ai_transfer()) {
        return Err(unknown());
    }
    let session = sessions.remove(id).ok_or_else(unknown)?;
    drop(sessions);
    if session.createdMs < nowMs() - SESSION_TIMEOUT_MS { return Err(unknown()); }
    Ok(session)
}

fn restoreSession(id: String, session: TransferSession) {
    sessions().lock().expect("transfer sessions mutex poisoned").insert(id, session);
}

fn parameterValue(tool: &AITool, name: &str) -> String {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.trim().to_string())
        .unwrap_or_default()
}

fn requiredNumber(tool: &AITool, name: &str) -> Result<i64, String> {
    parameterValue(tool, name)
        .parse::<i64>()
        .map_err(|_| format!("{name} must be an integer"))
}

fn jsonResult(value: serde_json::Value) -> ToolResultData {
    ToolResultData::JsonResultData(JsonResultData { value })
}

fn toolError(tool: &AITool, message: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: false,
        result: ToolResultData::StringResultData(StringResultData { value: String::new() }),
        error: Some(message),
    }
}

fn toolData(tool: &AITool, data: ToolResultData) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: data,
        error: None,
    }
}

/// The concrete transfer endpoints served by one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileTransferOperation {
    Begin,
    Chunk,
    Commit,
    ReadChunk,
    PushFile,
}

/// Executes one internal transfer endpoint against the local VFS.
pub struct FileTransferExecutor {
    pub tools: StandardFileSystemTools,
    pub operation: FileTransferOperation,
}

impl operit_tools::ToolExecutionManager::AsyncToolExecutor for FileTransferExecutor {
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        let required: &[&str] = match self.operation {
            FileTransferOperation::Begin => &["destination_path", "expected_size"],
            FileTransferOperation::Chunk => &["transfer_id", "offset", "content_base64"],
            FileTransferOperation::Commit => &["transfer_id", "expected_sha256"],
            FileTransferOperation::ReadChunk => &["source_path", "offset", "length"],
            FileTransferOperation::PushFile => {
                &["target_node_id", "source_path", "destination_path"]
            }
        };
        for name in required {
            let present = tool
                .parameters
                .iter()
                .any(|parameter| parameter.name == *name && !parameter.value.trim().is_empty());
            if !present {
                return ToolValidationResult {
                    valid: false,
                    errorMessage: format!("{name} parameter is required"),
                };
            }
        }
        ToolValidationResult { valid: true, errorMessage: String::new() }
    }

    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: match self.operation {
                FileTransferOperation::ReadChunk => ToolEffect::READ,
                _ => ToolEffect::WRITE,
            },
            boundary: ToolBoundary::None,
        })
    }

    /// Executes an independent request through the owning resource services.
    fn invokeAndStreamAsync<'a>(
        &'a self,
        tool: &'a AITool,
        _context: &'a ToolInvocationContext,
    ) -> ToolInvocationFuture<'a> {
        Box::pin(async move {
            let result = match self.operation {
                FileTransferOperation::Begin => self.tools.fsTransferBegin(tool),
                FileTransferOperation::Chunk => self.tools.fsTransferChunk(tool),
                FileTransferOperation::Commit => self.tools.fsTransferCommit(tool).await,
                FileTransferOperation::ReadChunk => self.tools.fsReadChunk(tool),
                FileTransferOperation::PushFile => self.tools.fsPushFileAsync(tool).await,
            };
            vec![result]
        })
    }
}

impl StandardFileSystemTools {
    /// Keeps local playback in raw bytes and enforces the same bounds as peer reads.
    pub(crate) fn readLocalChunk(&self, path: &str, offset: i64, length: i64) -> Result<(i64, Vec<u8>), String> {
        if offset < 0 || !(1..=TRANSFER_CHUNK_BYTES as i64).contains(&length) {
            return Err(format!("offset/length out of range: offset={offset}, length={length}"));
        }
        let vfs = self.transferVfs();
        let info = vfs.fileInfo(path)?;
        if !info.exists || info.fileType == "directory" || info.size < 0 {
            return Err(format!("Source is not a file: {path}"));
        }
        if offset >= info.size {
            return Ok((info.size, Vec::new()));
        }
        let length = length.min(info.size - offset) as usize;
        let bytes = vfs.readFileBytesRange(path, offset as u64, length)
            .map_err(|error| format!("Cannot read source: {error}"))?;
        if bytes.is_empty() || bytes.len() > length {
            return Err("Unexpected file range length".into());
        }
        Ok((info.size, bytes))
    }

    /// Requests one bounded range over the existing peer transfer protocol.
    pub(crate) async fn readRemoteChunk(&self, node: &str, path: &str, offset: i64, length: i64)
        -> Result<(i64, Vec<u8>), String> {
        if offset < 0 || !(1..=TRANSFER_CHUNK_BYTES as i64).contains(&length) {
            return Err(format!("offset/length out of range: offset={offset}, length={length}"));
        }
        let reply = self.executeInternalTool(node, FS_READ_CHUNK_TOOL, serde_json::json!({
            "source_path": path,
            "offset": offset.to_string(),
            "length": length.to_string(),
        })).await?;
        let total = reply["totalSize"].as_i64().filter(|size| *size >= 0)
            .ok_or("Source device returned no total size")?;
        let encoded = reply["contentBase64"].as_str().ok_or("Source device returned no chunk content")?;
        let limit = length.min((total - offset).max(0)) as usize;
        if encoded.len() > limit.div_ceil(3) * 4 {
            return Err("Source device exceeded the requested range".into());
        }
        let bytes = STANDARD.decode(encoded)
            .map_err(|error| format!("Source device sent invalid base64: {error}"))?;
        if bytes.len() > limit || (bytes.is_empty() && limit > 0) {
            return Err("Unexpected remote file range length".into());
        }
        Ok((total, bytes))
    }


    /// Drops timed-out sessions (and their partial files) before a new begin.
    fn evictExpiredSessions(&self) {
        let cutoff = nowMs() - SESSION_TIMEOUT_MS;
        let expired: Vec<_> = sessions().lock().expect("transfer sessions mutex poisoned")
            .extract_if(|_, session| session.createdMs < cutoff).map(|(_, session)| session).collect();
        drop(expired);
    }

    /// Opens a receive session and returns its transfer id.
    #[allow(non_snake_case)]
    pub fn fsTransferBegin(&self, tool: &AITool) -> ToolResult {
        self.evictExpiredSessions();
        let destinationPath = parameterValue(tool, "destination_path");
        let expectedSize = match requiredNumber(tool, "expected_size") {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let (transferId, session) = match TransferSession::open(self, &destinationPath, expectedSize) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let destinationPath = session.destinationPath.clone();
        restoreSession(transferId.clone(), session);
        toolData(
            tool,
            jsonResult(serde_json::json!({
                "transferId": transferId,
                "destination": destinationPath,
            })),
        )
    }

    /// Appends one ordered chunk to an open receive session.
    #[allow(non_snake_case)]
    pub fn fsTransferChunk(&self, tool: &AITool) -> ToolResult {
        let transferId = parameterValue(tool, "transfer_id");
        let offset = match requiredNumber(tool, "offset") {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let content = tool.parameters.iter().find(|field| field.name == "content_base64");
        let Some(content) = content else { return toolError(tool, "Missing chunk content".into()); };
        let bytes = match decode_chunk(content.value.trim()) {
            Ok(bytes) => bytes,
            Err(error) => return toolError(tool, error),
        };
        let mut session = match takeSession(self, &transferId) {
            Ok(session) => session,
            Err(error) => return toolError(tool, error),
        };
        if offset != session.received {
            let expected = session.received;
            restoreSession(transferId, session);
            return toolError(
                tool,
                format!("Chunk offset {offset} does not match the expected offset {expected}"),
            );
        }
        // A Host append error can mean partial progress. Never replay it into
        // the same partial file or publish that file as a verified transfer.
        if let Err(error) = session.append(&bytes) {
            return toolError(tool, error);
        }
        let written = session.received;
        restoreSession(transferId, session);
        toolData(tool, jsonResult(serde_json::json!({ "written": written })))
    }

    /// Verifies size and SHA-256, then publishes the destination file.
    #[allow(non_snake_case)]
    pub async fn fsTransferCommit(&self, tool: &AITool) -> ToolResult {
        let transferId = parameterValue(tool, "transfer_id");
        let expectedSha256 = parameterValue(tool, "expected_sha256").to_ascii_lowercase();
        let session = match takeSession(self, &transferId) {
            Ok(session) => session,
            Err(error) => return toolError(tool, error),
        };
        let destination = session.destinationPath.clone();
        let (size, actualSha256) = match session.publish(self, Some(&expectedSha256)).await {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        toolData(
            tool,
            jsonResult(
                serde_json::json!({ "path": destination, "size": size, "sha256": actualSha256 }),
            ),
        )
    }

    /// Reads one bounded slice of a local file for pull-based transfers.
    #[allow(non_snake_case)]
    pub fn fsReadChunk(&self, tool: &AITool) -> ToolResult {
        let sourcePath = parameterValue(tool, "source_path");
        let offset = match requiredNumber(tool, "offset") {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let length = match requiredNumber(tool, "length") {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        if offset < 0 || length <= 0 || length > TRANSFER_CHUNK_BYTES as i64 {
            return toolError(
                tool,
                format!("offset/length out of range: offset={offset}, length={length}"),
            );
        }
        let vfs = self.transferVfs();
        let sourcePath = match vfs.resolveResourcePath(None, &sourcePath) {
            Ok(path) => path,
            Err(error) => return toolError(tool, error),
        };
        let totalSize = match vfs.fileInfo(&sourcePath) {
            Ok(info) if info.exists && info.fileType == "file" && offset <= info.size => info.size,
            Ok(_) => return toolError(tool, format!("Source is not a file: {sourcePath}")),
            Err(error) => return toolError(tool, error),
        };
        let bytes = vfs.readFileBytesRange(&sourcePath, offset as u64, length as usize);
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(error) => return toolError(tool, format!("Cannot read source: {error}")),
        };
        if bytes.len() > length as usize || bytes.len() as i64 > totalSize - offset
            || (bytes.is_empty() && offset < totalSize)
        {
            return toolError(tool, "[transfer_unverified] Source size changed during transfer".into());
        }
        let eof = bytes.len() as i64 == totalSize - offset;
        toolData(
            tool,
            jsonResult(serde_json::json!({
                "contentBase64": STANDARD.encode(&bytes),
                "totalSize": totalSize,
                "eof": eof,
            })),
        )
    }

    /// Push orchestrator, runs on the SOURCE device: streams the local source
    /// file to the target device chunk by chunk, then commits with SHA-256.
    #[allow(non_snake_case)]
    pub async fn fsPushFileAsync(&self, tool: &AITool) -> ToolResult {
        let targetNodeId = parameterValue(tool, "target_node_id");
        let sourcePath = parameterValue(tool, "source_path");
        let destinationPath = parameterValue(tool, "destination_path");
        let vfs = self.transferVfs();
        let sourcePath = match vfs.resolveResourcePath(None, &sourcePath) {
            Ok(path) => path,
            Err(error) => return toolError(tool, error),
        };
        let sourceInfo = match vfs.fileInfo(&sourcePath) {
            Ok(info) if info.exists && info.fileType == "file" && info.size >= 0 => info,
            Ok(_) => return toolError(tool, format!("Source is not a file: {sourcePath}")),
            Err(error) => return toolError(tool, error),
        };
        let beginReply = match self
            .executeInternalTool(
                &targetNodeId,
                FS_TRANSFER_BEGIN_TOOL,
                serde_json::json!({
                    "destination_path": destinationPath,
                    "expected_size": sourceInfo.size.to_string(),
                }),
            )
            .await
        {
            Ok(reply) => reply,
            Err(error) => return toolError(tool, format!("Cannot open transfer: {error}")),
        };
        let Some(transferId) = beginReply.get("transferId").and_then(serde_json::Value::as_str)
            .filter(|id| !id.trim().is_empty()) else {
            return toolError(tool, "Target device returned no transfer id".into());
        };
        let Some(destination) = confirmed_target(&beginReply, "destination", &destinationPath) else {
            return toolError(tool, "[transfer_unverified] Target did not confirm the destination".into());
        };
        let mut hasher = Sha256::new();
        let pushResult = self.pushFileChunks(
            &targetNodeId, transferId, &vfs, &sourcePath, &mut hasher, sourceInfo.size,
        ).await.and_then(|()| {
            let after = vfs.fileInfo(&sourcePath)?;
            if !after.exists || after.fileType != "file" || after.size != sourceInfo.size
                || after.lastModified != sourceInfo.lastModified
            {
                return Err("[transfer_unverified] Source changed during transfer".into());
            }
            Ok(())
        });
        if let Err(error) = pushResult {
            // Best-effort abort; the commit with an empty hash never publishes.
            drop(
                self.executeInternalTool(
                    &targetNodeId,
                    FS_TRANSFER_COMMIT_TOOL,
                    serde_json::json!({ "transfer_id": transferId, "expected_sha256": "aborted" }),
                )
                .await,
            );
            return toolError(tool, format!("Transfer failed: {error}"));
        }
        let sha256 = format!("{:x}", hasher.finalize());
        let commitReply = match self
            .executeInternalTool(
                &targetNodeId,
                FS_TRANSFER_COMMIT_TOOL,
                serde_json::json!({
                    "transfer_id": transferId,
                    "expected_sha256": sha256,
                }),
            )
            .await
        {
            Ok(reply) => reply,
            Err(error) => return toolError(tool, format!("Cannot commit transfer: {error}")),
        };
        if !commit_matches(&commitReply, destination, sourceInfo.size, &sha256) {
            return toolError(tool, "[transfer_unverified] Commit did not confirm the path, size and SHA-256".into());
        }
        toolData(
            tool,
            jsonResult(serde_json::json!({
                "size": sourceInfo.size,
                "sha256": sha256,
                "destination": destination,
            })),
        )
    }

    /// Streams bounded VFS reads through the owning backend.
    #[allow(non_snake_case)]
    async fn pushFileChunks(
        &self,
        targetNodeId: &str,
        transferId: &str,
        filesystem: &VisualFileSystem,
        path: &str,
        hasher: &mut Sha256,
        expected: i64,
    ) -> Result<(), String> {
        let mut offset = 0_i64;
        while offset < expected {
            let length = (expected - offset).min(TRANSFER_CHUNK_BYTES as i64) as usize;
            let buffer = filesystem.readFileBytesRange(path, offset as u64, length)?;
            if buffer.is_empty() || buffer.len() > length {
                return Err("[transfer_unverified] Source returned an invalid range".into());
            }
            self.pushOneChunk(targetNodeId, transferId, offset, &buffer).await?;
            hasher.update(&buffer);
            offset += buffer.len() as i64;
        }
        Ok(())
    }

    /// Sends one ordered chunk to the receiving device.
    #[allow(non_snake_case)]
    async fn pushOneChunk(
        &self,
        targetNodeId: &str,
        transferId: &str,
        offset: i64,
        bytes: &[u8],
    ) -> Result<(), String> {
        let reply = self.executeInternalTool(
            targetNodeId,
            FS_TRANSFER_CHUNK_TOOL,
            serde_json::json!({
                "transfer_id": transferId,
                "offset": offset.to_string(),
                "content_base64": STANDARD.encode(bytes),
            }),
        ).await?;
        if reply.get("written").and_then(serde_json::Value::as_i64) != Some(offset + bytes.len() as i64) {
            return Err("[transfer_unverified] Incorrect chunk acknowledgement".into());
        }
        Ok(())
    }

    /// Pull-based transfer: streams a remote file onto this device.
    /// Returns (size, sha256).
    #[allow(non_snake_case)]
    pub async fn fsPullFromRemote(
        &self,
        sourceNodeId: &str,
        sourceInnerPath: &str,
        destinationPath: &str,
    ) -> Result<(i64, String), String> {
        let mut session: Option<TransferSession> = None;
        loop {
            let offset = session.as_ref().map_or(0, |current| current.received);
            let reply = self.executeInternalTool(
                sourceNodeId,
                FS_READ_CHUNK_TOOL,
                serde_json::json!({
                    "source_path": sourceInnerPath,
                    "offset": offset.to_string(),
                    "length": TRANSFER_CHUNK_BYTES.to_string(),
                }),
            ).await?;
            let (size, bytes, eof) = pull_chunk(&reply, offset, session.as_ref().map(|s| s.expectedSize))?;
            // Only create the directory and partial file after validating the first reply.
            let mut current = match session.take() {
                Some(current) => current,
                None => TransferSession::open(self, destinationPath, size)?.1,
            };
            if !bytes.is_empty() { current.append(&bytes)?; }
            if eof { return current.publish(self, None).await; }
            session = Some(current);
        }
    }

    /// Dispatches one internal transport tool to an explicit device.
    #[allow(non_snake_case)]
    pub async fn executeInternalTool(
        &self,
        nodeId: &str,
        toolName: &str,
        parameters: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let serde_json::Value::Object(parameters) = parameters else {
            return Err("Transfer parameters must be an object".into());
        };
        let request = JsToolCallRequest {
            tool_type: "default".to_string(),
            tool_name: toolName.to_string(),
            parameters: parameters.into_iter().map(|(key, value)| {
                let value = match value {
                    serde_json::Value::String(text) => text,
                    other => other.to_string(),
                };
                (key, serde_json::Value::String(value))
            }).collect(),
            device: Some(JsDeviceToolCall {
                node_id: nodeId.to_string(),
                invocation_id: uuid::Uuid::new_v4().to_string(),
                action: JsDeviceToolAction::Execute,
                timeout_ms: 120_000,
            }),
        };
        let gateway = toolRuntimeFileGateway(self.transferRuntimeSupport());
        let reply = gateway.dispatchRemoteTool(request).await;
        if !reply.success || reply.error.is_some() {
            return Err(reply.error.unwrap_or_else(|| "Transfer step failed".to_string()));
        }
        match reply.data {
            JsToolCallResultData::Value(value) => Ok(value),
            JsToolCallResultData::Binary(_) => Err("[transfer_unverified] Expected a structured transfer reply".into()),
        }
    }
}

/// One endpoint of a cross-node transfer.
#[derive(Clone, Debug)]
#[allow(non_snake_case)]
pub struct TransferEndpoint {
    /// `None` when the endpoint is this device.
    pub nodeId: Option<String>,
    /// Target-local path (prefix stripped).
    pub innerPath: String,
    /// The path exactly as typed, for result echo.
    pub typed: String,
}

/// A copy/move whose endpoints live on different devices.
#[allow(non_snake_case)]
pub struct CrossNodeTransfer {
    pub source: TransferEndpoint,
    pub destination: TransferEndpoint,
}

impl StandardFileSystemTools {
    /// Classifies a two-path tool call. Returns `Some` only when the endpoints
    /// live on different devices; `None` keeps the existing single-device flow.
    #[allow(non_snake_case)]
    pub fn resolveTransferEndpoints(
        &self,
        tool: &AITool,
        pathParameters: &[&str],
    ) -> Result<Option<(TransferEndpoint, TransferEndpoint)>, String> {
        use crate::files::FileToolRouting::PreparedFileToolCall;

        let mut snapshot = None;
        let mut endpoints = Vec::with_capacity(2);
        for &name in pathParameters {
            if parameterValue(tool, name).is_empty() { continue; }
            let prepared = self.fileRouting.prepare_with_snapshot(tool, &[name], &mut snapshot)?;
            let endpoint = match prepared {
                PreparedFileToolCall::Local(call) => {
                    let innerPath = parameterValue(&call, name);
                    TransferEndpoint { nodeId: None, typed: innerPath.clone(), innerPath }
                }
                PreparedFileToolCall::Remote { call, nodeId, typedPath, .. } => TransferEndpoint {
                    nodeId: Some(nodeId),
                    innerPath: parameterValue(&call, name),
                    typed: typedPath,
                },
            };
            endpoints.push(endpoint);
        }
        let [source, destination]: [TransferEndpoint; 2] = match endpoints.try_into() {
            Ok(pair) => pair,
            Err(_) => return Ok(None),
        };
        if source.nodeId == destination.nodeId { return Ok(None); }
        Ok(Some((source, destination)))
    }

    /// Streams one file between two devices and verifies size + SHA-256.
    /// Returns (bytes, sha256).
    #[allow(non_snake_case)]
    pub async fn executeCrossNodeTransfer(
        &self,
        source: &TransferEndpoint,
        destination: &TransferEndpoint,
    ) -> Result<(i64, String), String> {
        if source.nodeId.is_none() {
            let vfs = self.transferVfs();
            let sourceInfo = vfs
                .fileInfo(&source.innerPath)
                .map_err(|error| format!("Cannot inspect source: {error}"))?;
            if !sourceInfo.exists {
                return Err(format!("Source does not exist: {}", source.typed));
            }
            if sourceInfo.fileType == "directory" {
                return Err(
                    "Cross-node transfer supports files only; compress the directory first"
                        .to_string(),
                );
            }
            let synthetic = AITool {
                name: FS_PUSH_FILE_TOOL.to_string(),
                parameters: vec![
                    ToolParameter {
                        name: "target_node_id".to_string(),
                        value: destination.nodeId.clone().unwrap_or_default(),
                    },
                    ToolParameter {
                        name: "source_path".to_string(),
                        value: source.innerPath.clone(),
                    },
                    ToolParameter {
                        name: "destination_path".to_string(),
                        value: destination.innerPath.clone(),
                    },
                ],
            };
            let result = self.fsPushFileAsync(&synthetic).await;
            return extractTransferSizeSha(result);
        }
        if destination.nodeId.is_none() {
            return self
                .fsPullFromRemote(
                    source.nodeId.as_deref().unwrap_or_default(),
                    &source.innerPath,
                    &destination.innerPath,
                )
                .await;
        }
        // Remote -> remote: the source device pushes directly to the target.
        let reply = self
            .executeInternalTool(
                source.nodeId.as_deref().unwrap_or_default(),
                FS_PUSH_FILE_TOOL,
                serde_json::json!({
                    "target_node_id": destination.nodeId.clone().unwrap_or_default(),
                    "source_path": source.innerPath,
                    "destination_path": destination.innerPath,
                }),
            )
            .await?;
        if confirmed_target(&reply, "destination", &destination.innerPath).is_none() {
            return Err("[transfer_unverified] Missing or mismatched destination".into());
        }
        extract_size_sha(&reply).ok_or_else(|| "[transfer_unverified] Invalid transfer summary".to_string())
    }

    /// Removes the source after a successful cross-node move.
    #[allow(non_snake_case)]
    pub async fn deleteTransferSource(&self, source: &TransferEndpoint) -> Result<(), String> {
        match &source.nodeId {
            None => {
                let vfs = self.transferVfs();
                let info = vfs.fileInfo(&source.innerPath)?;
                if !info.exists || info.fileType != "file" {
                    return Err("Source is no longer a regular file".into());
                }
                self.synchronizeMappedChanges(&[&source.innerPath], || vfs.deleteFile(&source.innerPath, false)).await
            }
            Some(nodeId) => {
                let reply = self.executeInternalTool(
                    nodeId,
                    "delete_file",
                    serde_json::json!({ "path": source.innerPath, "recursive": "false" }),
                ).await?;
                if reply.get("operation").and_then(serde_json::Value::as_str) != Some("delete")
                    || reply.get("successful").and_then(serde_json::Value::as_bool) != Some(true)
                    || confirmed_target(&reply, "path", &source.innerPath).is_none()
                {
                    return Err("Source device did not confirm deletion".into());
                }
                Ok(())
            }
        }
    }
}

fn extractTransferSizeSha(result: ToolResult) -> Result<(i64, String), String> {
    if !result.success {
        return Err(result
            .error
            .unwrap_or_else(|| "Transfer failed".to_string()));
    }
    match result.result {
        ToolResultData::JsonResultData(data) => {
            extract_size_sha(&data.value).ok_or_else(|| "Target returned no transfer summary".to_string())
        }
        _ => Err("Target returned an unexpected transfer result".to_string()),
    }
}

fn extract_size_sha(value: &serde_json::Value) -> Option<(i64, String)> {
    let size = value.get("size")?.as_i64()?;
    let sha256 = value.get("sha256")?.as_str()?;
    if size < 0 || sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some((size, sha256.to_owned()))
}

/// Only the target can map a native absolute path. Stable VFS addresses must
/// round-trip exactly, and no receipt may redirect the caller to another node.
fn confirmed_target<'a>(reply: &'a serde_json::Value, field: &str, requested: &str) -> Option<&'a str> {
    let actual = reply.get(field)?.as_str()?;
    crate::files::FileToolRouting::matches_peer_path(requested, actual).then_some(actual)
}

fn commit_matches(reply: &serde_json::Value, path: &str, size: i64, digest: &str) -> bool {
    reply.get("path").and_then(serde_json::Value::as_str) == Some(path)
        && extract_size_sha(reply).is_some_and(|(actual, hash)| actual == size && hash == digest)
}

fn pull_chunk(
    reply: &serde_json::Value, offset: i64, expected: Option<i64>,
) -> Result<(i64, Vec<u8>, bool), String> {
    let total = reply.get("totalSize").and_then(serde_json::Value::as_i64)
        .ok_or("[transfer_unverified] Missing source size")?;
    if offset < 0 || total < offset || expected.is_some_and(|size| size != total) {
        return Err("[transfer_unverified] Inconsistent source size".into());
    }
    let content = reply.get("contentBase64").and_then(serde_json::Value::as_str)
        .ok_or("[transfer_unverified] Missing chunk content")?;
    let bytes = decode_chunk(content)?;
    let remaining = total - offset;
    let eof = bytes.len() as i64 == remaining;
    if bytes.len() as i64 > remaining || (bytes.is_empty() && !eof)
        || reply.get("eof").and_then(serde_json::Value::as_bool) != Some(eof)
    {
        return Err("[transfer_unverified] Chunk length or end marker differs from the source size".into());
    }
    Ok((total, bytes, eof))
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn commit_must_confirm_the_original_path_length_and_digest() {
        let path = "/operitapp/outputs/chat/file";
        let digest = "a".repeat(64);
        let receipt = json!({"path": path, "size": 8, "sha256": digest});
        assert!(commit_matches(&receipt, path, 8, &digest));
        for missing in ["path", "size", "sha256"] {
            let mut incomplete = receipt.clone();
            incomplete.as_object_mut().unwrap().remove(missing);
            assert!(!commit_matches(&incomplete, path, 8, &digest));
        }
        assert!(!commit_matches(&receipt, "/other", 8, &digest));
        assert!(!commit_matches(&receipt, path, 7, &digest));
        assert!(!commit_matches(&receipt, path, 8, &"b".repeat(64)));
        assert!(extract_size_sha(&json!({"size":-1, "sha256":digest})).is_none());
        assert!(extract_size_sha(&json!({"size":8, "sha256":"z".repeat(64)})).is_none());
        assert_eq!(confirmed_target(&receipt, "path", path), Some(path));
        assert!(confirmed_target(&receipt, "path", "/operitapp/other").is_none());
        assert!(confirmed_target(&json!({"path":"peer:/file"}), "path", "/home/user/file").is_none());
    }

    #[test]
    fn chunks_enforce_encoded_and_decoded_caps_including_base64_padding() {
        for length in [TRANSFER_CHUNK_BYTES, TRANSFER_CHUNK_BYTES + 1, TRANSFER_CHUNK_BYTES + 4] {
            let encoded = STANDARD.encode(vec![3; length]);
            assert_eq!(decode_chunk(&encoded).is_ok(), length == TRANSFER_CHUNK_BYTES);
        }
        assert!(decode_chunk("invalid!").is_err());
    }

    #[test]
    fn pull_accepts_short_reads_and_empty_files_but_rejects_inconsistent_eof() {
        let mut reply = json!({"totalSize":5, "contentBase64":STANDARD.encode(b"ab"), "eof":false});
        assert_eq!(pull_chunk(&reply, 0, None).unwrap(), (5, b"ab".to_vec(), false));
        assert!(pull_chunk(&reply, 0, Some(6)).is_err());
        assert!(pull_chunk(&reply, 3, Some(5)).is_err());
        reply["eof"] = json!(true);
        assert!(pull_chunk(&reply, 0, None).is_err());
        assert!(pull_chunk(&reply, 4, Some(5)).is_err());
        assert_eq!(pull_chunk(&reply, 3, Some(5)).unwrap(), (5, b"ab".to_vec(), true));
        reply["contentBase64"] = json!("");
        assert!(pull_chunk(&reply, 2, Some(5)).is_err());
        reply["totalSize"] = json!(0);
        assert_eq!(pull_chunk(&reply, 0, None).unwrap(), (0, Vec::new(), true));
        reply["totalSize"] = json!(-1);
        assert!(pull_chunk(&reply, 0, None).is_err());
    }
}
