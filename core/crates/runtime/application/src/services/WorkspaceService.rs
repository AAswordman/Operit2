use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_util::RuntimeStorageLayout::WORKSPACE_DIR_PATH;
use serde::{Deserialize, Serialize};

use crate::ui::features::chat::webview::workspace::process::GitIgnoreFilter::GitIgnoreFilter;
use operit_host_api::HostManager::HostManager;
use operit_model::Workspace::Workspace;
use operit_store::dao::ChatDao::ChatDao;
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::repository::WorkspacePreferenceStore::WorkspacePreferenceStore;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::defaultTool::ToolGetter::ToolGetter;
use operit_tools::tools::ToolResultDataClasses::{FileExistsData, FileEntry, ToolResultData};
use operit_tools::ToolExecutionManager::{AITool, ToolParameter};
use operit_tools::files::RemoteFileGateway::{FILE_SOURCE_NODE, FILE_LOCAL_ONLY, FILE_PREFER_LOCAL};
use operit_util::FileUtils::FileUtils;
use operit_vfs::VfsPath;
use operit_vfs::VisualFileSystem::VisualFileSystem;

const MAX_MENTION_FILE_SUGGESTIONS: usize = 10;

/// File metadata returned when browsing a chat workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFileEntry {
    pub name: String,
    pub path: String,
    pub relativePath: String,
    pub isDirectory: bool,
    pub size: i64,
    pub lastModified: String,
    pub syncPolicyValid: Option<bool>,
}

/// Base64-encoded file bytes returned through the workspace bridge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFileBytes {
    pub base64Content: String,
}

/// Metadata used to choose a renderer without fetching any file contents.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceFileInfo {
    pub size: i64,
    pub remote: bool,
    pub downloadKey: Option<String>,
    pub downloadedBytes: i64,
}

/// Acknowledges the local write without passing file contents through Flutter.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceDownloadProgress {
    pub downloadedBytes: i64,
    pub localPath: Option<String>,
}

/// A bounded VFS read and the source length observed during that read.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceFileRange {
    pub totalSize: i64,
    pub bytes: operit_link::CoreBuffer,
}

/// Runtime workspace entry shown in workspace management views.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceManagementEntry {
    pub name: String,
    pub fullPath: String,
    pub size: i64,
}

/// Aggregate workspace-management state for bound and unbound workspaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceManagementSummary {
    pub chatHistoryCount: i32,
    pub boundChatCount: i32,
    pub workspaceRoot: String,
    pub unboundWorkspaces: Vec<WorkspaceManagementEntry>,
}

/// Carries subscription validation errors through the same observable state as revisions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDirectoryRevision {
    pub revision: i64,
    pub error: Option<String>,
}

/// Observes files on the runtime that owns the selected VFS directory.
#[derive(Clone)]
pub struct WorkspaceFileObserver {
    files: VisualFileSystem,
}

impl WorkspaceFileObserver {
    /// Creates the same observer on a node addressed through the existing route catalog.
    #[allow(non_snake_case)]
    pub fn getInstance(context: &HostManager) -> Self {
        Self { files: context.vfs().expect("File observation requires VFS") }
    }

    /// Streams committed directory changes, retaining the observation until its final subscriber leaves.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn fileChangesFlow(&self, path: String, targetNodeId: Option<String>) -> operit_store::PreferencesDataStore::StateFlow<WorkspaceDirectoryRevision> {
        use operit_store::PreferencesDataStore::{FlowCancellation, StateFlow};
        use std::sync::atomic::{AtomicI64, Ordering};
        let _ = targetNodeId;
        let flow = StateFlow::new(WorkspaceDirectoryRevision { revision: 0, error: None });
        let emit = flow.upstreamCollector(FlowCancellation::new());
        let revision = AtomicI64::new(0);
        let subscription = (|| {
            let path = VfsPath::normalizeVfsPath(&path)?;
            if self.files.isVirtualDirectory(&path)? { return Ok(None); }
            self.files.watchChanges(&path, Arc::new(move || {
                emit(WorkspaceDirectoryRevision { revision: revision.fetch_add(1, Ordering::SeqCst) + 1, error: None });
            })).map(Some)
        })();
        match subscription {
            Ok(guard) => flow.withObservationGuard(guard),
            Err(error) => { flow.set_value(WorkspaceDirectoryRevision { revision: 0, error: Some(error) }); flow }
        }
    }
}

/// Provides chat-bound workspace file operations through the virtual file system.
#[derive(Clone)]
pub struct WorkspaceService {
    chatDao: ChatDao,
    workspaceStore: WorkspacePreferenceStore,
    toolHandler: AIToolHandler,
    runtimeStorageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
    runtimeSqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    taskSchedulerHost: Option<Arc<dyn operit_host_api::HostRuntimeTaskSchedulerHost>>,
}

impl WorkspaceService {
    /// Observes local managed-file materialization without contacting source peers.
    pub fn materializedFilesRevisionFlow(&self) -> operit_store::PreferencesDataStore::StateFlow<i64> {
        self.workspaceSyncStore().materializedFilesRevisionFlow()
    }

    /// Observes mount records and resolves the chat's current binding for each update.
    #[allow(non_snake_case)]
    pub fn workspaceFoldersFlow(&self, chatId: String)
        -> impl std::future::Future<Output = Result<operit_store::PreferencesDataStore::Flow<Vec<WorkspaceFileEntry>>, String>> + 'static {
        use operit_store::PreferencesDataStore::PreferencesDataStoreError;

        let workspaces = self.workspaceStore.allWorkspacesFlow();
        let chatDao = self.chatDao.clone();
        async move {
            let binding = chatDao.observeWorkspaceBinding(chatId.clone()).await.map_err(|error| error.to_string())?;
            Ok(workspaces.mapResult(move |workspaces| {
                let workspaceId = binding.value()
                    .ok_or_else(|| PreferencesDataStoreError::Message(format!("Chat does not exist: {chatId}")))?;
                let Some(workspaceId) = workspaceId else { return Ok(Vec::new()); };
                let workspace = workspaces.into_iter().find(|workspace| workspace.id == workspaceId)
                    .ok_or_else(|| PreferencesDataStoreError::Message(format!("Workspace does not exist: {workspaceId}")))?;
                Ok(workspace.folders.into_iter().map(|folder| WorkspaceFileEntry {
                    name: folder.name.clone(), path: folder.path, relativePath: folder.name,
                    isDirectory: true, size: 0, lastModified: String::new(), syncPolicyValid: None,
                }).collect())
            }))
        }
    }

    /// Reads an address through the same routing and VFS as all file operations.
    /// Received files are local; sourceNode is only a fallback for absent content.
    pub fn readFileBytes(&self, path: String, directory: Option<String>, sourceNode: Option<String>, localOnly: bool, preferLocal: bool)
        -> impl std::future::Future<Output = Result<operit_link::CoreBuffer, String>> + 'static {
        let service = self.clone();
        async move {
            let path = VfsPath::resolveAddress(directory.as_deref(), &path)?;
            let parameters = [("path", path.as_str()), (FILE_SOURCE_NODE, sourceNode.as_deref().unwrap_or("")),
                (FILE_LOCAL_ONLY, if localOnly { "true" } else { "false" }),
                (FILE_PREFER_LOCAL, if preferLocal { "true" } else { "false" })];
            let ToolResultData::BinaryFileContentData(bytes) = service.fileTool("read_file_binary", &parameters).await? else {
                return Err("File service returned invalid binary content".into());
            };
            STANDARD.decode(bytes.contentBase64).map(|bytes| operit_link::CoreBuffer(bytes.into())).map_err(|e| e.to_string())
        }
    }

    /// Resolves the preview target through the same ownership rules as file reads.
    fn fileTarget(path: String, sourceNode: Option<String>, preferLocal: bool) -> AITool {
        AITool {
            name: "read_file_binary".into(),
            parameters: vec![
                ToolParameter { name: "path".into(), value: path },
                ToolParameter { name: FILE_SOURCE_NODE.into(), value: sourceNode.unwrap_or_default() },
                ToolParameter { name: FILE_PREFER_LOCAL.into(), value: preferLocal.to_string() },
            ],
        }
    }

    /// Inspects the owning node and byte count before selecting any preview.
    pub fn inspectWorkspaceFile(&self, path: String)
        -> impl std::future::Future<Output = Result<WorkspaceFileInfo, String>> + 'static {
        let service = self.clone();
        async move {
            let handler = &service.toolHandler;
            let tools = ToolGetter::getFileSystemTools(&handler.getContext(), handler.runtimeSupport())
                .ok_or("File system is unavailable")?;
            let target = Self::fileTarget(VfsPath::normalizeAddress(&path)?, None, false);
            let (owner, inner) = tools.workspaceFileTarget(&target)?;
            let address = match &owner {
                Some(node) => VfsPath::nodePath(node, &inner),
                None => inner,
            };
            if owner.is_none() {
                let info = service.fileExists(&address).await?;
                if !info.exists || info.isDirectory || info.size < 0 {
                    return Err("Cannot inspect workspace file".into());
                }
                return Ok(WorkspaceFileInfo { size: info.size, remote: false, downloadKey: None, downloadedBytes: 0 });
            }
            let ToolResultData::FileInfoData(info) = service.fileTool("file_info", &[("path", &address)]).await? else {
                return Err("File tool returned invalid metadata".into());
            };
            if !info.exists || info.fileType == "directory" || info.size < 0 {
                return Err("Cannot inspect workspace file".into());
            }
            use sha2::{Digest, Sha256};
            let version = format!("{address}\0{}\0{}", info.size, info.lastModified);
            let key = format!("{:x}", Sha256::digest(version.as_bytes()));
            let downloadedBytes = tools.workspacePartSize(&key)?;
            Ok(WorkspaceFileInfo { size: info.size, remote: true, downloadKey: Some(key), downloadedBytes })
        }
    }

    /// Transfers one range so the preview can stop between acknowledged writes.
    pub fn downloadWorkspaceFileChunk(&self, path: String, downloadKey: String, offset: i64, size: i64)
        -> impl std::future::Future<Output = Result<WorkspaceDownloadProgress, String>> + 'static {
        let handler = self.toolHandler.clone();
        async move {
            let tools = ToolGetter::getFileSystemTools(&handler.getContext(), handler.runtimeSupport())
                .ok_or("File system is unavailable")?;
            let target = Self::fileTarget(VfsPath::normalizeAddress(&path)?, None, false);
            let (downloadedBytes, localPath) = tools.pullWorkspaceChunk(&target, &downloadKey, offset, size).await?;
            Ok(WorkspaceDownloadProgress { downloadedBytes, localPath })
        }
    }

    /// Discards a staged download without resolving or mutating the source file.
    pub fn discardWorkspaceDownload(&self, downloadKey: String)
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let handler = self.toolHandler.clone();
        async move {
            let tools = ToolGetter::getFileSystemTools(&handler.getContext(), handler.runtimeSupport())
                .ok_or("File system is unavailable")?;
            tools.discardWorkspacePart(&downloadKey).await
        }
    }

    /// Stages a remote file in this device's private temporary storage.
    pub fn downloadWorkspaceFile(&self, path: String)
        -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let service = self.clone();
        async move {
            service.localFileForOpen(VfsPath::normalizeAddress(&path)?, None, false).await
        }
    }

    /// Keeps host presentation on the requesting device for all UI entry points.
    async fn localFileForOpen(&self, path: String, sourceNode: Option<String>, preferLocal: bool) -> Result<String, String> {
        let handler = &self.toolHandler;
        let tools = ToolGetter::getFileSystemTools(&handler.getContext(), handler.runtimeSupport())
            .ok_or("File system is unavailable")?;
        tools.localWorkspaceFile(&Self::fileTarget(path, sourceNode, preferLocal)).await
    }

    /// Reads a seekable range without passing a complete file through the bridge.
    pub fn readFileRange(&self, path: String, directory: Option<String>, sourceNode: Option<String>,
        preferLocal: bool, offset: i64, length: i64)
        -> impl std::future::Future<Output = Result<WorkspaceFileRange, String>> + 'static {
        let handler = self.toolHandler.clone();
        async move {
            let path = VfsPath::resolveAddress(directory.as_deref(), &path)?;
            let tools = ToolGetter::getFileSystemTools(&handler.getContext(), handler.runtimeSupport())
                .ok_or("File system is unavailable")?;
            let tool = Self::fileTarget(path, sourceNode, preferLocal);
            let (totalSize, bytes) = tools.readFileRange(&tool, offset, length).await?;
            Ok(WorkspaceFileRange { totalSize, bytes: operit_link::CoreBuffer(bytes.into()) })
        }
    }

    /// Reports whether the current peer still needs to materialize received file content.
    pub fn fileNeedsDownload(&self, path: String) -> Result<bool, String> {
        let address = VfsPath::normalizeAddress(&path)?;
        let path = VfsPath::splitNodePath(&address).map(|(_, path)| path).unwrap_or(&address);
        match VfsPath::managedStoragePath(path) {
            Some(path) => self.workspaceSyncStore().downloadPending(&path),
            None => Ok(false),
        }
    }

    /// Resolves a message link on its writing device using the same ownership rules as file reads.
    pub fn resolveFileAddress(&self, path: String, directory: Option<String>, sourceNode: Option<String>,
        liveChatId: Option<String>)
        -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let service = self.clone();
        async move {
            let address = VfsPath::resolveAddress(directory.as_deref(), &path)?;
            if VfsPath::splitNodePath(&address).is_some() {
                return Ok(address);
            }
            let source = match (sourceNode, liveChatId) {
                (Some(node), _) => node,
                (None, Some(chat)) => operit_store::CoreNodeBindingStore::CoreNodeBindingStore::new(
                    service.runtimeStorageHost.clone(),
                ).await?.binding(&chat)?.nodeId,
                (None, None) => return Ok(address),
            };
            let handler = &service.toolHandler;
            let tools = ToolGetter::getFileSystemTools(&handler.getContext(), handler.runtimeSupport())
                .ok_or("File system is unavailable")?;
            let target = Self::fileTarget(address, Some(source), true);
            let (owner, path) = tools.workspaceFileTarget(&target)?;
            Ok(match owner {
                Some(node) => VfsPath::nodePath(&node, &path),
                None => path,
            })
        }
    }

    /// Opens a file through the shared routing chain on a host task.
    pub fn openFile(&self, path: String, directory: Option<String>, sourceNode: Option<String>, preferLocal: bool)
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        let scheduler = self.taskSchedulerHost.clone();
        async move {
            let filePath = VfsPath::resolveAddress(directory.as_deref(), &path)?;
            let filePath = service.localFileForOpen(filePath, sourceNode, preferLocal).await?;
            let scheduler = scheduler.ok_or_else(|| {
                "HostRuntimeTaskSchedulerHost is not registered for workspace file opening"
                    .to_string()
            })?;
            let (sender, receiver) = tokio::sync::oneshot::channel();
            scheduler
                .scheduleHostRuntimeBlockingAsyncTask(
                    "workspace-file-open",
                    Box::new(move || Box::pin(async move {
                        let result = service.fileTool("open_file", &[("path", &filePath)]).await.map(|_| ());
                        let _ = sender.send(result);
                    })),
                )
                .map_err(|error| error.message)?;
            receiver
                .await
                .map_err(|error| format!("workspace file opener task stopped: {error}"))?
        }
    }

    /// Limits policy operations to a complete shared workspace root.
    fn sync_root(path: &str) -> Result<String, String> {
        let path = VfsPath::normalizeVfsPath(path)?;
        let root = VfsPath::managedStoragePath(&path).ok_or("Not a shared workspace")?;
        if VfsPath::workspaceFolderSharing(&path) != Some(true)
            || operit_store::WorkspaceFileSyncStore::managedDirectory(&root)? != root {
            return Err("Select a shared workspace root".into());
        }
        Ok(root)
    }

    /// Reports local sync usage with the effective policy for this folder.
    #[allow(non_snake_case)]
    pub fn workspaceSyncUsage(&self, path: String) -> Result<operit_store::WorkspaceFileSyncStore::WorkspaceSyncUsage, String> {
        self.workspaceSyncStore().syncUsage(&Self::sync_root(&path)?)
    }

    /// Saves edits to the same policy file consumed by background synchronization.
    #[allow(non_snake_case)]
    pub fn saveWorkspaceSyncPolicy(&self, path: String, policy: operit_store::FileSyncPolicy::FileSyncPolicy) -> Result<(), String> {
        policy.save(self.runtimeStorageHost.as_ref(), &Self::sync_root(&path)?)
    }

    /// Previews this device's first download without reading any remote file body.
    #[allow(non_snake_case)]
    pub fn chatDownloadSummary(&self, chatId: String) -> impl std::future::Future<Output = Result<operit_store::WorkspaceFileSyncStore::WorkspaceDownloadSummary, String>> + 'static {
        let service = self.clone();
        async move {
            let roots = service.chatSyncRoots(&chatId).await?;
            service.workspaceSyncStore().downloadSummary(&roots).await
        }
    }

    /// Opens this chat's local file sync, automatically activating small downloads.
    /// The returned summary requests confirmation only when activation is still needed.
    #[allow(non_snake_case)]
    pub fn prepareChatFileDownload(&self, chatId: String) -> impl std::future::Future<Output = Result<operit_store::WorkspaceFileSyncStore::WorkspaceDownloadSummary, String>> + 'static {
        let service = self.clone();
        async move {
            let roots = service.chatSyncRoots(&chatId).await?;
            service.workspaceSyncStore().inventory().await.prepareDownload(&roots).await
        }
    }

    /// Consent is local to this device and shared by chats using the same roots.
    #[allow(non_snake_case)]
    pub fn enableChatFileSync(&self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        async move {
            let roots = service.chatSyncRoots(&chatId).await?;
            service.workspaceSyncStore().inventory().await.subscribe(&roots)
        }
    }

    /// Used by Core handoff after metadata exchange, before committing the Binding.
    #[allow(non_snake_case)]
    pub(crate) fn prepareChatFileSync(&self, chatId: String)
        -> impl std::future::Future<Output = Result<usize, String>> + 'static {
        let service = self.clone();
        async move {
            let roots = service.chatSyncRoots(&chatId).await?;
            let store = service.workspaceSyncStore();
            store.inventory().await.subscribe(&roots)?;
            store.pendingFileCount(&roots)
        }
    }

    pub(crate) fn chatFileSyncBoundary(&self, chatId: String)
        -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        let service = self.clone();
        async move {
            let roots = service.chatSyncRoots(&chatId).await?;
            serde_json::to_value(service.workspaceSyncStore().inventory().await.fileReceipt(&roots).await?)
                .map_err(|e|e.to_string())
        }
    }

    fn workspaceSyncStore(&self) -> operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore {
        operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.runtimeStorageHost.clone(),
            operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH)
    }

    /// Includes every managed mount, fixed outputs and historical attachments;
    /// external host folders are deliberately absent from byte replication.
    #[allow(non_snake_case)]
    async fn chatSyncRoots(&self, chatId: &str) -> Result<Vec<String>, String> {
        let chat = self.chatDao.getChatById(chatId).await.map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        let workspace = match &chat.workspaceId {
            Some(id) => self.workspaceStore.getById(id).await.map_err(|error| error.to_string())?,
            None => None,
        };
        let mut roots = std::collections::BTreeSet::new();
        if let Some(workspace) = workspace {
            for folder in workspace.folders {
                if let Some(storage) = VfsPath::managedStoragePath(&folder.path) {
                    roots.insert(operit_store::WorkspaceFileSyncStore::managedDirectory(&format!("{storage}/file"))?);
                }
            }
        }
        let output = operit_store::ChatOutputStore::ChatOutputStore::new(self.runtimeStorageHost.clone())
            .ensureDirectoryForChat(&self.chatDao, chat).await?;
        roots.insert(operit_store::ChatOutputStore::ChatOutputStore::storagePath(&output)?);
        roots.insert(format!("{}/{chatId}", operit_util::RuntimeStorageLayout::LEGACY_CHAT_ATTACHMENTS_DIR_PATH));
        Ok(roots.into_iter().collect())
    }

    /// Creates a workspace service from the configured application context.
    #[allow(non_snake_case)]
    pub fn new(context: &HostManager, toolHandler: AIToolHandler)
        -> impl std::future::Future<Output = Self> + 'static {
        let runtimeStorageHost = context.runtimeStorageHost.clone();
        let runtimeSqliteHost = context.runtimeSqliteHost.clone();
        let taskSchedulerHost = context.hostRuntimeTaskSchedulerHost.clone();
        async move {
            let runtimeStorageHost = runtimeStorageHost
                .expect("RuntimeStorageHost must be configured for WorkspaceService");
            let runtimeSqliteHost = runtimeSqliteHost
                .expect("RuntimeSqliteHost must be configured for WorkspaceService");
            let database =
                AppDatabase::getDatabaseWithStorage(runtimeSqliteHost.clone(), RuntimeStorePaths::default()).await
                    .expect("AppDatabase must initialize for WorkspaceService");
            Self {
                chatDao: database.chatDao(),
                workspaceStore: WorkspacePreferenceStore::withStorage(
                    runtimeStorageHost.clone()),
                toolHandler,
                runtimeStorageHost,
                runtimeSqliteHost,
                taskSchedulerHost,
            }
        }
    }

    /// Lists files under a chat-bound workspace relative path.
    #[allow(non_snake_case)]
    pub fn listWorkspaceFiles(
        &self,
        chatId: String,
        relativePath: String,
    )
        -> impl std::future::Future<Output = Result<Vec<WorkspaceFileEntry>, String>> + 'static {
        let service = self.clone();
        async move {
            let workspace = service.boundWorkspace(&chatId).await?;
            let relativePath = VfsPath::normalizeRelativePath(&relativePath)?;
            if let Some(workspace) = workspace.as_ref().filter(|_| relativePath.is_empty()) {
                let mut workspaceEntries = workspace
                    .folders
                    .iter()
                    .map(|folder| WorkspaceFileEntry {
                        name: folder.name.clone(),
                        path: folder.path.clone(),
                        relativePath: folder.name.clone(),
                        isDirectory: true,
                        size: 0,
                        lastModified: String::new(),
                        syncPolicyValid: VfsPath::managedStoragePath(&folder.path).map(|root| {
                            let host = service.runtimeStorageHost.as_ref();
                            operit_store::FileSyncPolicy::FileSyncPolicy::load(host, &root)
                                .and_then(|policy| policy.rules(host, &root))
                                .is_ok()
                        }),
                    })
                    .collect::<Vec<_>>();
                workspaceEntries
                    .sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
                return Ok(workspaceEntries);
            }
            let directoryPath = service.filePathForChat(&chatId, &relativePath).await?;
            service.listBrowserEntries(&directoryPath, Some(&relativePath)).await
        }
    }

    /// Lists ranked file suggestions from the bound workspace or the chat output directory.
    #[allow(non_snake_case)]
    pub fn listMentionWorkspaceSuggestions(
        &self,
        chatId: String,
        searchQuery: String,
    )
        -> impl std::future::Future<Output = Result<Vec<WorkspaceFileEntry>, String>> + 'static {
        let service = self.clone();
        async move {
            let roots = match service.boundWorkspace(&chatId).await? {
                Some(workspace) => workspace.folders.into_iter()
                    .map(|folder| (folder.path, folder.name)).collect::<Vec<_>>(),
                None => vec![(service.filePathForChat(&chatId, "").await?, String::new())],
            };
            let normalizedQuery = searchQuery.trim().to_ascii_lowercase();
            let recursive = !normalizedQuery.is_empty();
            let mut suggestions = Vec::<MentionWorkspaceSuggestion>::new();
            for (root, relativeRoot) in roots {
                let gitignorePath = joinFilePath(&root, ".gitignore")?;
                let info = service.fileExists(&gitignorePath).await?;
                let rules = if info.exists && !info.isDirectory {
                    GitIgnoreFilter::buildRulesFromContent(&service.readText(&gitignorePath).await?)
                } else {
                    GitIgnoreFilter::defaultRules()
                };
                let mut directories = vec![(root, relativeRoot)];
                while let Some((directory, relative)) = directories.pop() {
                    for entry in service.listFiles(&directory).await? {
                        let childRelative = joinRelativePath(&relative, &entry.name)?;
                        if GitIgnoreFilter::shouldIgnore(&childRelative, &entry.name, entry.isDirectory, &rules) {
                            continue;
                        }
                        let childPath = joinFilePath(&directory, &entry.name)?;
                        if let Some(score) = scoreMentionWorkspaceEntry(
                            &childRelative, &entry.name, &parentRelativePath(&childRelative), entry.isDirectory, &normalizedQuery,
                        ).filter(|_| entry.isDirectory || isTextBasedFileName(&entry.name)) {
                            suggestions.push(MentionWorkspaceSuggestion {
                                score,
                                entry: WorkspaceFileEntry {
                                    name: entry.name, path: childPath.clone(), relativePath: childRelative.clone(),
                                    isDirectory: entry.isDirectory, size: entry.size, lastModified: entry.lastModified, syncPolicyValid: None,
                                },
                            });
                        }
                        if recursive && entry.isDirectory {
                            directories.push((childPath, childRelative));
                        }
                    }
                }
            }
            suggestions.sort_by(|left, right| {
                left.score.cmp(&right.score).then_with(|| {
                    left.entry
                        .relativePath
                        .to_ascii_lowercase()
                        .cmp(&right.entry.relativePath.to_ascii_lowercase())
                })
            });
            Ok(suggestions
                .into_iter()
                .take(MAX_MENTION_FILE_SUGGESTIONS)
                .map(|suggestion| suggestion.entry)
                .collect())
        }
    }

    /// Lists the contents of a directory in the workspace binding browser.
    #[allow(non_snake_case)]
    pub fn listWorkspaceBindingDirectories(
        &self,
        path: String,
    )
        -> impl std::future::Future<Output = Result<Vec<WorkspaceFileEntry>, String>> + 'static {
        let service = self.clone();
        async move {
            let directoryPath = service.bindingBrowserPath(&path)?;
            service.listBrowserEntries(&directoryPath, None).await
        }
    }

    /// Resolves a binding-browser address on its explicitly selected node.
    fn bindingBrowserPath(&self, path: &str) -> Result<String, String> {
        let directoryPath = match VfsPath::splitNodePath(path) {
            Some((node, path)) => VfsPath::nodePath(node, &VfsPath::normalizeVfsPath(path)?),
            None => VfsPath::nodePath(
                &operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(self.runtimeStorageHost.clone()).identity()?.nodeId,
                &match path.trim() {
                    "/" => "/".into(),
                    path => VfsPath::storageLocationPath(path)?,
                },
            ),
        };
        Ok(directoryPath)
    }

    /// Builds browser entries with workspace-relative paths or full binding addresses.
    async fn listBrowserEntries(&self, directory: &str, workspaceRelative: Option<&str>) -> Result<Vec<WorkspaceFileEntry>, String> {
        let entries = self.listFiles(directory).await?;
        let mut browserEntries = Vec::with_capacity(entries.len());
        for entry in entries {
            let path = joinFilePath(directory, &entry.name)?;
            let relativePath = match workspaceRelative {
                Some(parent) => joinRelativePath(parent, &entry.name)?,
                None => path.clone(),
            };
            browserEntries.push(WorkspaceFileEntry {
                name: entry.name,
                path,
                relativePath,
                isDirectory: entry.isDirectory,
                size: entry.size,
                lastModified: entry.lastModified,
                syncPolicyValid: None,
            });
        }
        browserEntries.sort_by(|left, right| {
            right.isDirectory.cmp(&left.isDirectory)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        Ok(browserEntries)
    }

    /// Lists every persisted workspace independently from chat history.
    #[allow(non_snake_case)]
    pub fn listWorkspaces(&self)
        -> impl std::future::Future<Output = Result<Vec<Workspace>, String>> + 'static {
        let workspaceStore = self.workspaceStore.clone();
        async move {
            workspaceStore.getAll().await.map_err(|error| error.to_string())
        }
    }

    /// Exposes only a local workspace item to the desktop file clipboard.
    pub fn copyWorkspaceFileToClipboard(&self, chatId: String, relativePath: String, cut: bool)
        -> impl std::future::Future<Output = Result<Option<i64>, String>> + 'static {
        let service = self.clone();
        async move {
            let relative = VfsPath::normalizeRelativePath(&relativePath)?;
            validateMutableEntryPath(&relative, service.boundWorkspace(&chatId).await?.is_some(), cut)?;
            let address = service.filePathForChat(&chatId, &relative).await?;
            let node = operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(service.runtimeStorageHost.clone()).identity()?.nodeId;
            let Some(path) = VfsPath::localPath(&address, Some(&node)) else { return Ok(None) };
            let context = service.toolHandler.getContext();
            let files = context.vfs()?;
            if files.isVirtualDirectory(path)? { return Ok(None); }
            let host = context.clipboardHost.as_ref().ok_or("Clipboard host is unavailable")?;
            host.setClipboardFile(&files.file(path)?, cut).await.map(Some).map_err(|error| error.to_string())
        }
    }

    /// Imports desktop file selections through the same VFS tools as tree mutations.
    pub fn pasteWorkspaceFiles(&self, chatId: String, relativePath: String, paths: Vec<String>, cut: bool)
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        async move {
            let relative = VfsPath::normalizeRelativePath(&relativePath)?;
            let directory = service.filePathForChat(&chatId, &relative).await?;
            let mut transfers = Vec::new();
            let mut destinations = std::collections::HashSet::new();
            for path in paths {
                let source = VfsPath::nativePathToVfs(&path)?;
                let name = source.rsplit('/').next().filter(|name| !name.is_empty()).ok_or("Missing clipboard file name")?;
                let destination = joinFilePath(&directory, name)?;
                let info = service.fileExists(&source).await?;
                if !info.exists { return Err(format!("File or folder no longer exists: {name}")); }
                if !destinations.insert(destination.clone()) || service.fileExists(&destination).await?.exists {
                    return Err(format!("A file or folder with this name already exists: {name}"));
                }
                transfers.push((source, destination, info.isDirectory));
            }
            for (source, destination, recursive) in transfers {
                service.fileTool(if cut { "move_file" } else { "copy_file" }, &[
                    ("source", &source), ("destination", &destination), ("recursive", &recursive.to_string()),
                ]).await?;
            }
            Ok(())
        }
    }

    /// Deletes, copies or moves an entry within the chat's workspace roots.
    #[allow(non_snake_case)]
    pub fn mutateWorkspaceFile(
        &self,
        chatId: String,
        operation: String,
        relativePath: String,
        destinationPath: Option<String>,
    )
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        async move {
            if !matches!(operation.as_str(), "delete" | "copy" | "move" | "createFile" | "createDirectory") {
                return Err("Unsupported workspace file operation".to_string());
            }
            let relativePath = VfsPath::normalizeRelativePath(&relativePath)?;
            let workspace = service.boundWorkspace(&chatId).await?;
            validateMutableEntryPath(&relativePath, workspace.is_some(), operation != "copy")?;
            let source = service.filePathForChat(&chatId, &relativePath).await?;
            if matches!(operation.as_str(), "createFile" | "createDirectory") {
                return service.createBrowserEntry(&source, operation == "createDirectory").await;
            }
            let info = service.fileExists(&source).await?;
            if !info.exists {
                return Err("File or folder no longer exists".to_string());
            }
            if operation == "delete" {
                return service.fileTool("delete_file", &[("path", &source), ("recursive", &info.isDirectory.to_string())]).await.map(|_| ());
            }
            let destinationRelative = VfsPath::normalizeRelativePath(
                destinationPath.as_deref().ok_or("Destination path is required")?,
            )?;
            validateMutableEntryPath(&destinationRelative, workspace.is_some(), true)?;
            let destination = service.filePathForChat(&chatId, &destinationRelative).await?;
            if service.fileExists(&destination).await?.exists {
                return Err("A file or folder with this name already exists".to_string());
            }
            service.fileTool(&format!("{operation}_file"), &[
                ("source", &source), ("destination", &destination), ("recursive", &info.isDirectory.to_string()),
            ]).await.map(|_| ())
        }
    }

    /// Creates an entry without intentionally replacing an existing file or directory.
    async fn createBrowserEntry(&self, path: &str, directory: bool) -> Result<(), String> {
        if self.fileExists(path).await?.exists {
            return Err("A file or folder with this name already exists".into());
        }
        if directory {
            self.fileTool("make_directory", &[("path", path), ("create_parents", "false")]).await?;
        } else {
            self.fileTool("write_file_binary", &[("path", path), ("base64Content", "")]).await?;
        }
        Ok(())
    }

    /// Creates or renames a directory at an explicit binding-browser VFS address.
    #[allow(non_snake_case)]
    pub fn mutateWorkspaceBindingDirectory(&self, operation: String, path: String, destinationPath: Option<String>)
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        async move {
            let path = service.bindingBrowserPath(&path)?;
            match operation.as_str() {
                "createDirectory" => service.createBrowserEntry(&path, true).await,
                "move" => {
                    let destination = service.bindingBrowserPath(destinationPath.as_deref().ok_or("Destination path is required")?)?;
                    let info = service.fileExists(&path).await?;
                    if !info.exists || !info.isDirectory { return Err("Folder no longer exists".into()); }
                    if service.fileExists(&destination).await?.exists { return Err("A file or folder with this name already exists".into()); }
                    service.fileTool("move_file", &[("source", &path), ("destination", &destination), ("recursive", "true")]).await.map(|_| ())
                }
                _ => Err("Unsupported binding directory operation".into()),
            }
        }
    }

    /// Reads a text file from a chat-bound workspace.
    #[allow(non_snake_case)]
    pub fn readWorkspaceTextFile(
        &self,
        chatId: String,
        relativePath: String,
    )
        -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let service = self.clone();
        async move {
            let filePath = service.previewFilePathForChat(&chatId, &relativePath).await?;
            service.readText(&filePath).await
        }
    }

    /// Reads a binary file from a chat-bound workspace as base64.
    #[allow(non_snake_case)]
    pub fn readWorkspaceFileBytes(
        &self,
        chatId: String,
        relativePath: String,
    )
        -> impl std::future::Future<Output = Result<WorkspaceFileBytes, String>> + 'static {
        let service = self.clone();
        async move {
            let filePath = service.previewFilePathForChat(&chatId, &relativePath).await?;
            let ToolResultData::BinaryFileContentData(bytes) = service.fileTool("read_file_binary", &[("path", &filePath)]).await? else {
                return Err("File tool returned invalid binary content".into());
            };
            Ok(WorkspaceFileBytes {
                base64Content: bytes.contentBase64,
            })
        }
    }

    /// Writes a text file into a chat-bound workspace.
    #[allow(non_snake_case)]
    pub fn writeWorkspaceTextFile(
        &self,
        chatId: String,
        relativePath: String,
        content: String,
    )
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        async move {
            service.writeWorkspaceFileBytes(chatId, relativePath, STANDARD.encode(content.as_bytes())).await
        }
    }

    /// Writes base64-decoded bytes into a chat-bound workspace file.
    #[allow(non_snake_case)]
    pub fn writeWorkspaceFileBytes(
        &self,
        chatId: String,
        relativePath: String,
        base64Content: String,
    )
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        async move {
            let filePath = service.previewFilePathForChat(&chatId, &relativePath).await?;
            service.fileTool("write_file_binary", &[("path", &filePath), ("base64Content", &base64Content)]).await.map(|_| ())
        }
    }

    /// Resolves chat context before using the common file opener.
    #[allow(non_snake_case)]
    pub fn openWorkspaceFile(&self, chatId: String, relativePath: String)
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let service = self.clone();
        async move {
            let path = service.previewFilePathForChat(&chatId, &relativePath).await?;
            service.openFile(path, None, None, false).await
        }
    }

    /// Builds the workspace-management summary for chat bindings and stored workspace folders.
    #[allow(non_snake_case)]
    pub fn workspaceManagementSummary(&self)
        -> impl std::future::Future<Output = Result<WorkspaceManagementSummary, String>> + 'static {
        let service = self.clone();
        async move {
            let chats = service
                .chatDao
                .getAllChatsDirectly().await
                .map_err(|error| error.to_string())?;
            let workspaceRootText = VfsPath::workspaceCollectionPath().to_string();
            let mut boundWorkspaceNames = std::collections::HashSet::new();
            let mut boundChatCount = 0i32;

            for chat in &chats {
                let Some(workspaceId) = chat.workspaceId.as_ref() else {
                    continue;
                };
                boundChatCount += 1;
                let Some(workspace) = service
                    .workspaceStore
                    .getById(workspaceId).await
                    .map_err(|error| error.to_string())?
                else {
                    continue;
                };
                for folder in &workspace.folders {
                    // Compare folder paths within the shared workspace namespace.
                    let path = VfsPath::splitNodePath(&folder.path)
                        .map_or(folder.path.as_str(), |(_, path)| path);
                    if let Some(name) = VfsPath::relativePath(&workspaceRootText, path)?
                        .filter(|name| !name.is_empty() && !name.contains('/'))
                    {
                        boundWorkspaceNames.insert(name);
                    }
                }
            }

            let mut unboundWorkspaces = Vec::new();
            for entry in service.runtimeStorageHost
                .list(WORKSPACE_DIR_PATH)
                .map_err(|error| error.to_string())?
            {
                if !entry.isDirectory {
                    continue;
                }
                let name = workspaceNameFromRuntimeStoragePath(&entry.path)?;
                if boundWorkspaceNames.contains(&name) {
                    continue;
                }
                unboundWorkspaces.push(WorkspaceManagementEntry {
                    fullPath: VfsPath::workspacePath(&name)?,
                    name,
                    size: entry.size,
                });
            }
            unboundWorkspaces.sort_by(|left, right| left.name.cmp(&right.name));

            Ok(WorkspaceManagementSummary {
                chatHistoryCount: chats.len() as i32,
                boundChatCount,
                workspaceRoot: workspaceRootText,
                unboundWorkspaces,
            })
        }
    }

    /// Deletes workspace folders that are not bound to any chat.
    #[allow(non_snake_case)]
    pub fn deleteUnboundWorkspaces(&self, workspaceNames: Vec<String>) -> impl std::future::Future<Output = Result<i32, String>> + 'static {
        let service = self.clone();
        async move {
            let inventory = service.workspaceSyncStore().inventory().await;
            let summary = service.workspaceManagementSummary().await?;
            let unboundNames = summary
                .unboundWorkspaces
                .into_iter()
                .map(|workspace| workspace.name)
                .collect::<std::collections::HashSet<_>>();
            let storage = service.runtimeStorageHost.clone();
            let mut deletedCount = 0i32;
            for workspaceName in workspaceNames {
                validateWorkspaceName(&workspaceName)?;
                if !unboundNames.contains(&workspaceName) {
                    return Err(format!(
                        "workspace is not an unbound runtime workspace: {workspaceName}"
                    ));
                }
                let path = format!("{WORKSPACE_DIR_PATH}/{workspaceName}");
                inventory.trackPaths(&[path.as_str()], || {
                    storage.delete(&path, true).map_err(|error| error.to_string())
                }).await?;
                deletedCount += 1;
            }
            Ok(deletedCount)
        }
    }

    /// Returns the named workspace bound to a chat.
    #[allow(non_snake_case)]
    async fn boundWorkspace(&self, chatId: &str) -> Result<Option<Workspace>, String> {
        let chat = self
            .chatDao
            .getChatById(chatId).await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        match chat.workspaceId {
            Some(id) => self.workspaceStore.getById(&id).await.map_err(|error| error.to_string()),
            None => Ok(None),
        }
    }

    /// Accepts resolved Markdown file addresses without changing tree mutation paths.
    #[allow(non_snake_case)]
    async fn previewFilePathForChat(&self, chatId: &str, path: &str) -> Result<String, String> {
        if VfsPath::splitNodePath(path).is_some() || path.trim().starts_with('/') {
            return VfsPath::normalizeAddress(path);
        }
        self.filePathForChat(chatId, path).await
    }

    /// Reuses the same persisted base as file tools when this chat has no workspace.
    #[allow(non_snake_case)]
    async fn filePathForChat(&self, chatId: &str, relativePath: &str) -> Result<String, String> {
        if let Some(workspace) = self.boundWorkspace(chatId).await? {
            return resolveWorkspaceRelativePath(&workspace, relativePath);
        }
        let manager =
            operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(
                self.runtimeStorageHost.clone(),
                self.runtimeSqliteHost.clone(),
                RuntimeStorePaths::default(),
            ).await
            .map_err(|error| error.to_string())?;
        let directory = manager.fileDirectoryForChat(chatId).await.map_err(|error| error.to_string())?;
        VfsPath::joinVfsPath(&directory, relativePath)
    }

    /// Executes through the existing file tools, including node routing and synchronization.
    async fn fileTool(&self, name: &str, parameters: &[(&str, &str)]) -> Result<ToolResultData, String> {
        let result = Box::pin(self.toolHandler.clone().executeTool(AITool {
            name: name.to_owned(),
            parameters: parameters.iter().map(|(name, value)| ToolParameter {
                name: (*name).to_owned(), value: (*value).to_owned(),
            }).collect(),
        })).await;
        match (result.success, result.error) {
            (true, _) => Ok(result.result),
            (false, Some(error)) => Err(error),
            (false, None) => Err("File tool failed without reporting an error".into()),
        }
    }

    /// Reads directory entries from the VFS on the addressed node.
    async fn listFiles(&self, path: &str) -> Result<Vec<FileEntry>, String> {
        match self.fileTool("list_files", &[("path", path)]).await? {
            ToolResultData::DirectoryListingData(listing) => Ok(listing.entries),
            _ => Err("File tool returned invalid directory entries".into()),
        }
    }

    /// Reads existence metadata without interpreting a foreign mount locally.
    async fn fileExists(&self, path: &str) -> Result<FileExistsData, String> {
        match self.fileTool("file_exists", &[("path", path)]).await? {
            ToolResultData::FileExistsData(info) => Ok(info),
            _ => Err("File tool returned invalid existence metadata".into()),
        }
    }

    /// Reads UTF-8 content through the same binary transport used by file previews.
    async fn readText(&self, path: &str) -> Result<String, String> {
        let ToolResultData::BinaryFileContentData(bytes) = self.fileTool("read_file_binary", &[("path", path)]).await? else {
            return Err("File tool returned invalid binary content".into());
        };
        String::from_utf8(STANDARD.decode(bytes.contentBase64).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())
    }

    /// Builds a mention on the mounted folder's addressed node using the preview file service.
    pub(crate) async fn workspaceMentionContent(&self, chatId: &str, relativePath: &str) -> Result<(String, String), String> {
        let path = self.filePathForChat(chatId, relativePath).await?;
        let info = self.fileExists(&path).await?;
        if !info.exists { return Err("工作区路径不存在".into()); }
        if info.isDirectory {
            let entries = self.listWorkspaceFiles(chatId.to_owned(), relativePath.to_owned()).await?;
            let text = if entries.is_empty() { "(empty)\n".to_owned() } else {
                entries.into_iter().map(|entry| format!("{} {}", if entry.isDirectory { "[DIR]" } else { "[FILE]" }, entry.name))
                    .collect::<Vec<_>>().join("\n")
            };
            Ok(("application/vnd.workspace-directory+plain".into(), format!(
                "Selected workspace directory: {relativePath}\nThis directory was referenced via @ mention.\n\nDirectory entries:\n{text}"
            )))
        } else {
            let text = self.readText(&path).await?;
            Ok(("text/plain".into(), format!(
                "Selected workspace file: {relativePath}\nThis file was referenced via @ mention.\n\nFile content:\n{text}"
            )))
        }
    }
}

/// Joins inside a mounted folder without losing its addressed node.
pub(crate) fn joinFilePath(path: &str, relative: &str) -> Result<String, String> {
    VfsPath::resolveAddress(Some(path), relative)
}

/// Resolves a workspace-relative path against one of the mounted folders.
fn resolveWorkspaceRelativePath(
    workspace: &Workspace,
    relativePath: &str,
) -> Result<String, String> {
    let relativePath = VfsPath::normalizeRelativePath(relativePath)?;
    if relativePath.is_empty() {
        return Err("workspace-relative path must include a folder name".to_string());
    }
    let (folderName, rest) = match relativePath.split_once('/') {
        Some((folderName, rest)) => (folderName, rest),
        None => (relativePath.as_str(), ""),
    };
    let folder = workspace
        .folderByName(folderName)
        .ok_or_else(|| format!("workspace folder not found: {folderName}"))?;
    joinFilePath(&folder.path, rest)
}

/// Joins two workspace-relative path segments.
#[allow(non_snake_case)]
fn joinRelativePath(parent: &str, child: &str) -> Result<String, String> {
    let parent = VfsPath::normalizeRelativePath(parent)?;
    let child = VfsPath::normalizeRelativePath(child)?;
    if parent.is_empty() {
        Ok(child)
    } else {
        Ok(format!("{parent}/{child}"))
    }
}

struct MentionWorkspaceSuggestion {
    entry: WorkspaceFileEntry,
    score: i32,
}

/// Scores one workspace entry against the active mention query.
#[allow(non_snake_case)]
fn scoreMentionWorkspaceEntry(
    relativePath: &str,
    displayName: &str,
    parentPath: &str,
    isDirectory: bool,
    query: &str,
) -> Option<i32> {
    let normalizedName = displayName.to_ascii_lowercase();
    let normalizedPath = relativePath.to_ascii_lowercase();
    let normalizedParentPath = parentPath.to_ascii_lowercase();
    let depth = relativePath
        .chars()
        .filter(|character| *character == '/')
        .count() as i32;

    if query.is_empty() {
        return Some(if isDirectory { depth } else { 20 + depth });
    }

    let baseScore = if normalizedName == query {
        0
    } else if normalizedPath == query {
        1
    } else if normalizedName.starts_with(query) {
        2
    } else if normalizedPath.starts_with(query) {
        3
    } else if normalizedParentPath.find(query).is_some() {
        4
    } else if normalizedName.find(query).is_some() {
        5
    } else if normalizedPath.find(query).is_some() {
        6
    } else {
        return None;
    };

    Some(if isDirectory {
        baseScore * 2
    } else {
        baseScore * 2 + 1
    })
}

/// Builds the parent path shown for a workspace mention suggestion.
#[allow(non_snake_case)]
fn parentRelativePath(relativePath: &str) -> String {
    relativePath
        .rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_default()
}

/// Reports whether a file name is suitable for text mention attachments.
#[allow(non_snake_case)]
fn isTextBasedFileName(fileName: &str) -> bool {
    let lower = fileName.to_ascii_lowercase();
    let extension = lower
        .rsplit_once('.')
        .map(|(_, extension)| extension)
        .unwrap_or("");
    matches!(
        extension,
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "kt"
            | "kts"
            | "java"
            | "js"
            | "jsx"
            | "ts"
            | "tsx"
            | "dart"
            | "py"
            | "json"
            | "json5"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "html"
            | "css"
            | "scss"
            | "gradle"
            | "properties"
            | "ini"
            | "csv"
            | "sh"
            | "bash"
            | "zsh"
            | "ps1"
            | "bat"
            | "cmd"
            | "c"
            | "cc"
            | "cpp"
            | "h"
            | "hpp"
            | "go"
            | "swift"
            | "sql"
            | "lock"
    ) || lower.find('.').is_none()
}

/// Extracts a workspace directory name from a runtime storage path.
#[allow(non_snake_case)]
fn workspaceNameFromRuntimeStoragePath(path: &str) -> Result<String, String> {
    let prefix = format!("{WORKSPACE_DIR_PATH}/");
    let relative = path
        .strip_prefix(&prefix)
        .ok_or_else(|| format!("runtime workspace entry is outside workspace root: {path}"))?;
    validateWorkspaceName(relative)?;
    Ok(relative.to_string())
}

/// Validates a single runtime workspace directory name.
#[allow(non_snake_case)]
fn validateWorkspaceName(workspaceName: &str) -> Result<(), String> {
    let trimmed = workspaceName.trim();
    if trimmed.is_empty() {
        return Err("workspace name is required".to_string());
    }
    if trimmed != workspaceName {
        return Err(format!("invalid workspace name: {workspaceName}"));
    }
    let mut segments = trimmed.split('/');
    let first = segments
        .next()
        .ok_or_else(|| "workspace name is required".to_string())?;
    if segments.next().is_some() {
        return Err(format!("invalid workspace name: {workspaceName}"));
    }
    if first == "." || first == ".." {
        return Err(format!("invalid workspace name: {workspaceName}"));
    }
    if first.chars().any(|character| character == '\\') {
        return Err(format!("invalid workspace name: {workspaceName}"));
    }
    Ok(())
}

/// Mounted folder roots are managed through workspace binding, not file actions.
fn validateMutableEntryPath(path: &str, bound: bool, modifying: bool) -> Result<(), String> {
    if path.is_empty() || (bound && modifying && !path.contains('/')) {
        return Err("Workspace roots cannot be renamed, deleted or replaced".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod file_mutation_tests {
    use super::*;

    #[test]
    fn protects_roots_but_allows_files_and_root_copies() {
        assert!(validateMutableEntryPath("", false, true).is_err());
        assert!(validateMutableEntryPath("project", true, true).is_err());
        assert!(validateMutableEntryPath("project", true, false).is_ok());
        assert!(validateMutableEntryPath("project/file.txt", true, true).is_ok());
        assert!(validateMutableEntryPath("file.txt", false, true).is_ok());
    }

}
