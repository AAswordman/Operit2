//! Output references are minted on the node that holds the file. Neither
//! assistant prose nor a remote browser's tab identity grants file access.
use operit_host_api::{
    HostManager::HostManager, PortableFilePath::isPortableFileName, RuntimeStorageHost,
    RuntimeStorageLayout::{RUNTIME_SYNC_DIR_PATH, VFS_OUTPUT_ROOT},
};
use operit_model::{
    ChatMessage::ChatMessage,
    MessagePart::{MessagePart, MessagePartKind},
    MessagePartData::ToolCallArguments,
};
use operit_store::{
    ChatOutputStore::ChatOutputStore,
    CoreNodeIdentityStore::CoreNodeIdentityStore,
    FileSyncPolicy::{FileSyncPolicy, REFERENCE_SUFFIX, validateRelative},
    NetworkControlStore::NetworkControlStore,
    WorkspaceFileSyncStore::WorkspaceFileSyncStore,
    repository::ChatHistoryManager::MOSS_CHAT_ID,
};
use operit_tools::ToolExecutionManager::{MossFileReceipt, MOSS_OUTPUT_RECEIPT};
use operit_tools::tools::{
    MediaGenerationTool as media_tool,
    MossBrowserTool::{MOSS_BROWSER_TOOL_NAME, is_screenshot_markdown, screenshot_markdown},
    transfer::FileTransferTools::FS_TRANSFER_COMMIT_TOOL,
};
use operit_vfs::{FileChanges::FileChangeSubscription, VfsPath, VisualFileSystem::VisualFileSystem};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex, OnceLock, Weak, atomic::{AtomicBool, Ordering}},
};

const EXTENSION: &str = "host.moss.artifacts";
const CHUNK: usize = 256 * 1024;

#[path = "MossArtifactCover.rs"]
mod cover;
pub(super) use cover::cover;

fn mime(path: &str) -> &'static str {
    let path = Path::new(path);
    let extension = path.extension().and_then(|s| s.to_str()).map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("md" | "markdown") => "text/markdown",
        Some("html" | "htm") => "text/html",
        Some("svg") => "image/svg+xml",
        Some("bmp") => "image/bmp",
        Some("csv") => "text/csv",
        _ => super::ChatServiceCore::getMimeTypeFromPath(path),
    }
}

fn artifact_id(worker: &str, path: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{worker}\0{path}").as_bytes()))
}

// A routing label or a reserved URI scheme must never replace a node ID.
fn valid_worker(worker: &str) -> bool {
    worker.chars().count() <= 160
        && !worker.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, ':' | '/' | '\\'))
        && VfsPath::splitNodePath(&VfsPath::nodePath(worker, VFS_OUTPUT_ROOT))
            .is_some_and(|(node, _)| node == worker)
}

fn valid_relative(relative: &str) -> bool {
    validateRelative(relative).is_ok()
        && !relative.contains(['%', '#', '?'])
        && !relative.ends_with(REFERENCE_SUFFIX)
        && relative.split('/').all(|part| {
            isPortableFileName(part) && part.trim() == part && part != ".operit"
        })
}

/// Check the original spelling before any normalization. A node-qualified
/// address is only usable on that very node, never on a same-named replica.
fn resolve(raw: &str, worker: &str, directory: &str) -> Option<String> {
    if raw.len() > 2048 || raw.trim() != raw { return None; }
    let path = VfsPath::localPath(raw, Some(worker))?;
    let relative = if path.starts_with('/') {
        path.strip_prefix(directory)?.strip_prefix('/')?
    } else {
        path
    };
    if !valid_relative(relative) {
        return None;
    }
    let path = VfsPath::joinVfsPath(directory, relative).ok()?;
    (path.len() <= 1024).then_some(path)
}

fn valid_version(version: &str) -> bool {
    version.len() == 64 && version.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// FileApplyResultData contains a nested FileOperationData. For copy, move
/// and zip the operation's path is the *source*, so only use the destination
/// of the corresponding successful call for those operations.
fn operation_path<'a>(tool: &str, data: &'a Value) -> Option<&'a str> {
    let op = match data["__type"].as_str()? {
        "FileApplyResultData" => &data["operation"],
        "FileOperationData" => data,
        _ => return None,
    };
    if op["successful"] != true {
        return None;
    }
    match (tool, op["operation"].as_str()?) {
        ("write_file", "write" | "append")
        | ("write_file_binary", "write_binary")
        | ("create_file", "create")
        | ("edit_file", "edit")
        | ("apply_file", "create" | "edit")
        | ("download_file", "download") => op["path"].as_str(),
        _ => None,
    }
}

struct Output {
    path: String,
    transfer: Option<(u64, String)>,
}

fn receipt(
    part: &MessagePart,
    args: Option<&ToolCallArguments>,
    worker: &str,
    directory: &str,
) -> Option<Output> {
    let tool = part.toolName.as_deref()?;
    let local = |path: &str| resolve(path, worker, directory);
    let output = |path| Some(Output { path, transfer: None });
    if media_tool::NAMES.contains(&tool) {
        let data: Value = serde_json::from_str(&part.content).ok()?;
        let path = data["media"].as_str()?;
        if data["publishedWithAnswer"] != true || !media_tool::valid_path(path) {
            return None;
        }
        return output(local(path)?);
    }
    if tool == MOSS_BROWSER_TOOL_NAME {
        // The browser can be elsewhere. The delivering tool wrote the JPEG
        // into its own chat output store, including captures without a tab.
        let data: Value = serde_json::from_str(&part.content).ok()?;
        let path = data["screenshot"].as_str()?;
        if data["publishedWithAnswer"] != true
            || data["nodeId"].as_str()?.trim().is_empty()
            || !is_screenshot_markdown(&screenshot_markdown(path))
        {
            return None;
        }
        return output(local(path)?);
    }
    if let Some(args) = args {
        if args.values.contains_key("node_id") && args.string("node_id") != Some(worker) {
            return None;
        }
    }
    match tool {
        "browser_take_screenshot" => {
            let path = local(args?.string("filename")?)?;
            if path != part.content { return None; }
            output(path)
        }
        "copy_file" | "move_file" | "zip_files" => {
            output(local(args?.string("destination")?)?)
        }
        "write_file" | "write_file_binary" | "create_file" | "edit_file" | "apply_file"
        | "download_file" => {
            let key = if tool == "download_file" { "destination" } else { "path" };
            let requested = match args {
                Some(args) => Some(local(args.string(key)?)?),
                None => None,
            };
            // Text-only renderers identify a destination via the paired call.
            // Structured receipts must agree with it even when both are present.
            let confirmed = if let Some(raw) = part.attributes.get("result_data") {
                let data: Value = serde_json::from_str(raw).ok()?;
                local(operation_path(tool, &data)?)?
            } else if let Some(model) = part.attributes.get("model_content")
                .filter(|_| tool == "write_file")
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            {
                if !matches!(model["operation"].as_str(), Some("write" | "append"))
                    || !model["writtenBytes"].is_u64()
                {
                    return None;
                }
                local(model["path"].as_str()?)?
            } else {
                return output(requested?);
            };
            if requested.is_some_and(|path| path != confirmed) { return None; }
            output(confirmed)
        }
        FS_TRANSFER_COMMIT_TOOL => {
            let commit: Value = serde_json::from_str(&part.content).ok()?;
            let hash = commit["sha256"].as_str()?;
            if !valid_version(hash) { return None; }
            Some(Output {
                path: local(commit["path"].as_str()?)?,
                transfer: Some((commit["size"].as_u64()?, hash.to_owned())),
            })
        }
        _ => None,
    }
}

/// Hash managed bytes in bounded reads. The storage host rejects links in
/// every component and rechecks the path when opening each range.
fn version(
    storage: &dyn RuntimeStorageHost,
    path: &str,
    size: u64,
    modified: i64,
) -> Result<String, String> {
    let mut digest = Sha256::new();
    let mut offset = 0u64;
    while offset < size {
        let length = (size - offset).min(CHUNK as u64) as usize;
        let bytes = storage.readBytesRange(path, offset, length).map_err(|e| e.to_string())?;
        if bytes.is_empty() || bytes.len() > length {
            return Err("Moss output size changed during delivery".into());
        }
        offset += bytes.len() as u64;
        digest.update(bytes);
    }
    if !storage.readBytesRange(path, size, 1).map_err(|e| e.to_string())?.is_empty()
        || storage.modifiedAt(path).map_err(|e| e.to_string())? != modified
    {
        return Err("Moss output changed during delivery".into());
    }
    Ok(format!("{:x}", digest.finalize()))
}

// Share the digest of a large, repeated receipt only within its storage
// identity. No file body, tool arguments or approval are kept here. The
// permission, policy, containment and stat checks run before every lookup.
struct DigestEntry {
    storage: Weak<dyn RuntimeStorageHost>,
    key: [u8; 32],
    changed: Arc<AtomicBool>,
    _changes: FileChangeSubscription,
    digest: OnceLock<Result<String, String>>,
}

static DIGESTS: Mutex<VecDeque<Arc<DigestEntry>>> = Mutex::new(VecDeque::new());

fn large_version(
    storage: &Arc<dyn RuntimeStorageHost>,
    vfs: &VisualFileSystem,
    path: &str,
    managed: &str,
    id: &str,
    call: &str,
    size: u64,
    modified: i64,
) -> Result<String, String> {
    let files = WorkspaceFileSyncStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH);
    let incoming = files.materializedFilesRevisionFlow();
    let revision = (files.discoveryRevision(), incoming.value());
    let mut key = Sha256::new();
    key.update(id.as_bytes());
    key.update(size.to_be_bytes());
    key.update(modified.to_be_bytes());
    key.update(revision.0.to_be_bytes());
    key.update(revision.1.to_be_bytes());
    key.update(call.as_bytes());
    let key: [u8; 32] = key.finalize().into();
    let owner = Arc::downgrade(storage);
    let entry = {
        let mut entries = DIGESTS.lock().map_err(|_| "Moss output digest lock unavailable")?;
        entries.retain(|e| e.storage.strong_count() != 0 && !e.changed.load(Ordering::Acquire));
        if let Some(current) = entries.iter().find(|e| e.key == key && e.storage.ptr_eq(&owner)) {
            current.clone()
        } else {
            let changed = Arc::new(AtomicBool::new(false));
            let flag = changed.clone();
            // VFS replacements invalidate even a same-size, same-timestamp write.
            let changes = vfs.watchChanges(path, Arc::new(move || flag.store(true, Ordering::Release)))?;
            let entry = Arc::new(DigestEntry {
                storage: owner, key, changed, _changes: changes, digest: OnceLock::new(),
            });
            // Same bound as the worker's recent output list.
            if entries.len() == 24 { entries.pop_front(); }
            entries.push_back(entry.clone());
            entry
        }
    };
    let digest = entry.digest.get_or_init(|| version(storage.as_ref(), managed, size, modified));
    if digest.is_err() { entry.changed.store(true, Ordering::Release); }
    let hash = digest.as_ref().map_err(Clone::clone)?.clone();
    if entry.changed.load(Ordering::Acquire)
        || storage.modifiedAt(managed).map_err(|e| e.to_string())? != modified
    {
        return Err("Moss output changed during delivery".into());
    }
    Ok(hash)
}

fn complete(part: &MessagePart) -> bool {
    part.kind == MessagePartKind::ToolResult
        && !part.incomplete
        && !part.attributes.contains_key("moss_excerpt")
        && !part.attributes.contains_key("moss_pending_approval")
        && part.attributes.get("status").is_some_and(|s| s == "success")
        && matches!(part.toolName.as_deref(), Some(
            "write_file" | "write_file_binary" | "create_file" | "edit_file" | "apply_file"
            | "download_file" | "copy_file" | "move_file" | "zip_files"
            | "browser_take_screenshot" | MOSS_BROWSER_TOOL_NAME | FS_TRANSFER_COMMIT_TOOL
            | media_tool::IMAGE | media_tool::VIDEO | media_tool::PREVIEW
        ))
}

struct Writer {
    storage: Arc<dyn RuntimeStorageHost>,
    worker: String,
    directory: String,
}

fn writer(host: &HostManager) -> Result<Option<Writer>, String> {
    let storage = host.runtimeStorageHost.clone().ok_or("Missing Moss output storage")?;
    let worker = CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId;
    let policy = NetworkControlStore::withLocalNodeId(storage.clone(), worker.clone());
    if !valid_worker(&worker) || !policy.withCurrentSpaceState(|space, state| {
        if !space.members.contains(&worker) || !state.memberNodeIds.contains(&worker)
            || state.disconnectedNodeIds.contains(&worker)
        {
            return Ok(false);
        }
        state.nodeHasCapability(&worker, "runtime.execute", None)
    })?? {
        return Err("Execution permission is no longer available on this device.".into());
    }
    let Some(directory) = ChatOutputStore::new(storage.clone()).directory(MOSS_CHAT_ID)? else {
        return Ok(None);
    };
    Ok(Some(Writer { storage, worker, directory }))
}

/// Mint on the device that actually committed the operation, before transport.
pub(crate) fn file_receipt(host: &HostManager, path: &str) -> Result<Option<MossFileReceipt>, String> {
    let Some(owner) = writer(host)? else { return Ok(None) };
    if resolve(path, &owner.worker, &owner.directory).as_deref() != Some(path) {
        return Ok(None);
    }
    let output = Output { path: path.into(), transfer: None };
    Ok(materialize(host, owner, vec![(output, None)])?.pop())
}

fn descriptor(file: MossFileReceipt) -> Value {
    let name = file.path.rsplit('/').next().expect("validated output path");
    json!({
        "artifactId":artifact_id(&file.worker, &file.path), "path":file.path, "name":name,
        "worker":file.worker, "version":file.version, "bytes":file.bytes, "mime":mime(&file.path),
    })
}

/// Native routing already bound this receipt to the exact destination and node.
/// Check the chat binding as well, including when saving an interrupted step.
pub(super) fn delivered(part: &MessagePart, directory: &str) -> Option<Value> {
    if !complete(part) { return None; }
    operit_tools::ToolExecutionManager::output_field(part.toolName.as_deref()?)?;
    let file: MossFileReceipt = serde_json::from_str(part.attributes.get(MOSS_OUTPUT_RECEIPT)?).ok()?;
    if !valid_worker(&file.worker) || !valid_version(&file.version) || file.bytes > i64::MAX as u64
        || resolve(&file.path, &file.worker, directory).as_deref() != Some(file.path.as_str())
    { return None; }
    Some(descriptor(file))
}

/// Called on the executor with the canonical tool exchange, before any
/// summary projection. An empty delivery does not authorize prose scanning.
pub(crate) fn collect(host: &HostManager, parts: &[MessagePart]) -> Result<Vec<Value>, String> {
    if !parts.iter().any(complete) { return Ok(Vec::new()); }
    let Some(owner) = writer(host)? else { return Ok(Vec::new()) };
    let mut items = Vec::<Value>::new();
    let mut calls = HashMap::new();
    let mut positions = HashMap::new();
    let mut outputs = Vec::new();
    for part in parts {
        if part.kind == MessagePartKind::ToolCall {
            if let Some(id) = part.toolCallId.as_deref() {
                // An ambiguous call ID cannot attest to either destination.
                calls.entry(id).and_modify(|pending| *pending = None).or_insert(Some(part));
            }
            continue;
        }
        if part.kind != MessagePartKind::ToolResult {
            continue;
        }
        let call = match part.toolCallId.as_deref().and_then(|id| calls.remove(id)) {
            Some(None) => continue,
            Some(Some(call)) => Some(call),
            None => None,
        };
        if !complete(part) || call.is_some_and(|call| {
            !call.isValidatedToolCall() || call.toolName != part.toolName
        }) {
            continue;
        }
        if part.attributes.contains_key(MOSS_OUTPUT_RECEIPT) {
            if let Some(item) = delivered(part, &owner.directory) {
                items.retain(|old| old["artifactId"] != item["artifactId"]);
                items.push(item);
            }
            continue;
        }
        let args = call.and_then(|call| call.arguments.as_ref());
        if let Some(output) = receipt(part, args, &owner.worker, &owner.directory) {
            if part.toolName.as_deref().is_some_and(|name| media_tool::NAMES.contains(&name)) {
                let data: Value = serde_json::from_str(&part.content).map_err(|e| e.to_string())?;
                if let (Some(hash), Some(size)) = (data["localVersion"].as_str(), data["localBytes"].as_u64()) {
                    if valid_version(hash) && size <= 64 * 1024 * 1024 {
                        let mut item = descriptor(MossFileReceipt {
                            path: output.path, version: hash.into(), bytes: size, worker: owner.worker.clone(),
                        });
                        item["localOnly"] = json!(true);
                        items.push(item);
                    }
                    continue;
                }
            }
            // Hash a path just once, against its final successful mutation.
            let receipt_id = part.toolCallId.as_deref().filter(|id| !id.is_empty());
            if let Some(&index) = positions.get(&output.path) {
                outputs[index] = (output, receipt_id);
            } else {
                positions.insert(output.path.clone(), outputs.len());
                outputs.push((output, receipt_id));
            }
        }
    }
    if !outputs.is_empty() {
        items.extend(materialize(host, owner, outputs)?.into_iter().map(descriptor));
    }
    Ok(items)
}

fn materialize(
    host: &HostManager, owner: Writer, outputs: Vec<(Output, Option<&str>)>,
) -> Result<Vec<MossFileReceipt>, String> {
    let Writer { storage, worker, directory } = owner;
    let root = ChatOutputStore::storagePath(&directory)?;
    let vfs = host.vfs()?;
    let sync = FileSyncPolicy::load(storage.as_ref(), &root)?;
    let mut remaining = sync.maxTotalBytes;
    let mut items = Vec::new();
    for (Output { path, transfer }, receipt_id) in outputs {
        let managed = VfsPath::managedStoragePath(&path).ok_or("Unmanaged Moss output")?;
        if !vfs.isWithin(&directory, &path)?
            || !sync.includes(storage.as_ref(), &root, &managed, false)?
            || !storage.exists(&managed).map_err(|e| e.to_string())?
        {
            continue;
        }
        vfs.validatePath(&path, "path")?;
        let modified = storage.modifiedAt(&managed).map_err(|e| e.to_string())?;
        let info = vfs.fileExists(&path)?;
        let Ok(size) = u64::try_from(info.size) else { continue };
        if !info.exists || info.isDirectory || size > sync.maxFileBytes || size > remaining {
            continue;
        }
        remaining -= size;
        let id = artifact_id(&worker, &path);
        let hash = match receipt_id {
            Some(call) if size > CHUNK as u64 => large_version(
                &storage, &vfs, &path, &managed, &id, call, size, modified,
            )?,
            _ => version(storage.as_ref(), &managed, size, modified)?,
        };
        if transfer.is_some_and(|(expected, sha)| expected != size || sha != hash) {
            return Err("Moss output no longer matches its transfer receipt".into());
        }
        items.push(MossFileReceipt { worker: worker.clone(), path, bytes: size, version: hash });
    }
    Ok(items)
}

/// Attach already collected worker references without reading their paths
/// on the coordinator, invoking a tool, or opening a system share sheet.
pub(crate) fn attach(message: &mut ChatMessage, items: &[Value]) {
    let mut seen = HashSet::new();
    let mut accepted = Vec::new();
    for item in items {
        let (Some(worker), Some(path), Some(name), Some(id), Some(hash), Some(size)) = (
            item["worker"].as_str(), item["path"].as_str(), item["name"].as_str(),
            item["artifactId"].as_str(), item["version"].as_str(), item["bytes"].as_u64(),
        ) else { continue };
        let Some(relative) = path.strip_prefix(VFS_OUTPUT_ROOT).and_then(|p| p.strip_prefix('/')) else {
            continue;
        };
        if !valid_worker(worker) || size > i64::MAX as u64
            || path.len() > 1024 || !valid_relative(relative) || !relative.contains('/')
            || path.rsplit('/').next() != Some(name) || id != artifact_id(worker, path)
            || !valid_version(hash) || item["mime"] != mime(path)
            || !seen.insert((worker, path, hash))
        {
            continue;
        }
        let mut saved = json!({
            "artifactId": id, "path": path, "name": name, "worker": worker,
            "version": hash, "bytes": size, "mime": mime(path),
        });
        if item["localOnly"] == true { saved["localOnly"] = json!(true); }
        accepted.push(saved);
    }
    message.pluginExtensions.insert(EXTENSION.into(), json!({"items":accepted}));
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use std::path::PathBuf;

    const DIRECTORY: &str = "/operitapp/outputs/moss-fixture";

    struct Node {
        root: PathBuf,
        host: HostManager,
    }

    impl Node {
        fn new(worker: &str, authorized: bool) -> Self {
            crate::data::preferences::PreferenceSpaceMerge::installTestHostSecrets();
            let root = std::env::temp_dir().join(format!("moss-artifacts-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            let storage = Arc::new(NativeRuntimeStorageHost::new(
                root.join("runtime"), root.join("workspaces"),
            ));
            CoreNodeIdentityStore::new(storage.clone()).writeNodeId(worker.into()).unwrap();
            if authorized {
                NetworkControlStore::new(storage.clone()).unwrap().initializeCurrentSpace().unwrap();
            }
            let outputs = ChatOutputStore::new(storage.clone());
            outputs.bind(MOSS_CHAT_ID, 1, Some(DIRECTORY)).unwrap();
            outputs.prepare(MOSS_CHAT_ID).unwrap();
            let host = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
                .withRuntimeStorageHost(storage);
            Self { root, host }
        }

        fn write(&self, name: &str, bytes: &[u8]) {
            self.host.vfs().unwrap().writeFileBytes(&format!("{DIRECTORY}/{name}"), bytes).unwrap();
        }
    }

    impl Drop for Node {
        fn drop(&mut self) {
            assert_eq!(self.root.parent().unwrap(), std::env::temp_dir());
            assert!(self.root.file_name().unwrap().to_string_lossy().starts_with("moss-artifacts-"));
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    fn write_pair(id: &str, tool: &str, key: &str, path: &str) -> [MessagePart; 2] {
        [
            MessagePart::toolCall(
                format!("call-{id}"), 0, id.into(), tool.into(), [(key.into(), path.into())].into(),
            ),
            MessagePart::toolResult(
                format!("receipt-{id}"), 1, Some(id.into()), tool.into(), "success".into(), "OK".into(),
            ),
        ]
    }

    #[test]
    fn preview_rejects_other_viewers_and_same_size_replacements() {
        let node = Node::new("preview", true);
        let path = format!("{DIRECTORY}/report.html");
        node.write("report.html", b"one");
        let item = descriptor(file_receipt(&node.host, &path).unwrap().unwrap());
        assert_eq!(cover::verified(&node.host, "preview", &item).unwrap(), b"one");
        let outputs = ChatOutputStore::new(node.host.runtimeStorageHost.clone().unwrap());
        let other = "/operitapp/outputs/other";
        outputs.prepareDirectory(other).unwrap();
        let path = format!("{other}/report.html");
        node.host.vfs().unwrap().writeFileBytes(&path, b"one").unwrap();
        let mut previous = item.clone();
        previous["artifactId"] = json!(artifact_id("preview", &path));
        previous["path"] = json!(path);
        assert_eq!(cover::verified(&node.host, "preview", &previous).unwrap(), b"one");
        assert!(cover::verified(&node.host, "other", &item).is_err());
        node.write("report.html", b"two");
        assert!(cover::verified(&node.host, "preview", &item).is_err());
    }

    #[test]
    fn peer_file_is_anchored_to_the_writer_even_if_local_bytes_disagree() {
        let source = Node::new("writer", true);
        let reader = Node::new("phone", true);
        source.write("report.html", b"verified");
        reader.write("report.html", b"unrelated replica");
        let path = format!("{DIRECTORY}/report.html");
        let file = file_receipt(&source.host, &path).unwrap().unwrap();
        assert_eq!(file.bytes, 8);
        let mut pair = write_pair("copy", "copy_file", "destination", &format!("writer:{path}"));
        pair[1].attributes.insert(MOSS_OUTPUT_RECEIPT.into(), json!(file).to_string());
        let items = collect(&reader.host, &pair).unwrap();
        assert_eq!(items, vec![descriptor(file.clone())]);
        let mut other = file;
        other.path = "/operitapp/outputs/another-chat/report.html".into();
        pair[1].attributes.insert(MOSS_OUTPUT_RECEIPT.into(), json!(other).to_string());
        assert!(collect(&reader.host, &pair).unwrap().is_empty());
        pair[1].attributes.insert(MOSS_OUTPUT_RECEIPT.into(), "invalid".into());
        assert!(collect(&reader.host, &pair).unwrap().is_empty());
        assert!(file_receipt(&source.host, "/root/report.html").unwrap().is_none());
    }

    #[test]
    fn device_returns_keep_all_outputs_and_never_rehash_on_the_coordinator() {
        let a = Node::new("node-a", true);
        let b = Node::new("node-b", true);
        a.write("report.md", b"abc");
        a.write("chart.html", b"<p>Chart</p>");
        b.write("report.md", b"def");
        let mut parts = write_pair("write", "write_file", "path", "report.md").to_vec();
        parts.extend(write_pair("copy", "copy_file", "destination", &format!("{DIRECTORY}/chart.html")));
        parts.extend(write_pair("repeat", "edit_file", "path", "report.md"));
        parts.push(MessagePart::markdown("reply".into(), 6, "report.md".into()));
        let mut items = collect(&a.host, &parts).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["mime"], "text/markdown");
        assert_eq!(items[0]["bytes"], 3);
        assert_eq!(items[0]["version"], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(items[1]["mime"], "text/html");
        items.extend(collect(&b.host, &parts[..2]).unwrap());
        assert_eq!(items[2]["worker"], "node-b");
        assert_ne!(items[0]["artifactId"], items[2]["artifactId"]);

        let mut summary = ChatMessage::new("ai".into());
        summary.pluginExtensions.insert("host.moss.schedule".into(), json!({"worker":"coordinator"}));
        let mut returns = items.clone();
        returns.push(items[0].clone());
        returns.push(json!({"path":"/private/a"}));
        for (field, value) in [
            ("worker", "bogus-device"),
            ("artifactId", "fake-id"),
            ("mime", "text/html"),
        ] {
            let mut forged = items[0].clone();
            forged[field] = json!(value);
            returns.insert(0, forged);
        }
        let mut redirected = items[0].clone();
        redirected["path"] = json!(format!("{DIRECTORY}/other.md"));
        redirected["name"] = json!("other.md");
        returns.insert(0, redirected);
        attach(&mut summary, &returns);
        assert_eq!(summary.pluginExtensions[EXTENSION], json!({"items":items}));
        assert_eq!(summary.pluginExtensions["host.moss.schedule"]["worker"], "coordinator");
        assert!(summary.displayText().is_empty());
        attach(&mut summary, &[]);
        assert_eq!(summary.pluginExtensions[EXTENSION], json!({"items":[]}));
    }

    #[test]
    fn same_name_rewrite_keeps_identity_but_changes_version_even_at_equal_length() {
        let node = Node::new("desktop", true);
        let pair = write_pair("save", "write_file", "path", "报告 1.md");
        node.write("报告 1.md", b"before");
        let original = collect(&node.host, &pair).unwrap();
        node.write("报告 1.md", b"edited");
        let current = collect(&node.host, &pair).unwrap();
        assert_eq!(current[0]["artifactId"], original[0]["artifactId"]);
        assert_eq!(current[0]["bytes"], original[0]["bytes"]);
        assert_ne!(current[0]["version"], original[0]["version"]);
        assert_eq!(current, collect(&node.host, &pair).unwrap());
    }

    #[test]
    fn a_large_receipt_reuses_only_its_scoped_digest_and_vfs_replacement_invalidates_it() {
        let node = Node::new("desktop", true);
        let pair = write_pair("immutable-call", "write_file_binary", "path", "frame.png");
        let storage = node.host.runtimeStorageHost.as_ref().unwrap();
        let managed = VfsPath::managedStoragePath(&format!("{DIRECTORY}/frame.png")).unwrap();
        let latest = || {
            let owner = Arc::downgrade(storage);
            DIGESTS.lock().unwrap().iter().rev()
                .find(|entry| entry.storage.ptr_eq(&owner)).unwrap().clone()
        };

        let mut bytes = vec![12; CHUNK + 13];
        node.write("frame.png", &bytes);
        let stamp = storage.modifiedAt(&managed).unwrap();
        let first = collect(&node.host, &pair).unwrap();
        let cached = latest();
        assert!(cached.digest.get().unwrap().is_ok());
        assert_eq!(collect(&node.host, &pair).unwrap(), first);
        assert!(Arc::ptr_eq(&cached, &latest()));

        bytes[CHUNK] = 13;
        node.write("frame.png", &bytes);
        storage.setModifiedAt(&managed, stamp).unwrap();
        assert!(cached.changed.load(Ordering::Acquire));
        let rewritten = collect(&node.host, &pair).unwrap();
        assert_ne!(first[0]["version"], rewritten[0]["version"]);
        assert_eq!(rewritten[0]["version"], format!("{:x}", Sha256::digest(&bytes)));

        let other = Node::new("desktop", true);
        bytes[CHUNK] = 14;
        other.write("frame.png", &bytes);
        other.host.runtimeStorageHost.as_ref().unwrap().setModifiedAt(&managed, stamp).unwrap();
        let independent = collect(&other.host, &pair).unwrap();
        assert_ne!(rewritten[0]["version"], independent[0]["version"]);
        node.write(".operit/sync.json", br#"{"version":1,"exclude":["frame.png"]}"#);
        assert!(collect(&node.host, &pair).unwrap().is_empty());
    }

    #[test]
    fn completed_transfers_match_the_exact_file_even_across_chunk_boundaries() {
        let node = Node::new("receiver", true);
        let mut bytes = vec![42; CHUNK + 1];
        node.write("received.bin", &bytes);
        let done = MessagePart::toolResult(
            "commit".into(), 0, None, FS_TRANSFER_COMMIT_TOOL.into(), "success".into(),
            json!({
                "path":format!("{DIRECTORY}/received.bin"), "size":bytes.len(),
                "sha256":format!("{:x}", Sha256::digest(&bytes)),
            }).to_string(),
        );
        let items = collect(&node.host, std::slice::from_ref(&done)).unwrap();
        assert_eq!(items[0]["bytes"], CHUNK + 1);
        bytes[CHUNK] = 43;
        node.write("received.bin", &bytes);
        assert!(collect(&node.host, &[done]).is_err());
    }

    #[test]
    fn avatar_preview_cannot_replace_the_current_asset_before_confirmation() {
        use crate::data::preferences::ModelConfigManager::ModelConfigManager;
        use crate::services::MossAvatar;
        let node = Node::new("avatar", true);
        let manager = ModelConfigManager::withStorage(node.host.runtimeStorageHost.clone().unwrap());
        let preview = MossAvatar::import(&manager, "idle", b"GIF89a-first".to_vec()).unwrap();
        let first = preview["pending"]["idle"].as_str().unwrap();
        assert!(preview["active"]["idle"].is_null());
        let next = MossAvatar::import(&manager, "idle", b"GIF89a-second".to_vec()).unwrap();
        let second = next["pending"]["idle"].as_str().unwrap();
        assert_ne!(first, second);
        assert!(MossAvatar::read(&manager, first).is_err());
        assert!(next["active"]["idle"].is_null());
        assert_eq!(MossAvatar::read(&manager, second).unwrap().bytes, b"GIF89a-second");
    }

    #[test]
    fn standalone_mutation_and_delivered_screenshot_use_the_writing_node() {
        let node = Node::new("writer", true);
        node.write("report.md", b"Report");
        let jpg = "moss-browser-0123456789abcdef0123456789abcdef.jpg";
        node.write(jpg, b"captured bytes");
        let mut done = MessagePart::toolResult(
            "done".into(), 0, None, "write_file".into(), "success".into(), "report.md".into(),
        );
        done.attributes.insert("result_data".into(), json!({
            "__type":"FileApplyResultData", "operation":{
                "operation":"write","path":format!("{DIRECTORY}/report.md"),"successful":true
            }
        }).to_string());
        let screenshot = MessagePart::toolResult(
            "shot".into(), 1, None, MOSS_BROWSER_TOOL_NAME.into(), "success".into(),
            json!({"screenshot":format!("{DIRECTORY}/{jpg}"),"nodeId":"remote-browser",
                   "publishedWithAnswer":true}).to_string(),
        );
        let items = collect(&node.host, &[done, screenshot]).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[1]["name"], jpg);
        assert_eq!(items[1]["mime"], "image/jpeg");
        assert_eq!(items[1]["worker"], "writer");
    }

    #[test]
    fn prose_reads_shares_failed_calls_and_cross_node_paths_never_mint_references() {
        let node = Node::new("desktop", true);
        node.write("kept.md", b"private");
        let path = format!("{DIRECTORY}/kept.md");
        let mut parts = vec![MessagePart::markdown("answer".into(), 0, path.clone())];
        for tool in ["read_file", "share_file", "open_file", "package_proxy", "terminal"] {
            parts.extend(write_pair(tool, tool, "path", &path));
        }
        let mut failed = write_pair("failed", "write_file", "path", &path);
        failed[1].attributes.insert("status".into(), "error".into());
        parts.extend(failed);
        let mut pending = write_pair("pending", "write_file", "path", &path);
        pending[1].attributes.insert("moss_pending_approval".into(), "true".into());
        parts.extend(pending);
        let [call, result] = write_pair("duplicate", "write_file", "path", &path);
        parts.extend([call.clone(), call, result]);
        let mut interrupted = write_pair("interrupted", "write_file", "path", &path);
        interrupted[0].incomplete = true;
        parts.extend(interrupted);
        let mut wrong_id = write_pair("other", "write_file", "path", &path);
        wrong_id[1].toolCallId = Some("unknown".into());
        parts.extend(wrong_id);
        let mut wrong_node = write_pair("remote", "write_file", "path", &path);
        wrong_node[0].arguments = Some(ToolCallArguments::from_provider(
            json!({"path":path,"node_id":"other"}),
        ).unwrap());
        parts.extend(wrong_node);
        for raw in [
            "other:/operitapp/outputs/moss-fixture/kept.md",
            "/operitapp/outputs/other-chat/kept.md",
            "/operitapp/outputs/moss-fixture/../moss-fixture/kept.md",
            "/operitapp/outputs/moss-fixture/%2e%2e/key",
            r"..\outside.md", ".operit/sync.json", "/operitapp/data/private",
        ] {
            assert!(resolve(raw, "desktop", DIRECTORY).is_none());
        }
        assert!(collect(&node.host, &parts).unwrap().is_empty());
        assert!(collect(&HostManager::new(), &parts[..1]).unwrap().is_empty());
    }

    #[test]
    fn revoked_execution_and_the_sync_budget_are_checked_before_content_reads() {
        let denied = Node::new("restricted", false);
        let pair = write_pair("ok", "write_file", "path", "small.md");
        assert!(collect(&denied.host, &pair).is_err());
        let node = Node::new("allowed", true);
        node.write(".operit/sync.json", br#"{"version":1,"maxFileBytes":4,"maxTotalBytes":6}"#);
        node.write("large.md", b"12345");
        node.write("small.md", b"abc");
        node.write("extra.md", b"1234");
        let mut parts = write_pair("large", "write_file", "path", "large.md").to_vec();
        parts.extend(pair);
        parts.extend(write_pair("extra", "write_file", "path", "extra.md"));
        let items = collect(&node.host, &parts).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "small.md");
    }
}
