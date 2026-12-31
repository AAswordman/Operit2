use crate::RuntimeFileSyncStore::RuntimeFileSyncStore;
use operit_host_api::RuntimeStorageHost;
use std::sync::Arc;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use operit_util::stream::ReverseStream::ReverseStream;

use operit_util::OperitPaths;
use operit_util::ImageBitmapLimiter::ImageBitmapLimiter;
use operit_util::RuntimeStorageLayout::{
    runtimeStorageOwnership, RuntimeStorageOwnership, RUNTIME_APPLICATION_ZOOM_PATH,
    RUNTIME_SYNC_DIR_PATH,
};

const STORAGE_CHUNK_BYTES: usize = 1024 * 1024;

pub struct RuntimeStorageRepository {
    storageHost: Arc<dyn RuntimeStorageHost>,
}

impl RuntimeStorageRepository {
    /// Creates a repository bound to an explicit runtime storage host.
    pub fn withStorage(storageHost: Arc<dyn RuntimeStorageHost>) -> Self {
        Self { storageHost }
    }

    #[allow(non_snake_case)]
    /// Reads a UTF-8 text object from runtime storage.
    pub fn readText(&self, path: String) -> Result<Option<String>, String> {
        let storageHost = self.storageHost.clone();
        if !storageHost.exists(&path).map_err(|error| error.message)? {
            return Ok(None);
        }
        let bytes = storageHost
            .readBytes(&path)
            .map_err(|error| error.message)?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    /// Reads a runtime storage object and returns its base64 representation.
    pub fn readBase64(&self, path: String) -> Result<Option<String>, String> {
        Ok(self.readBytes(path)?.map(|bytes| STANDARD.encode(bytes)))
    }

    #[allow(non_snake_case)]
    /// Reads an optional storage object as a single binary Link buffer.
    pub fn readBytes(&self, path: String) -> Result<Option<Vec<u8>>, String> {
        if !self.storageHost.exists(&path).map_err(|error| error.message)? {
            return Ok(None);
        }
        self.storageHost.readBytes(&path).map(Some).map_err(|error| error.message)
    }

    #[allow(non_snake_case)]
    /// Returns a compressed display thumbnail without transporting the source image.
    pub async fn readImageThumbnail(&self, path: String) -> Result<Vec<u8>, String> {
        let storage = self.storageHost.clone();
        ImageBitmapLimiter::read_thumbnail(move || {
            storage.readBytes(&path).map_err(|error| error.message)
        }).await
    }

    #[allow(non_snake_case)]
    /// Reads a bounded storage range so large assets never require one large Link frame.
    pub fn readBase64Chunk(
        &self,
        path: String,
        offset: i64,
        length: i64,
    ) -> Result<Option<String>, String> {
        if offset < 0 || length <= 0 || length > STORAGE_CHUNK_BYTES as i64 {
            return Err("Runtime storage range is outside its chunk bounds".into());
        }
        let storageHost = self.storageHost.clone();
        if !storageHost.exists(&path).map_err(|error| error.message)? {
            return Ok(None);
        }
        let bytes = storageHost
            .readBytesRange(&path, offset as u64, length as usize)
            .map_err(|error| error.message)?;
        Ok(Some(STANDARD.encode(bytes)))
    }

    #[allow(non_snake_case)]
    /// Receives bounded binary frames and publishes only a complete, size-checked object.
    pub async fn writeBytesStream(
        &self,
        path: String,
        expectedByteLength: i64,
        mut bytes: ReverseStream<Vec<u8>>,
    ) -> Result<(), String> {
        if expectedByteLength < 0 {
            return Err("Runtime storage stream byte length is outside its bounds".into());
        }
        let ownership = runtimeStorageOwnership(&path)?;
        if ownership == RuntimeStorageOwnership::Space && (
            crate::PluginStorage::ownsFile(self.storageHost.clone(), &path).map_err(|e| e.to_string())?
            || crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(&path)
        ) {
            return Err("Managed files require their owning storage writer".into());
        }
        let mut writer = self.storageHost.openWriteSession(&path).map_err(|e| e.to_string())?
            .ok_or("Runtime storage streaming requires a Host write session")?;
        let mut received = 0;
        while let Some(chunk) = bytes.recv().await {
            if chunk.len() > STORAGE_CHUNK_BYTES
                || chunk.len() as i64 > expectedByteLength - received
            {
                return Err(
                    "Runtime storage stream exceeds its chunk or declared byte length".into(),
                );
            }
            writer.writeChunk(&chunk).map_err(|e| e.to_string())?;
            received += chunk.len() as i64;
        }
        if received != expectedByteLength {
            return Err("Runtime storage stream byte length does not match its declaration".into());
        }
        writer.commit().map_err(|e| e.to_string())?;
        match ownership {
            RuntimeStorageOwnership::Space if operit_util::FileUtils::FileUtils::isPortableFilePath(&path) => {
                runtimeFileSyncStore(self.storageHost.clone()).recordSnapshot(&path, None, false).await.map(|_| ())
            }
            _ => Ok(()),
        }
    }

    #[allow(non_snake_case)]
    /// Writes UTF-8 text content to runtime storage.
    pub fn writeText(&self, path: String, content: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let storageHost = self.storageHost.clone();
        async move {
            match runtimeStorageOwnership(&path)? {
                RuntimeStorageOwnership::Space => {
                    runtimeFileSyncStore(storageHost).writeBytes(&path, content.as_bytes()).await
                }
                RuntimeStorageOwnership::CoreNode | RuntimeStorageOwnership::Ephemeral => storageHost
                    .writeBytes(&path, content.as_bytes())
                    .map_err(|error| error.message),
            }
        }
    }

    #[allow(non_snake_case)]
    /// Appends UTF-8 text content to runtime storage.
    pub fn appendText(&self, path: String, content: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let storageHost = self.storageHost.clone();
        async move {
            match runtimeStorageOwnership(&path)? {
                RuntimeStorageOwnership::Space => {
                    runtimeFileSyncStore(storageHost).appendBytes(&path, content.as_bytes()).await
                }
                RuntimeStorageOwnership::CoreNode | RuntimeStorageOwnership::Ephemeral => storageHost
                    .appendBytes(&path, content.as_bytes())
                    .map_err(|error| error.message),
            }
        }
    }

    #[allow(non_snake_case)]
    /// Decodes base64 content and writes the bytes to runtime storage.
    pub fn writeBase64(&self, path: String, base64Content: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let storageHost = self.storageHost.clone();
        async move {
            let bytes = STANDARD
                .decode(base64Content.as_bytes())
                .map_err(|error| error.to_string())?;
            match runtimeStorageOwnership(&path)? {
                RuntimeStorageOwnership::Space => {
                    runtimeFileSyncStore(storageHost).writeBytes(&path, &bytes).await
                }
                RuntimeStorageOwnership::CoreNode | RuntimeStorageOwnership::Ephemeral => storageHost
                    .writeBytes(&path, &bytes)
                    .map_err(|error| error.message),
            }
        }
    }

    /// Deletes one runtime storage object using its registered synchronization scope.
    pub fn delete(&self, path: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let storageHost = self.storageHost.clone();
        async move {
            match runtimeStorageOwnership(&path)? {
                RuntimeStorageOwnership::Space => runtimeFileSyncStore(storageHost).delete(&path).await,
                RuntimeStorageOwnership::CoreNode | RuntimeStorageOwnership::Ephemeral => storageHost
                    .delete(&path, false)
                    .map_err(|error| error.message),
            }
        }
    }

    #[allow(non_snake_case)]
    /// Returns the CoreNode-local interface zoom path, excluded from Space sync.
    pub fn applicationZoomPath(&self) -> String {
        RUNTIME_APPLICATION_ZOOM_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage path for browser bookmark data.
    pub fn webSessionBrowserBookmarksPath(&self) -> String {
        OperitPaths::RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage path for browser history data.
    pub fn webSessionBrowserHistoryPath(&self) -> String {
        OperitPaths::RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage path for browser download metadata.
    pub fn webSessionBrowserDownloadsPath(&self) -> String {
        OperitPaths::RUNTIME_WEBSESSION_BROWSER_DOWNLOADS_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage directory path for downloaded browser files.
    pub fn webSessionBrowserDownloadFilesDirPath(&self) -> String {
        OperitPaths::RUNTIME_WEBSESSION_BROWSER_DOWNLOAD_FILES_DIR_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage directory for external plugin packages.
    pub fn externalPackagesDirPath(&self) -> String {
        OperitPaths::EXTENSIONS_PACKAGES_DIR_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage directory path for imported theme assets.
    pub fn themeAssetsDirPath(&self) -> String {
        OperitPaths::RUNTIME_THEME_ASSETS_DIR_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage directory for generated share images.
    pub fn shareImageDirPath(&self) -> String {
        OperitPaths::RUNTIME_SHARE_IMAGE_DIR_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage directory for exported share images.
    pub fn shareImageExportsDirPath(&self) -> String {
        OperitPaths::RUNTIME_SHARE_IMAGE_EXPORTS_DIR_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage directory for staged workspace videos.
    pub fn workspaceVideoDirPath(&self) -> String {
        OperitPaths::RUNTIME_WORKSPACE_VIDEO_DIR_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage directory for Compose DSL selected files.
    pub fn composeDslWebViewFilesDirPath(&self) -> String {
        OperitPaths::RUNTIME_COMPOSE_DSL_WEBVIEW_FILES_DIR_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage path for the client log.
    pub fn clientLogPath(&self) -> String {
        OperitPaths::RUNTIME_CLIENT_LOG_PATH.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns the runtime storage path for userscript state data.
    pub fn webSessionUserscriptsStatePath(&self) -> String {
        OperitPaths::RUNTIME_WEBSESSION_USERSCRIPTS_STATE_PATH.to_string()
    }
}

/// Creates the synchronized runtime file store for one host-owned repository operation.
#[allow(non_snake_case)]
fn runtimeFileSyncStore(
    storageHost: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
) -> RuntimeFileSyncStore {
    RuntimeFileSyncStore::new(storageHost, RUNTIME_SYNC_DIR_PATH.to_string())
}
