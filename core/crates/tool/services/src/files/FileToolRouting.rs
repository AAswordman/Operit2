//! Shared path preparation and device routing for tools that consume VFS files.
use std::sync::Arc;

use operit_vfs::{VfsPath, VisualFileSystem::VisualFileSystem};
use super::RemoteFileGateway::{
    buildRemoteFileToolRequest, remoteReplyToToolResult, RemoteFileGateway,
    FILE_ACCESS_HINTS, FILE_SOURCE_NODE, FILE_LOCAL_ONLY, FILE_PREFER_LOCAL,
};
use crate::runtime_support::{
    coreNodeReferenceLabel, CoreNodeReferenceMatch, QualifiedVfsResolution, RuntimeCoreNodeRouteState,
};
use crate::tools::ToolResultDataClasses::stringResultData;
use crate::ConversationMarkupManager::ToolResult;
use crate::ToolExecutionManager::{AITool, ToolExecutionManager};
use operit_host_api::RuntimeStorageHost;

/// Message for calls whose path parameters resolve to different devices.
const CROSS_NODE_TRANSFER_MESSAGE: &str = "[node_conflict] This operation requires paths on one node. For a cross-device copy or move, qualify each endpoint separately and omit node_id.";

/// One file-tool invocation resolved to its execution device.
#[derive(Clone, Debug)]
#[allow(non_snake_case)]
pub(crate) enum PreparedFileToolCall {
    /// Runs on this device; self-owned `nodeName:` prefixes were stripped.
    Local(AITool),
    /// Runs on another space member; paths are already target-local.
    Remote {
        call: AITool,
        nodeId: String,
        /// The qualified path exactly as typed, for result echo round-trips.
        typedPath: String,
        /// The typed node reference alone, for re-qualifying child paths.
        nodePrefix: String,
    },
}

/// Resolves file arguments using the current directory and the runtime's device space.
#[derive(Clone)]
pub(crate) struct FileToolRouting {
    filesystem: VisualFileSystem,
    runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
    gateway: Arc<dyn RemoteFileGateway>,
}

/// Resolves a selector once. Only an explicitly chosen, executable peer may receive a call.
pub(crate) fn execution_node<'a>(
    state: &'a RuntimeCoreNodeRouteState,
    selector: &str,
    operation: &str,
) -> Result<&'a str, String> {
    let node = match state.resolveNodeReference(selector) {
        CoreNodeReferenceMatch::Resolved(node) => node,
        CoreNodeReferenceMatch::Unknown => return Err(format!(
            "[node_unknown] '{selector}' is not a member of this Space. Check list_core_nodes."
        )),
        CoreNodeReferenceMatch::Ambiguous(nodes) => {
            let ids = nodes.iter().take(8).map(|node| node.nodeId.as_str()).collect::<Vec<_>>();
            return Err(format!("[node_ambiguous] '{selector}' matches multiple devices: {}", ids.join(", ")));
        }
    };
    if node.nodeId != state.currentNodeId {
        if !node.canExecute {
            return Err(format!("[node_unsupported] Device cannot run {operation} operations: {}", coreNodeReferenceLabel(node)));
        }
        if !node.reachable {
            return Err(format!("[node_unreachable] Device is currently unreachable: {}", coreNodeReferenceLabel(node)));
        }
    }
    Ok(&node.nodeId)
}

/// This is a syntax check only. Mapping an absolute native path belongs to its target host.
fn absolute_resource(path: &str) -> bool {
    let bytes = path.trim().as_bytes();
    bytes.first() == Some(&b'/') || (bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(1) == Some(&b':'))
}

fn split_resource(path: &str) -> Result<(Option<&str>, &str), String> {
    let (owner, inner) = match VfsPath::splitNodePath(path) {
        Some((node, inner)) => (Some(node), inner.trim()),
        None => (None, path.trim()),
    };
    if inner.is_empty() || inner.contains('\0') || VfsPath::splitNodePath(inner).is_some() {
        return Err("[invalid_path] Expected one device and a non-empty file path".into());
    }
    Ok((owner, inner))
}

impl FileToolRouting {
    /// Resolving a name must not allocate a chat output directory. Creation
    /// belongs to an admitted write or the chat's own initialization.
    fn directory(&self) -> Result<Option<String>, String> {
        let Some(context) = ToolExecutionManager::currentToolRuntimeContext() else { return Ok(None); };
        if let Some(workspace) = context.workspacePath.filter(|path| !path.trim().is_empty()) {
            return Ok(Some(workspace));
        }
        match context.callerChatId {
            Some(chat) => operit_store::ChatOutputStore::ChatOutputStore::new(self.runtimeStorageHost.clone()).directory(&chat),
            None => Ok(None),
        }
    }

    /// Absolute resources do not need a chat directory or a local output binding.
    pub(crate) fn resolveAddress(&self, path: &str) -> Result<String, String> {
        let (owner, inner) = split_resource(path)?;
        if absolute_resource(inner) {
            return match owner {
                Some(_) => Ok(path.trim().to_owned()),
                None => self.filesystem.resolveResourcePath(None, inner),
            };
        }
        VfsPath::resolveAddress(self.directory()?.as_deref(), path)
    }

    /// Binds path preparation to the same storage and transport as the owning runtime.
    pub(crate) fn new(
        filesystem: VisualFileSystem,
        runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
        gateway: Arc<dyn RemoteFileGateway>,
    ) -> Self {
        Self {
            filesystem,
            runtimeStorageHost,
            gateway,
        }
    }

    /// Resolves one local argument against the owning invocation's file directory.
    pub(crate) fn resolveLocalPath(&self, path: &str) -> Result<String, String> {
        self.filesystem.resolveResourcePath(None, &self.resolveAddress(path)?)
    }

    /// Resolves relative paths and qualified device references before any host access.
    #[allow(non_snake_case)]
    pub(crate) fn prepare(
        &self,
        tool: &AITool,
        pathParameters: &[&str],
    ) -> Result<PreparedFileToolCall, String> {
        let prepared = self.prepare_with_snapshot(tool, pathParameters, &mut None)?;
        if let (PreparedFileToolCall::Local(local), Some(field)) =
            (&prepared, crate::ToolExecutionManager::output_field(&tool.name))
        {
            if let Some(target) = local.parameters.iter().find(|p| p.name == field) {
                ToolExecutionManager::local_output_candidate(&target.value);
            }
        }
        Ok(prepared)
    }

    /// Cross-device move and copy must resolve both endpoints using the same
    /// node table and directory ownership rules as a single-path request.
    pub(crate) fn prepare_with_snapshot(
        &self,
        tool: &AITool,
        path_parameters: &[&str],
        snapshot: &mut Option<RuntimeCoreNodeRouteState>,
    ) -> Result<PreparedFileToolCall, String> {
        let mut call = tool.clone();
        let selector = tool.parameters.iter().find(|p| p.name == "node_id").map(|p| p.value.trim());
        if selector == Some("") {
            return Err("[node_unknown] node_id must not be blank".into());
        }
        let source = parameterValue(tool, FILE_SOURCE_NODE);
        let localOnly = parameterValue(tool, FILE_LOCAL_ONLY) == "true";
        let preferLocal = parameterValue(tool, FILE_PREFER_LOCAL) == "true";
        if localOnly || !source.is_empty() || preferLocal {
            if selector.is_some() {
                return Err("[node_conflict] node_id cannot be combined with file access hints".into());
            }
            if !matches!(tool.name.as_str(), "read_file_binary" | "open_file") {
                return Err("Local file access hints require a binary read or file open operation".into());
            }
            let input = parameterValue(tool, "path");
            let (prefix, inner) = split_resource(&input)?;
            let address = if !source.is_empty() && prefix.is_none() && absolute_resource(inner) {
                format!("{source}:{inner}")
            } else {
                let address = self.resolveAddress(&input)?;
                if !source.is_empty() && VfsPath::splitNodePath(&address).is_none() {
                    VfsPath::nodePath(&source, &address)
                } else { address }
            };
            let local = VfsPath::localPath(&address, None).map(str::to_owned).or_else(|| {
                match self.gateway.routeState().ok()?.resolveQualifiedVfsPath(&address).ok()? {
                    QualifiedVfsResolution::LocalPath(path) => Some(path.to_owned()),
                    QualifiedVfsResolution::RemoteTarget { .. } => None,
                }
            });
            let shared = VfsPath::splitNodePath(&address)
                .is_some_and(|(_, path)| VfsPath::managedStoragePath(path).is_some());
            let candidate = local.as_deref().or_else(|| (preferLocal && shared).then_some(address.as_str()));
            let available = candidate.map(|path| self.filesystem.localFilePath(path, None)).transpose()?.flatten();
            let path = match available {
                Some(path) => path,
                None if localOnly => return Err("File is not available on this device; open it to access another peer".into()),
                None => address,
            };
            Self::rewritePathParameter(&mut call, "path", &path);
        }
        call.parameters.retain(|p| p.name != "node_id" && !FILE_ACCESS_HINTS.contains(&p.name.as_str()));
        let mut remoteTarget: Option<(String, String, String)> = None;
        let mut localPathSeen = false;
        let mut directory = None;
        for name in path_parameters {
            let parameter = parameterValue(&call, name);
            if parameter.trim().is_empty() { continue; }
            let (prefix, raw) = split_resource(&parameter)?;
            let relative = !absolute_resource(raw);
            if relative && directory.is_none() {
                directory = Some(self.directory()?.ok_or("Relative file paths require a current file directory")?);
            }
            let base = directory.as_deref().filter(|_| relative);
            let binding = base.and_then(VfsPath::splitNodePath);
            let base_path = binding.map(|(_, path)| path).or(base);
            let owner = selector.or(prefix).or(binding.map(|(node, _)| node));
            if let Some(owner) = owner {
                if snapshot.is_none() {
                    *snapshot = Some(self.gateway.routeState().map_err(|error| format!("[routing_unavailable] {error}"))?);
                }
                let state = snapshot.as_ref().expect("route snapshot acquired");
                let target = execution_node(state, owner, "file")?;
                for other in [prefix, binding.map(|(node, _)| node)].into_iter().flatten() {
                    if other != owner && execution_node(state, other, "file")? != target {
                        return Err("[node_conflict] node_id, path and workspace refer to different devices".into());
                    }
                }
                if target != state.currentNodeId {
                    if localPathSeen || remoteTarget.as_ref().is_some_and(|(id, _, _)| id != target) {
                        return Err(CROSS_NODE_TRANSFER_MESSAGE.into());
                    }
                    let path = peer_resource(raw, base_path, binding.is_some())?;
                    let echo = match (prefix, relative) {
                        (Some(_), false) => parameter.clone(),
                        _ => format!("{target}:{path}"),
                    };
                    remoteTarget.get_or_insert_with(|| (
                        target.to_owned(), echo, prefix.unwrap_or(target).to_owned(),
                    ));
                    Self::rewritePathParameter(&mut call, name, &path);
                    continue;
                }
            }
            if remoteTarget.is_some() { return Err(CROSS_NODE_TRANSFER_MESSAGE.into()); }
            let resolved = self.filesystem.resolveResourcePath(base_path, raw)
                .map_err(|error| format!("[invalid_path] {error}"))?;
            localPathSeen = true;
            Self::rewritePathParameter(&mut call, name, &resolved);
        }
        match remoteTarget {
            None => Ok(PreparedFileToolCall::Local(call)),
            Some((nodeId, typedPath, nodePrefix)) => Ok(PreparedFileToolCall::Remote {
                call,
                nodeId,
                typedPath,
                nodePrefix,
            }),
        }
    }

    /// Replaces one declared path parameter after resolving its execution device.
    #[allow(non_snake_case)]
    fn rewritePathParameter(call: &mut AITool, name: &str, value: &str) {
        if let Some(parameter) = call
            .parameters
            .iter_mut()
            .find(|parameter| parameter.name == name)
        {
            parameter.value = value.to_string();
        }
    }

    /// Runs the same tool on its selected device under that device's own policies.
    #[allow(non_snake_case)]
    pub(crate) async fn dispatchRemote(
        &self,
        call: AITool,
        nodeId: String,
        typedPath: &str,
        nodePrefix: &str,
    ) -> ToolResult {
        let request = match buildRemoteFileToolRequest(&call, &nodeId) {
            Ok(request) => request,
            Err(error) => return toolError(&call, error),
        };
        let mut reply = self.gateway.dispatchRemoteTool(request).await;
        let output = match &mut reply.data {
            operit_plugin_sdk::javascript::JsToolCallResultData::Value(value) =>
                value.as_object_mut().and_then(|map| map.remove(crate::ToolExecutionManager::MOSS_OUTPUT_RECEIPT)),
            _ => None,
        };
        let mut result = remoteReplyToToolResult(&call, reply, typedPath, nodePrefix);
        if let Some(error) = result.error.as_mut() {
            if parameterValue(&call, "result_format") == "page" {
                *error = format!("{error} (node_id={nodeId})");
            }
            return result;
        }
        use operit_plugin_sdk::js_sdk::tool_types::BuiltinToolName;
        use crate::tools::ToolResultDataClasses::ToolResultData;
        if BuiltinToolName::from_name(&call.name).is_some_and(|name| !name.accepts_runtime_result(&result.result)) {
            return toolError(&call, format!("[invalid_peer_result] node_id={nodeId} returned an incompatible file result"));
        }
        if let ToolResultData::PresentedResultData(view) = &mut result.result {
            if let ToolResultData::JsonResultData(data) = view.model.as_mut() {
                if let Some(object) = data.value.as_object_mut() {
                    if object.get("nodeId").is_some_and(|id| !id.is_null() && id.as_str() != Some(nodeId.as_str())) {
                        return toolError(&call, format!("[invalid_peer_result] Reply belongs to another node, expected {nodeId}"));
                    }
                    object.insert("nodeId".into(), nodeId.clone().into());
                }
            }
        }
        if let (Some(field), Some(value)) = (crate::ToolExecutionManager::output_field(&call.name), output) {
            if let Ok(receipt) = serde_json::from_value(value) {
                ToolExecutionManager::record_output(&nodeId, &parameterValue(&call, field), receipt);
            }
        }
        result
    }
}

/// A shared workspace or output binding has the same VFS address on the peer.
/// A caller's private native directory must never become a directory on another machine.
fn peer_resource(path: &str, base: Option<&str>, bound_to_peer: bool) -> Result<String, String> {
    if let Some(base) = base {
        let shared = VfsPath::workspaceFolderSharing(base) == Some(true)
            || VfsPath::relativePath(operit_util::RuntimeStorageLayout::VFS_OUTPUT_ROOT, base)?
                .is_some_and(|relative| !relative.is_empty());
        if !bound_to_peer && !shared {
            return Err("[directory_node_mismatch] Use an absolute target path or a workspace bound to that node".into());
        }
    }
    VfsPath::resolveFileToolPath(base, path).map_err(|error| format!("[invalid_path] {error}"))
}

/// A native address belongs to its selected Host. Stable VFS paths must also
/// match before the router substitutes the original node-qualified spelling.
pub(crate) fn matches_peer_path(requested: &str, actual: &str) -> bool {
    if !actual.starts_with('/') || actual.contains('\0') { return false; }
    if requested.starts_with("/operitapp/") || requested.starts_with("/virtual/") {
        return VfsPath::canonicalizeVfsPath(requested).is_ok_and(|path| path == actual);
    }
    true
}

/// The sender and the node-local receipt store must agree on what was confirmed.
pub(crate) fn expected_operation(tool: &AITool) -> Result<(&'static str, &'static str), String> {
    Ok(match tool.name.as_str() {
        "write_file" if parameterValue(tool, "append").eq_ignore_ascii_case("true") => ("append", "path"),
        "write_file" => ("write", "path"),
        "write_file_binary" => ("write_binary", "path"),
        "create_file" => ("create", "path"),
        "apply_file" if parameterValue(tool, "type").trim().eq_ignore_ascii_case("create") => ("create", "path"),
        "edit_file" | "apply_file" => ("edit", "path"),
        "delete_file" => ("delete", "path"),
        "make_directory" => ("mkdir", "path"),
        "move_file" => ("move", "source"),
        "copy_file" => ("copy", "source"),
        "zip_files" => ("zip", "source"),
        "unzip_files" => ("unzip", "source"),
        "download_file" => ("download", "destination"),
        "open_file" => ("open", "path"),
        "share_file" => ("share", "path"),
        _ => return Err("[invalid_key] Expected a file mutation".into()),
    })
}

/// Reads one named path argument without interpreting its contents.
fn parameterValue(tool: &AITool, name: &str) -> String {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.clone())
        .unwrap_or_default()
}

/// Reports routing failures before any local or remote side effect occurs.
fn toolError(tool: &AITool, error: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: false,
        result: stringResultData(""),
        error: Some(error),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::runtime_support::RuntimeCoreNodeStatus;
    use crate::ToolExecutionManager::{ToolParameter, ToolRuntimeContext};
    use operit_plugin_sdk::javascript::{JsExecutionCompletion, JsToolCallRequest, JsToolCallResult};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Gateway(AtomicUsize);

    impl RemoteFileGateway for Gateway {
        fn routeState(&self) -> Result<RuntimeCoreNodeRouteState, String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(RuntimeCoreNodeRouteState {
                currentNodeId: "core-local".into(),
                nodes: [("core-local","local"), ("core-peer","desk"), ("core-server","server")]
                    .into_iter().map(|(id, alias)| RuntimeCoreNodeStatus {
                        nodeId: id.into(), displayName: alias.into(), userName: String::new(),
                        platform: String::new(), model: String::new(), reachable: true, canExecute: true,
                        relayHops: None, relayPath: None,
                    }).collect(),
            })
        }

        fn dispatchRemoteTool(&self, _: JsToolCallRequest) -> JsExecutionCompletion<JsToolCallResult> {
            panic!("preparation must not dispatch a tool")
        }
    }

    fn fixture() -> (FileToolRouting, Arc<Gateway>) {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"), root.join("workspaces"),
        ));
        let files = VisualFileSystem::fromStorage(
            Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()), storage.clone(),
        ).unwrap();
        let gateway = Arc::new(Gateway::default());
        (FileToolRouting::new(files, storage, gateway.clone()), gateway)
    }

    fn request(name: &str, params: &[(&str, &str)]) -> AITool {
        AITool { name: name.into(), parameters: params.iter().map(|(name, value)| ToolParameter {
            name: (*name).into(), value: (*value).into(),
        }).collect() }
    }

    #[test]
    fn owner_is_selected_before_interpreting_the_native_path() {
        let (routing, gateway) = fixture();
        for raw in ["/home/demo/report.txt", "/data/local/tmp/doc", r"C:\Users\demo\a.md"] {
            let qualified = format!("desk:{raw}");
            for tool in [
                request("read_file", &[("node_id","desk"), ("path",raw), ("limit","10")]),
                request("read_file", &[("path",&qualified), ("limit","10")]),
            ] {
                let PreparedFileToolCall::Remote { nodeId, call, typedPath, .. } =
                    routing.prepare(&tool, &["path"]).unwrap() else { panic!() };
                assert_eq!(nodeId, "core-peer");
                assert_eq!(parameterValue(&call, "path"), raw);
                assert_eq!(parameterValue(&call, "limit"), "10");
                assert!(call.parameters.iter().all(|p| p.name != "node_id"));
                assert_eq!(VfsPath::splitNodePath(&typedPath).unwrap().1, raw);
            }
        }
        assert_eq!(gateway.0.load(Ordering::Relaxed), 6);
    }

    #[test]
    fn separately_prepared_transfer_ends_share_a_snapshot_and_keep_native_paths() {
        let (routing, gateway) = fixture();
        let pair = request("move_file", &[("source", "desk:/home/file"), ("destination", r"server:D:\docs\file")]);
        let mut snapshot = None;
        for (field, owner, path) in [
            ("source", "core-peer", "/home/file"), ("destination", "core-server", r"D:\docs\file"),
        ] {
            let prepared = routing.prepare_with_snapshot(&pair, &[field], &mut snapshot).unwrap();
            let PreparedFileToolCall::Remote { nodeId, call, .. } = prepared else { panic!() };
            assert_eq!(nodeId, owner);
            assert_eq!(parameterValue(&call, field), path);
        }
        assert_eq!(gateway.0.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn pair_uses_one_snapshot_and_never_mixes_devices_or_forwards_nested_addresses() {
        let (routing, gateway) = fixture();
        let pair = |dest: &str| request("copy_file", &[("source","desk:/home/input"), ("destination", dest)]);
        let names = &["source", "destination"];
        assert!(matches!(routing.prepare(&pair("core-peer:/home/out"), names), Ok(PreparedFileToolCall::Remote { .. })));
        assert_eq!(gateway.0.load(Ordering::Relaxed), 1);
        for dest in ["/operitapp/outputs/id/output", "server:/home/output", "desk:server:/home/output"] {
            assert!(routing.prepare(&pair(dest), names).is_err());
        }
        let conflict = request("write_file", &[("node_id","desk"),("path","server:/tmp/doc")]);
        assert!(routing.prepare(&conflict, &["path"]).unwrap_err().contains("node_conflict"));
    }

    #[tokio::test]
    async fn relative_operations_keep_the_workspace_owner_without_borrowing_a_private_root() {
        let (routing, _) = fixture();
        let context = |path: &str| ToolRuntimeContext {
            callerName: None, callerChatId: None, callerParticipantId: None, extensionOwner:"owner".into(),
            workspacePath:Some(path.into()), workspaceFolders:vec![path.into()], executionData:Default::default(),
        };
        let call = request("list_files", &[("path","./src")]);
        assert!(routing.prepare(&call, &["path"]).is_err());
        for (root, expected) in [
            ("desk://virtual/local/repo","/virtual/local/repo/src"),
            ("/operitapp/workspaces/demo","/operitapp/workspaces/demo/src"),
            ("/operitapp/outputs/chat","/operitapp/outputs/chat/src"),
        ] {
            let call = request("list_files", &[("node_id","core-peer"),("path","src")]);
            let routed = ToolExecutionManager::scopeToolRuntimeContext(context(root), async {
                routing.prepare(&call, &["path"])
            }).await.unwrap();
            let PreparedFileToolCall::Remote { nodeId, call, .. } = routed else { panic!() };
            assert_eq!(nodeId, "core-peer");
            assert_eq!(parameterValue(&call, "path"), expected);
        }
        let call = request("list_files", &[("node_id","desk"),("path","src")]);
        let error = ToolExecutionManager::scopeToolRuntimeContext(context("/virtual/local/repo"), async {
            routing.prepare(&call, &["path"])
        }).await.unwrap_err();
        assert!(error.contains("directory_node_mismatch"));
    }
}
