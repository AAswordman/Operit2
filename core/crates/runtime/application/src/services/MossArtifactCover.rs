//! Results only sample an already materialized, exact delivery. No VFS routing
//! or network requests here. Full opens remain pinned to the original device.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{Cursor, Read};
use operit_util::ImageBitmapLimiter::ImageBitmapLimiter;

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const EXCERPT: usize = 24 * 1024;

fn permitted(host: &HostManager, local: &str, item: &Value) -> Result<(Arc<dyn RuntimeStorageHost>, String), String> {
    let storage = host.runtimeStorageHost.clone().ok_or("Missing output storage")?;
    let worker = item["worker"].as_str().ok_or("Missing worker")?;
    let path = item["path"].as_str().ok_or("Missing path")?;
    // The receiving node can have a different current chat directory. Only the
    // selected reply's persisted reference names the delivered output root.
    let relative = path.strip_prefix(VFS_OUTPUT_ROOT).and_then(|s| s.strip_prefix('/'))
        .filter(|s| valid_relative(s)).ok_or("Invalid delivery")?;
    let (folder, _) = relative.split_once('/').ok_or("Invalid delivery")?;
    let directory = format!("{VFS_OUTPUT_ROOT}/{folder}");
    if CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId != local
        || !valid_worker(worker) || item["artifactId"] != artifact_id(worker, path)
        || resolve(path, worker, &directory).as_deref() != Some(path)
        || item["mime"] != mime(path) || !item["version"].as_str().is_some_and(valid_version)
    {
        return Err("Invalid delivery".into());
    }
    let access = NetworkControlStore::withLocalNodeId(storage.clone(), local.into());
    if !access.withCurrentSpaceState(|space, state| {
        for node in [local, worker] {
            if !space.members.iter().any(|id| id == node)
                || !state.memberNodeIds.iter().any(|id| id == node)
                || state.disconnectedNodeIds.iter().any(|id| id == node)
                || !state.nodeHasCapability(node, "runtime.execute", None)?
            {
                return Ok::<_, String>(false);
            }
        }
        Ok(true)
    })?? {
        return Err("Delivery source unavailable".into());
    }
    let managed = VfsPath::managedStoragePath(path).ok_or("Unmanaged file")?;
    let root = ChatOutputStore::storagePath(&directory)?;
    let sync = FileSyncPolicy::load(storage.as_ref(), &root)?;
    let size = item["bytes"].as_u64().ok_or("Missing size")?;
    if size == 0 || size > MAX_BYTES.min(sync.maxFileBytes).min(sync.maxTotalBytes)
        || !sync.includes(storage.as_ref(), &root, &managed, false)?
        || !storage.exists(&managed).map_err(|e| e.to_string())?
        || WorkspaceFileSyncStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH).downloadPending(&managed)?
    {
        return Err("Not materialized".into());
    }
    Ok((storage, managed))
}

pub(super) fn verified(host: &HostManager, local: &str, item: &Value) -> Result<Vec<u8>, String> {
    let (storage, path) = permitted(host, local, item)?;
    let size = item["bytes"].as_u64().ok_or("Missing size")? as usize;
    let mut bytes = Vec::with_capacity(size);
    while bytes.len() < size {
        let n = CHUNK.min(size - bytes.len());
        let block = storage.readBytesRange(&path, bytes.len() as u64, n).map_err(|e| e.to_string())?;
        if block.is_empty() || block.len() > n { return Err("Incomplete delivery".into()); }
        bytes.extend(block);
    }
    if !storage.readBytesRange(&path, size as u64, 1).map_err(|e| e.to_string())?.is_empty()
        || item["version"] != format!("{:x}", Sha256::digest(&bytes)) {
        return Err("Different delivery".into());
    }
    Ok(bytes)
}

fn office_sample(data: &[u8], ext: &str) -> Option<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).ok()?;
    let path = match ext {
        "docx" => "word/document.xml",
        "pptx" => "ppt/slides/slide1.xml",
        "xlsx" => "xl/sharedStrings.xml",
        _ => return None,
    };
    let file = archive.by_name(path).ok()?;
    if file.size() > 1024 * 1024 { return None; }
    let mut xml = String::new();
    file.take(1024 * 1024).read_to_string(&mut xml).ok()?;
    let doc = roxmltree::Document::parse(&xml).ok()?;
    let mut sample = String::new();
    for node in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "t") {
        sample.extend(node.text()?.chars().take(256));
        sample.push('\n');
        if sample.len() >= 1600 { break; }
    }
    Some(sample)
}

pub(crate) async fn cover(host: HostManager, local: &str, item: &Value) -> Result<Value, String> {
    let path = item["path"].as_str().ok_or("Missing path")?;
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let is_bitmap = mime(path).starts_with("image/") && ext != "svg";
    let read = {
        let (host, local, item) = (host.clone(), local.to_owned(), item.clone());
        move || verified(&host, &local, &item)
    };
    let body = if is_bitmap {
        let image = ImageBitmapLimiter::read_thumbnail(read).await?;
        if image.len() > 1024 * 1024 { return Ok(Value::Null); }
        json!({"image": STANDARD.encode(image)})
    } else {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeTask("moss-result-cover", Box::new(move || {
                if sender.is_closed() { return; }
                let _ = sender.send(read().map(|bytes| {
                    if matches!(ext.as_str(), "docx" | "pptx" | "xlsx") {
                        return office_sample(&bytes, &ext).map(|sample| json!({"sample":sample}));
                    }
                    let end = bytes.len().min(EXCERPT);
                    Some(json!({"sample": String::from_utf8_lossy(&bytes[..end])}))
                }));
            })).map_err(|e| e.message)?;
        let Some(sample) = receiver.await.map_err(|e| e.to_string())?? else { return Ok(Value::Null) };
        sample
    };
    permitted(&host, local, item)?;
    Ok(json!({"nodeId":local, "version":item["version"], "preview":body}))
}
