//! Resolves message images and caches remote previews on the requesting device.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use operit_link::CoreBuffer;
use operit_util::ImagePoolManager::ImagePoolManager;
use operit_util::RuntimeStorageLayout::RUNTIME_CLEAN_ON_EXIT_DIR_PATH;
use operit_vfs::VfsPath;
use sha2::{Digest, Sha256};

use super::WorkspaceService;

/// Reads a message image from its originating device or an existing preview cache entry.
pub(super) async fn read(
    service: WorkspaceService,
    path: String,
    directory: Option<String>,
    sourceNode: Option<String>,
    liveChatId: Option<String>,
    imageId: Option<String>,
    messageTimestamp: Option<i64>,
    fullResolution: bool,
) -> Result<CoreBuffer, String> {
    let mut address = VfsPath::resolveAddress(directory.as_deref(), &path)?;
    if let Some(node) = service.messageFileSource(&address, sourceNode, liveChatId).await? {
        address = VfsPath::nodePath(&node, &address);
    }

    // Cache by message as well as address, and check before resolving peer reachability.
    let key = Sha256::digest(format!("{address}\0{imageId:?}\0{messageTimestamp:?}"));
    let cache = format!("{RUNTIME_CLEAN_ON_EXIT_DIR_PATH}/image_previews/{key:x}");
    let storage = &service.runtimeStorageHost;
    if !fullResolution && storage.exists(&cache).map_err(|error| error.message)? {
        let bytes = storage.readBytes(&cache).map_err(|error| error.message)?;
        return Ok(CoreBuffer(bytes.into()));
    }

    let target = WorkspaceService::fileTarget(address, None, imageId.is_none());
    let (owner, path) = service.fileTools()?.workspaceFileTarget(&target)?;
    let bytes = match (owner, imageId) {
        (None, Some(id)) => {
            let image = ImagePoolManager::get_image(&id)
                .ok_or_else(|| format!("image pool entry not found: {id}"))?;
            STANDARD.decode(image.base64).map_err(|error| error.to_string())?
        }
        (None, None) => service.readBinary(&[("path", &path)]).await?,
        (Some(node), _) => {
            let address = VfsPath::nodePath(&node, &path);
            let thumbnail = if fullResolution { "false" } else { "true" };
            let bytes = service
                .readBinary(&[("path", &address), ("image_thumbnail", thumbnail)])
                .await?;
            if !fullResolution {
                storage.writeBytesAtomically(&cache, &bytes).map_err(|error| error.message)?;
            }
            bytes
        }
    };
    Ok(CoreBuffer(bytes.into()))
}
