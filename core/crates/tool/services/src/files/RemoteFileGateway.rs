//! Outbound cross-device file access over the existing device-tool transport.
//!
//! A remote file operation runs the same built-in tool on the target node via
//! `core.tools`, so the target's own path mapping, capability mode, and result
//! shapes apply unchanged. Only the echoed paths are rewritten back into the
//! `node:` syntax the caller typed.

use std::collections::BTreeMap;
use std::sync::Arc;

use operit_plugin_sdk::javascript::{
    JsDeviceToolAction, JsDeviceToolCall, JsExecutionCompletion, JsToolCallRequest,
    JsToolCallResult, JsToolCallResultData,
};
use serde_json::Value;
use operit_host_api::{FileEntry, HostError, HostOperationFuture, TerminalDirectory};
use operit_vfs::VfsPath;

use crate::ConversationMarkupManager::ToolResult;
use crate::ToolExecutionManager::AITool;
use crate::tools::ToolResultDataClasses::{stringResultData, JsonResultData, ToolResultData};
use crate::runtime_support::{RuntimeCoreNodeRouteState, ToolRuntimeSupport};

/// One remote file operation deadline; relayed links may be slow but reads are small.
const REMOTE_FILE_TOOL_TIMEOUT_MS: u64 = 60_000;

/// File access hints are consumed once by routing and never forwarded to peers.
pub const FILE_SOURCE_NODE: &str = "source_node";
pub const FILE_LOCAL_ONLY: &str = "local_only";
pub const FILE_PREFER_LOCAL: &str = "prefer_local";
pub const FILE_ACCESS_HINTS: [&str; 3] = [FILE_SOURCE_NODE, FILE_LOCAL_ONLY, FILE_PREFER_LOCAL];

/// Outbound cross-device file transport owned by the embedding runtime.
pub trait RemoteFileGateway: Send + Sync {
    /// Returns one consistent snapshot of the device space.
    #[allow(non_snake_case)]
    fn routeState(&self) -> Result<RuntimeCoreNodeRouteState, String>;

    /// Runs one tool invocation on an explicitly selected device.
    #[allow(non_snake_case)]
    fn dispatchRemoteTool(
        &self,
        request: JsToolCallRequest,
    ) -> JsExecutionCompletion<JsToolCallResult>;
}

struct ToolRuntimeFileGateway(Arc<dyn ToolRuntimeSupport>);

impl RemoteFileGateway for ToolRuntimeFileGateway {
    #[allow(non_snake_case)]
    fn routeState(&self) -> Result<RuntimeCoreNodeRouteState, String> {
        self.0.coreNodeRouteState()
    }

    #[allow(non_snake_case)]
    fn dispatchRemoteTool(
        &self,
        request: JsToolCallRequest,
    ) -> JsExecutionCompletion<JsToolCallResult> {
        self.0.executeDeviceTool(request)
    }
}

/// Wraps the installed tool runtime support into the narrower file gateway.
#[allow(non_snake_case)]
pub fn toolRuntimeFileGateway(support: Arc<dyn ToolRuntimeSupport>) -> Arc<dyn RemoteFileGateway> {
    Arc::new(ToolRuntimeFileGateway(support))
}

/// Pins the node ID and root at launch, independent of later chat or alias changes.
pub(crate) struct PeerDirectory {
    pub gateway: Arc<dyn RemoteFileGateway>,
    pub node: String,
    pub root: String,
}

impl PeerDirectory {
    /// Dispatches only the file operation selected by the host adapter.
    fn call(&self, name: &str, relative: &str) -> HostOperationFuture<'static, ToolResultData> {
        let path = VfsPath::normalizeRelativePath(relative).and_then(|path| {
            if path != relative || path.contains('\0') { return Err("Invalid mounted path".into()); }
            VfsPath::joinVfsPath(&self.root, &path)
        });
        let gateway = self.gateway.clone();
        let node = self.node.clone();
        let name = name.to_owned();
        Box::pin(async move {
            let path = path.map_err(HostError::new)?;
            let state = gateway.routeState().map_err(HostError::new)?;
            if node == state.currentNodeId || !state.nodes.iter().any(|peer| peer.nodeId == node && peer.reachable && peer.canExecute) {
                return Err(HostError::new(format!("Remote directory is no longer available on {node}")));
            }
            let call = AITool { name, parameters: vec![crate::ToolExecutionManager::ToolParameter {
                name: "path".into(), value: path.clone(),
            }] };
            let request = buildRemoteFileToolRequest(&call, &node).map_err(HostError::new)?;
            let reply = gateway.dispatchRemoteTool(request).await;
            let result = remoteReplyToToolResult(&call, reply, &path, &node);
            match result.error { Some(error) => Err(HostError::new(error)), None => Ok(result.result) }
        })
    }
}

impl TerminalDirectory for PeerDirectory {
    /// Uses peer metadata without dereferencing paths supplied by the peer.
    fn list(&self, path: &str) -> HostOperationFuture<'static, Vec<FileEntry>> {
        let request = self.call("list_files", path);
        Box::pin(async move {
            let ToolResultData::DirectoryListingData(list) = request.await? else {
                return Err(HostError::new("Invalid remote directory listing"));
            };
            list.entries.into_iter().map(|entry| {
                if entry.name.is_empty() || entry.name.contains(['/', '\\', '\0']) || matches!(entry.name.as_str(), "." | "..") {
                    return Err(HostError::new("Invalid remote file name"));
                }
                Ok(FileEntry { name: entry.name, isDirectory: entry.isDirectory, size: entry.size,
                    permissions: entry.permissions, lastModified: entry.lastModified })
            }).collect()
        })
    }

    /// Preserves arbitrary binary content across device-tool transport.
    fn read(&self, path: &str) -> HostOperationFuture<'static, Vec<u8>> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let request = self.call("read_file_binary", path);
        Box::pin(async move {
            let ToolResultData::BinaryFileContentData(file) = request.await? else {
                return Err(HostError::new("Invalid remote file response"));
            };
            STANDARD.decode(file.contentBase64).map_err(|error| HostError::new(error.to_string()))
        })
    }
}

/// Keep an individual transport replay separate from two deliberately identical
/// invocations. The caller's explicit intent key survives across new requests.
fn bind_mutation_key(request: &mut JsToolCallRequest, ai: bool) {
    if !ai || !crate::tools::DeviceTools::is_file_mutation(&request.tool_name)
        || request.parameters.contains_key("idempotency_key")
    {
        return;
    }
    if let Some(device) = &request.device {
        request.parameters.insert("idempotency_key".into(), Value::String(
            format!("dispatch-{}", device.invocation_id)
        ));
    }
}

/// Builds a device-tool request that runs the same tool on the target node.
///
/// Callers pass parameters whose path values were already rewritten to target
///-local form; every other parameter travels verbatim as its string form.
#[allow(non_snake_case)]
pub fn buildRemoteFileToolRequest(
    call: &AITool,
    nodeId: &str,
) -> Result<JsToolCallRequest, String> {
    let mut parameters = BTreeMap::new();
    for parameter in &call.parameters {
        parameters.insert(parameter.name.clone(), Value::String(parameter.value.clone()));
    }
    let device = JsDeviceToolCall {
        node_id: nodeId.to_string(),
        invocation_id: uuid::Uuid::new_v4().to_string(),
        action: JsDeviceToolAction::Execute,
        timeout_ms: REMOTE_FILE_TOOL_TIMEOUT_MS,
    };
    device.validate()?;
    let mut request = JsToolCallRequest {
        tool_type: "default".to_string(),
        tool_name: call.name.trim().to_string(),
        parameters,
        device: Some(device),
    };
    let ai = crate::ToolExecutionManager::ToolExecutionManager::currentToolInvocationContext()
        .is_some_and(|context| context.isAiCall());
    bind_mutation_key(&mut request, ai);
    Ok(request)
}

/// Reject contradictory receipts before restoring the original node prefix.
fn validate_peer_receipt(call: &AITool, data: &ToolResultData) -> Result<(), &'static str> {
    use crate::files::FileToolRouting::{expected_operation, matches_peer_path};
    let operation = match data.displayData() {
        ToolResultData::FileOperationData(operation) => operation,
        ToolResultData::FileApplyResultData(result) => &result.operation,
        _ if crate::tools::DeviceTools::is_file_mutation(&call.name) => return Err("Missing file operation receipt"),
        _ => return Ok(()),
    };
    let (expected, field) = expected_operation(call).map_err(|_| "Unexpected file operation receipt")?;
    let requested = call.parameters.iter().find(|p| p.name == field).ok_or("Missing target")?.value.trim();
    let requested = VfsPath::splitNodePath(requested).map_or(requested, |(_, path)| path);
    if !operation.successful || operation.operation != expected || !matches_peer_path(requested, &operation.path) {
        return Err("Peer did not confirm the requested operation and target");
    }
    if let ToolResultData::JsonResultData(model) = data.modelData().as_ref() {
        if model.value.get("path").is_some_and(|path| path.as_str() != Some(operation.path.as_str()))
            || model.value.get("operation").is_some_and(|op| op.as_str() != Some(expected))
        {
            return Err("Conflicting display and model receipts");
        }
    }
    Ok(())
}

/// Converts one remote tool reply into a local tool result, restoring the
/// typed `node:` prefix on every echoed path. Child paths returned by the
/// remote (`find_files`, `grep_*`) take `nodePrefix:` so they stay addressable.
#[allow(non_snake_case)]
pub fn remoteReplyToToolResult(
    call: &AITool,
    reply: JsToolCallResult,
    typedPath: &str,
    nodePrefix: &str,
) -> ToolResult {
    if !reply.success || reply.error.is_some() {
        return ToolResult {
            toolName: call.name.clone(),
            success: false,
            result: stringResultData(""),
            error: Some(reply.error.unwrap_or_else(|| {
                "Remote file operation failed without a reported error".to_string()
            })),
        };
    }
    let invalid = |reason: &str| ToolResult {
        toolName: call.name.clone(),
        success: false,
        result: stringResultData(""),
        error: Some(format!("[invalid_peer_result] {reason}")),
    };
    let value = match reply.data {
        JsToolCallResultData::Value(value) => value,
        JsToolCallResultData::Binary(_) => return invalid("Expected a structured file reply"),
    };
    let mut data = if value.get("__type").is_some() {
        match serde_json::from_value::<ToolResultData>(value) {
            Ok(data) => data,
            Err(_) => return invalid("Invalid typed file reply"),
        }
    } else {
        ToolResultData::JsonResultData(JsonResultData { value })
    };
    if let Err(reason) = validate_peer_receipt(call, &data) { return invalid(reason); }
    qualifyRemoteResultPaths(&mut data, typedPath, nodePrefix);
    ToolResult {
        toolName: call.name.clone(),
        success: true,
        result: data,
        error: None,
    }
}

/// Restores `node:` prefixes on every echoed path of a remote reply.
#[allow(non_snake_case)]
pub fn qualifyRemoteResultPaths(data: &mut ToolResultData, typedPath: &str, nodePrefix: &str) {
    match data {
        ToolResultData::PresentedResultData(result) => {
            qualifyRemoteResultPaths(&mut result.display, typedPath, nodePrefix);
            if let ToolResultData::JsonResultData(model) = result.model.as_mut() {
                if let Some(path) = model.value.get_mut("path") {
                    *path = Value::String(typedPath.to_owned());
                }
                if let Some(files) = model.value.get_mut("files").and_then(Value::as_array_mut) {
                    for file in files {
                        if let Some(path) = file.as_str() {
                            *file = Value::String(VfsPath::nodePath(nodePrefix, path));
                        }
                    }
                }
                if let Some(matches) = model.value.get_mut("matches").and_then(Value::as_array_mut) {
                    for hit in matches {
                        if let Some(path) = hit.get("path").and_then(Value::as_str) {
                            hit["path"] = Value::String(VfsPath::nodePath(nodePrefix, path));
                        }
                    }
                }
            }
        }
        ToolResultData::DirectoryListingData(entry) => entry.path = typedPath.to_string(),
        ToolResultData::FileContentData(entry) => entry.path = typedPath.to_string(),
        ToolResultData::BinaryFileContentData(entry) => entry.path = typedPath.to_string(),
        ToolResultData::FilePartContentData(entry) => entry.path = typedPath.to_string(),
        ToolResultData::FileExistsData(entry) => entry.path = typedPath.to_string(),
        ToolResultData::FileInfoData(entry) => entry.path = typedPath.to_string(),
        ToolResultData::FileOperationData(entry) => entry.path = typedPath.to_string(),
        ToolResultData::FileApplyResultData(entry) => entry.operation.path = typedPath.to_string(),
        ToolResultData::FindFilesResultData(entry) => {
            entry.path = typedPath.to_string();
            entry.files = entry
                .files
                .iter()
                .map(|file| operit_vfs::VfsPath::nodePath(nodePrefix, file))
                .collect();
        }
        ToolResultData::GrepResultData(entry) => {
            entry.searchPath = typedPath.to_string();
            for fileMatch in &mut entry.matches {
                fileMatch.filePath = operit_vfs::VfsPath::nodePath(nodePrefix, &fileMatch.filePath);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolExecutionManager::ToolParameter;
    use crate::tools::ToolResultDataClasses::{
        BinaryFileContentData, FileContentData, FileOperationData, FindFilesResultData,
        GrepFileMatch, GrepResultData,
    };

    fn call(name: &str, parameters: Vec<(&str, &str)>) -> AITool {
        AITool {
            name: name.to_string(),
            parameters: parameters
                .into_iter()
                .map(|(name, value)| ToolParameter { name: name.to_string(), value: value.to_string() })
                .collect(),
        }
    }

    fn replyValue(data: ToolResultData) -> JsToolCallResult {
        JsToolCallResult {
            success: true,
            data: JsToolCallResultData::Value(
                serde_json::from_str(&data.toJson()).expect("reply serialization failed"),
            ),
            error: None,
        }
    }

    /// Exercises the real device-tool request and response formats at the mounted directory boundary.
    #[tokio::test]
    async fn mounted_files_use_the_pinned_node_and_relative_names() {
        use crate::tools::ToolResultDataClasses::{DirectoryListingData, FileEntry as Entry};
        struct Gateway;
        impl RemoteFileGateway for Gateway {
            /// Supplies the peer identity used by both operations.
            fn routeState(&self) -> Result<RuntimeCoreNodeRouteState, String> {
                Ok(RuntimeCoreNodeRouteState {
                    currentNodeId: "local".into(),
                    nodes: vec![crate::runtime_support::RuntimeCoreNodeStatus {
                        nodeId: "peer".into(), displayName: "phone".into(), userName: String::new(),
                        platform: "android".into(), model: String::new(), reachable: true, canExecute: true,
                        relayHops: None, relayPath: None,
                    }],
                })
            }
            /// Requires an unqualified path on the selected peer and returns typed file results.
            fn dispatchRemoteTool(&self, request: JsToolCallRequest) -> JsExecutionCompletion<JsToolCallResult> {
                assert_eq!(request.device.unwrap().node_id, "peer");
                let path = request.parameters["path"].as_str().unwrap().to_owned();
                Box::pin(async move {
                    replyValue(match request.tool_name.as_str() {
                        "list_files" => {
                            assert_eq!(path, "/virtual/linux/demo");
                            ToolResultData::DirectoryListingData(DirectoryListingData { path, entries: vec![Entry {
                                name: "文件.bin".into(), isDirectory: false, size: 2,
                                permissions: "r-".into(), lastModified: String::new(),
                            }] })
                        }
                        "read_file_binary" => {
                            assert_eq!(path, "/virtual/linux/demo/文件.bin");
                            ToolResultData::BinaryFileContentData(BinaryFileContentData { path, size: 2, contentBase64: "AP8=".into() })
                        }
                        name => panic!("unexpected tool {name}"),
                    })
                })
            }
        }
        let mount = PeerDirectory { gateway: Arc::new(Gateway), node: "peer".into(), root: "/virtual/linux/demo".into() };
        let files = mount.list("").await.unwrap();
        assert_eq!(mount.read(&files[0].name).await.unwrap(), [0, 255]);
        for path in ["../file", "/file", "a\\file", "a//file"] {
            assert!(mount.read(path).await.is_err());
        }
    }

    #[test]
    fn ai_transport_replay_uses_one_dispatch_key_and_preserves_explicit_intents() {
        let append = call("write_file", vec![("path", "/a"), ("content", "line"), ("append", "true")]);
        let mut first = buildRemoteFileToolRequest(&append, "core-peer").unwrap();
        bind_mutation_key(&mut first, false);
        assert!(!first.parameters.contains_key("idempotency_key"));
        bind_mutation_key(&mut first, true);
        let key = first.parameters["idempotency_key"].clone();
        bind_mutation_key(&mut first, true);
        assert_eq!(first.parameters["idempotency_key"], key);
        let mut second = buildRemoteFileToolRequest(&append, "core-peer").unwrap();
        bind_mutation_key(&mut second, true);
        assert_ne!(second.parameters["idempotency_key"], key);
        second.parameters.insert("idempotency_key".into(), serde_json::json!("intent-1"));
        bind_mutation_key(&mut second, true);
        assert_eq!(second.parameters["idempotency_key"], "intent-1");
        let mut read = buildRemoteFileToolRequest(&call("read_file", vec![("path","/a")]), "core-peer").unwrap();
        bind_mutation_key(&mut read, true);
        assert!(!read.parameters.contains_key("idempotency_key"));
    }

    #[test]
    fn remoteRequestsKeepToolIdentityAndRewrittenPaths() {
        let call = call(
            "read_file",
            vec![("path", "/home/user/a.txt"), ("encoding", "utf8")],
        );
        let request = buildRemoteFileToolRequest(&call, "core-1-cas").unwrap();
        let device = request.device.as_ref().unwrap();
        assert_eq!(device.node_id, "core-1-cas");
        assert_eq!(device.action, JsDeviceToolAction::Execute);
        assert_eq!(request.qualified_tool_name(), "read_file");
        assert_eq!(
            request.parameters.get("path").and_then(Value::as_str),
            Some("/home/user/a.txt")
        );
        assert_eq!(
            request.parameters.get("encoding").and_then(Value::as_str),
            Some("utf8")
        );
    }

    #[test]
    fn remoteRepliesRestoreTypedPathsOnEveryEcho() {
        let listCall = call("list_files", vec![("path", "cas:/virtual/nas/data")]);
        let reply = replyValue(ToolResultData::DirectoryListingData(crate::tools::ToolResultDataClasses::DirectoryListingData {
            path: "/virtual/nas/data".to_string(),
            entries: vec![],
        }));
        let result = remoteReplyToToolResult(&listCall, reply, "cas:/virtual/nas/data", "cas");
        assert!(result.success);
        let ToolResultData::DirectoryListingData(listing) = result.result else {
            panic!("expected the directory listing to survive the round-trip");
        };
        assert_eq!(listing.path, "cas:/virtual/nas/data");

        let readCall = call("read_file", vec![("path", "cas:/home/user/a.txt")]);
        let reply = replyValue(ToolResultData::FileContentData(FileContentData {
            path: "/home/user/a.txt".to_string(),
            content: "hello".to_string(),
            size: 5,
        }));
        let result = remoteReplyToToolResult(&readCall, reply, "cas:/home/user/a.txt", "cas");
        let ToolResultData::FileContentData(content) = result.result else {
            panic!("expected the file content to survive the round-trip");
        };
        assert_eq!(content.path, "cas:/home/user/a.txt");
        assert_eq!(content.content, "hello");
    }

    #[test]
    fn remote_results_preserve_vfs_roots() {
        let mut data = ToolResultData::FindFilesResultData(FindFilesResultData {
            path: "/mnt/nas".into(), pattern: "*".into(),
            files: vec!["/mnt/nas/file.txt".into(), "/app/workspaces/demo/file.txt".into()],
        });
        qualifyRemoteResultPaths(&mut data, "cas:/mnt/nas", "cas");
        let ToolResultData::FindFilesResultData(find) = data else { panic!() };
        assert_eq!(find.path, "cas:/mnt/nas");
        assert_eq!(find.files, vec!["cas://mnt/nas/file.txt", "cas://app/workspaces/demo/file.txt"]);
    }

    #[test]
    fn remoteFindAndGrepRepliesPrefixEveryChildPath() {
        let mut findData = ToolResultData::FindFilesResultData(FindFilesResultData {
            path: "/virtual/nas".to_string(),
            pattern: "*.rs".to_string(),
            files: vec!["/virtual/nas/src/lib.rs".to_string(), "/virtual/nas/README.md".to_string()],
        });
        qualifyRemoteResultPaths(&mut findData, "cas:/virtual/nas", "cas");
        let ToolResultData::FindFilesResultData(find) = &findData else { panic!() };
        assert_eq!(find.path, "cas:/virtual/nas");
        assert_eq!(find.files[0], "cas://virtual/nas/src/lib.rs");
        assert_eq!(find.files[1], "cas://virtual/nas/README.md");

        let mut grepData = ToolResultData::GrepResultData(GrepResultData {
            searchPath: "/virtual/nas".to_string(),
            pattern: "TODO".to_string(),
            matches: vec![GrepFileMatch {
                filePath: "/virtual/nas/src/lib.rs".to_string(),
                lineMatches: vec![],
            }],
            totalMatches: 1,
            filesSearched: 3,
        });
        qualifyRemoteResultPaths(&mut grepData, "cas:/virtual/nas", "cas");
        let ToolResultData::GrepResultData(grep) = &grepData else { panic!() };
        assert_eq!(grep.searchPath, "cas:/virtual/nas");
        assert_eq!(grep.matches[0].filePath, "cas://virtual/nas/src/lib.rs");
    }

    #[test]
    fn untypedRepliesFallBackToJsonAndFailuresStayFailures() {
        let call = call("file_info", vec![("path", "cas:/virtual/nas")]);
        let untyped = JsToolCallResult {
            success: true,
            data: JsToolCallResultData::Value(serde_json::json!({ "custom": true })),
            error: None,
        };
        let result = remoteReplyToToolResult(&call, untyped, "cas:/virtual/nas", "cas");
        assert!(result.success);
        assert!(matches!(result.result, ToolResultData::JsonResultData(_)));

        let failure = JsToolCallResult {
            success: false,
            data: JsToolCallResultData::Value(serde_json::json!(null)),
            error: Some("Device is offline".to_string()),
        };
        let result = remoteReplyToToolResult(&call, failure, "cas:/virtual/nas", "cas");
        assert!(!result.success);
        assert_eq!(result.error.as_deref(), Some("Device is offline"));
    }

    #[test]
    fn inconsistent_peer_receipts_never_become_successes_after_path_rewriting() {
        let request = call("delete_file", vec![("path", "/operitapp/outputs/chat/a")]);
        let receive = |reply| remoteReplyToToolResult(&request, reply, "desk:/operitapp/outputs/chat/a", "desk");
        let operation = |action: &str, path: &str, successful| ToolResultData::FileOperationData(FileOperationData {
            operation: action.into(), path: path.into(), successful, details: String::new(),
        });
        let target = "/operitapp/outputs/chat/a";
        assert!(receive(replyValue(operation("delete", target, true))).success);
        assert!(!receive(replyValue(operation("delete", target, false))).success);
        assert!(!receive(replyValue(operation("delete", "/operitapp/other", true))).success);
        assert!(!receive(replyValue(operation("open", target, true))).success);
        let mismatch = ToolResultData::presented(operation("delete", target, true),
            ToolResultData::JsonResultData(JsonResultData { value: serde_json::json!({"path":"/other"}) }));
        assert!(!receive(replyValue(mismatch)).success);
        let mut conflict = replyValue(operation("delete", target, true));
        conflict.error = Some("peer failed".into());
        assert!(!receive(conflict).success);
        let broken = JsToolCallResult {
            success: true, error: None,
            data: JsToolCallResultData::Value(serde_json::json!({"__type":"FileOperationData"})),
        };
        assert!(!receive(broken).success);
    }

    #[test]
    fn model_and_display_paths_round_trip_without_rewriting_file_content() {
        let data = ToolResultData::presented(
            ToolResultData::FileContentData(FileContentData {
                path: "/virtual/data/doc".into(), content: "/local/text".into(), size: 11,
            }),
            ToolResultData::JsonResultData(JsonResultData { value: serde_json::json!({
                "path":"/virtual/data/doc","content":"/local/text","nextByteOffset":11,
                "files":["/virtual/data/a"],"matches":[{"path":"/virtual/data/b","line":4}]
            }) }),
        );
        let tool = call("read_file", vec![("path", "/virtual/data/doc")]);
        let result = remoteReplyToToolResult(&tool, replyValue(data), "desk:/virtual/data/doc", "desk");
        assert!(result.success);
        let ToolResultData::FileContentData(display) = result.result.displayData() else { panic!() };
        assert_eq!(display.path, "desk:/virtual/data/doc");
        let model = result.result.modelData().toBusinessValue();
        assert_eq!(model["path"], display.path);
        assert_eq!(model["content"], "/local/text");
        assert_eq!(model["nextByteOffset"], 11);
        assert_eq!(model["files"][0], "desk://virtual/data/a");
        assert_eq!(model["matches"][0]["path"], "desk://virtual/data/b");
    }

    /// Keeps every file payload variant deserializable through the tagged enum.
    #[test]
    fn taggedPayloadsSurviveSerialization() {
        for json in [
            ToolResultData::BinaryFileContentData(BinaryFileContentData {
                path: "/virtual/nas/a.bin".to_string(),
                contentBase64: "aGk=".to_string(),
                size: 2,
            })
            .toJson(),
            ToolResultData::FileOperationData(FileOperationData {
                operation: "delete".to_string(),
                path: "/virtual/nas/a.bin".to_string(),
                successful: true,
                details: String::new(),
            })
            .toJson(),
        ] {
            let parsed: ToolResultData =
                serde_json::from_str(&json).expect("payload must deserialize");
            assert_eq!(parsed.toJson(), json);
        }
    }
}
