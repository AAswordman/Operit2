use arc_swap::{ArcSwap, ArcSwapOption};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use operit_host_api::FindFilesRequest;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ui::features::chat::webview::workspace::process::GitIgnoreFilter::GitIgnoreFilter;
use operit_host_api::HostManager::HostManager;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::AIToolHook::AIToolHook;
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::AITool;

/// Snapshot data belongs to the workspace and is excluded from its own captures.
const BACKUP_DIR_NAME: &str = ".operit/backups";
const OBJECTS_DIR_NAME: &str = "objects";
const STATE_FILE_NAME: &str = "state.json";

const WORKSPACE_MUTATING_TOOLS: [&str; 9] = [
    "apply_file",
    "create_file",
    "edit_file",
    "write_file",
    "write_file_binary",
    "move_file",
    "delete_file",
    "copy_file",
    "make_directory",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFileChange {
    pub path: String,
    pub changeType: ChangeType,
    pub changedLines: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeType {
    ADDED,
    DELETED,
    MODIFIED,
}

/// One changed file in the retained turn; `None` means the file was absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TurnFileSnapshot {
    before: Option<String>,
    after: Option<String>,
}

/// The only snapshot kept for a chat: the most recent turn that touched files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WorkspaceTurnSnapshot {
    turnTimestamp: i64,
    workspacePath: String,
    files: BTreeMap<String, TurnFileSnapshot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceRewindOutcome {
    Restored,
    NoRestoreNeeded,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RewindAvailability {
    Unavailable,
    NoRestoreNeeded,
    UseSnapshot,
}

/// Only the latest editing turn can be restored; later turns without edits
/// need no restore, and older turns have already been discarded.
fn rewindAvailability(turnTimestamp: i64, messageTimestamp: i64) -> RewindAvailability {
    if messageTimestamp < turnTimestamp {
        RewindAvailability::Unavailable
    } else if messageTimestamp > turnTimestamp {
        RewindAvailability::NoRestoreNeeded
    } else {
        RewindAvailability::UseSnapshot
    }
}

#[derive(Clone)]
pub struct WorkspaceBackupManager {
    context: HostManager,
}

#[derive(Clone, Default)]
struct CapturedPaths {
    files: BTreeMap<String, Capture>,
    objects: BTreeMap<String, Arc<[u8]>>,
}

#[derive(Clone, Default)]
struct WorkspaceToolHookState {
    before: CapturedPaths,
    affectedPaths: BTreeSet<String>,
    gitignoreRules: Option<Vec<String>>,
}

type BackupWrite = Arc<dyn Fn() + Send + Sync>;
type BackupScopeKey = (usize, String);

#[derive(Default)]
struct BackupWrites {
    draining: bool,
    pending: Vec<BackupWrite>,
}

type BackupWriter = ArcSwap<BackupWrites>;
static BACKUP_WRITERS: ArcSwapOption<BTreeMap<BackupScopeKey, Weak<BackupWriter>>> =
    ArcSwapOption::const_empty();

/// Queues a filesystem mutation. The first submitter drains accepted work in order.
fn enqueueBackupWrite(key: BackupScopeKey, write: BackupWrite) {
    let candidate = Arc::new(BackupWriter::from_pointee(BackupWrites::default()));
    let mut writer = candidate.clone();
    BACKUP_WRITERS.rcu(|current| {
        let mut next = current.as_deref().cloned().unwrap_or_default();
        next.retain(|_, entry| entry.strong_count() > 0);
        writer = next.get(&key).and_then(Weak::upgrade).unwrap_or_else(|| candidate.clone());
        next.insert(key.clone(), Arc::downgrade(&writer));
        Some(Arc::new(next))
    });
    let before = writer.rcu(|current| {
        let mut pending = current.pending.clone();
        pending.push(write.clone());
        BackupWrites { draining: true, pending }
    });
    if before.draining {
        return;
    }
    loop {
        let batch = writer.rcu(|current| BackupWrites {
            draining: !current.pending.is_empty(),
            pending: Vec::new(),
        });
        if batch.pending.is_empty() {
            return;
        }
        for write in &batch.pending {
            write();
        }
    }
}

pub struct WorkspaceToolHookSession {
    id: String,
    manager: WorkspaceBackupManager,
    workspacePath: String,
    messageTimestamp: i64,
    chatScopeId: Option<String>,
    closed: AtomicBool,
    state: ArcSwapOption<WorkspaceToolHookState>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Capture {
    Absent,
    Present(String),
    Unknown,
}

/// The hook-registry surface needed to unregister one workspace hook session.
pub trait ToolHookRegistry {
    #[allow(non_snake_case)]
    fn removeToolHook(&mut self, hookId: &str);
}

impl ToolHookRegistry for AIToolHandler {
    /// Removes the exact turn's hook from the shared handler.
    fn removeToolHook(&mut self, hookId: &str) {
        AIToolHandler::removeToolHook(self, hookId);
    }
}

/// Owns one registration shared with the chat's explicit cancellation path.
pub struct WorkspaceToolHookRegistration<R: ToolHookRegistry> {
    session: ArcSwapOption<(Arc<WorkspaceToolHookSession>, R)>,
}

impl<R: ToolHookRegistry> std::fmt::Debug for WorkspaceToolHookRegistration<R> {
    /// Keeps runtime diagnostics independent of the tool handler's internal state.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("WorkspaceToolHookRegistration").finish_non_exhaustive()
    }
}

impl<R: ToolHookRegistry> WorkspaceToolHookRegistration<R> {
    /// Unregisters and finalizes once, serializing concurrent completion and cancellation.
    pub fn close(&self) {
        if let Some(registration) = self.session.swap(None) {
            // Only this swap can obtain the sole owning reference.
            let (session, mut handler) = Arc::into_inner(registration)
                .expect("workspace hook registration has no other owners");
            handler.removeToolHook(session.hookId());
            session.close();
        }
    }
}

/// Carries cleanup ownership through preparation, queued dispatch and stream collection.
pub struct WorkspaceToolHookDropGuard<R: ToolHookRegistry> {
    pub registration: Arc<WorkspaceToolHookRegistration<R>>,
}

impl<R: ToolHookRegistry> WorkspaceToolHookDropGuard<R> {
    /// Binds the session and its registry before any asynchronous handoff.
    pub fn new(session: Option<Arc<WorkspaceToolHookSession>>, handler: R) -> Self {
        Self {
            registration: Arc::new(WorkspaceToolHookRegistration {
                session: ArcSwapOption::from_pointee(session.map(|session| (session, handler))),
            }),
        }
    }
}

impl<R: ToolHookRegistry> Drop for WorkspaceToolHookDropGuard<R> {
    /// Cleans up even when a scheduler drops the closure or an unpolled future.
    fn drop(&mut self) {
        self.registration.close();
    }
}

impl WorkspaceBackupManager {
    pub fn new(context: HostManager) -> Self {
        Self { context }
    }

    #[allow(non_snake_case)]
    pub fn getInstance(context: HostManager) -> Self {
        Self::new(context)
    }

    #[allow(non_snake_case)]
    pub fn createWorkspaceToolHookSession(
        &self,
        workspacePath: String,
        messageTimestamp: i64,
        chatId: Option<String>,
    ) -> Arc<WorkspaceToolHookSession> {
        Arc::new(WorkspaceToolHookSession {
            // Unique per session: continuation turns reuse the user message
            // timestamp, and `addToolHook` deduplicates by hook id, so a shared
            // id would keep a stale hook registered instead of the new one.
            id: format!(
                "workspace-backup-{}-{messageTimestamp}-{}",
                normalizeChatScope(chatId.as_deref()),
                uuid::Uuid::new_v4()
            ),
            manager: self.clone(),
            workspacePath,
            messageTimestamp,
            chatScopeId: chatId,
            closed: AtomicBool::new(false),
            state: ArcSwapOption::from_pointee(WorkspaceToolHookState::default()),
        })
    }

    /// Returns `None` when this message's workspace snapshot is no longer kept.
    #[allow(non_snake_case)]
    pub fn previewChangesForMessage(
        &self,
        workspacePath: String,
        messageTimestamp: i64,
        chatId: Option<String>,
    ) -> Option<Vec<WorkspaceFileChange>> {
        let vfs = self.vfs();
        let snapshot = self.loadTurnSnapshot(&vfs, &workspacePath, chatId.as_deref());
        let turnTimestamp = snapshot
            .as_ref()
            .map(|snapshot| snapshot.turnTimestamp)
            .unwrap_or(0);
        match rewindAvailability(turnTimestamp, messageTimestamp) {
            RewindAvailability::Unavailable => None,
            RewindAvailability::NoRestoreNeeded => Some(Vec::new()),
            RewindAvailability::UseSnapshot => {
                let snapshot = snapshot?;
                if snapshot.workspacePath != normalizeWorkspacePath(&workspacePath) {
                    return None;
                }
                Some(self.changesFromSnapshot(&vfs, chatId.as_deref(), &snapshot))
            }
        }
    }

    /// Restores the retained turn, or reports why no workspace restore happened.
    #[allow(non_snake_case)]
    pub fn restoreWorkspaceForMessage(
        &self,
        workspacePath: String,
        messageTimestamp: i64,
        chatId: Option<String>,
    ) -> WorkspaceRewindOutcome {
        let vfs = self.vfs();
        let snapshot = self.loadTurnSnapshot(&vfs, &workspacePath, chatId.as_deref());
        let turnTimestamp = snapshot
            .as_ref()
            .map(|snapshot| snapshot.turnTimestamp)
            .unwrap_or(0);
        match rewindAvailability(turnTimestamp, messageTimestamp) {
            RewindAvailability::Unavailable => return WorkspaceRewindOutcome::Unavailable,
            RewindAvailability::NoRestoreNeeded => {
                return WorkspaceRewindOutcome::NoRestoreNeeded
            }
            RewindAvailability::UseSnapshot => {}
        }
        let Some(snapshot) = snapshot else {
            return WorkspaceRewindOutcome::NoRestoreNeeded;
        };
        if snapshot.workspacePath != normalizeWorkspacePath(&workspacePath) {
            return WorkspaceRewindOutcome::Unavailable;
        }

        let objectsDir = self.objectsDir(&workspacePath, chatId.as_deref());
        let mut filesToWrite = Vec::new();
        let mut filesToDelete = Vec::new();
        for (path, entry) in &snapshot.files {
            let targetPath = joinPath(&workspacePath, path);
            match &entry.before {
                Some(hash) => {
                    let Ok(bytes) = vfs.readFileBytes(&joinPath(&objectsDir, hash)) else {
                        return WorkspaceRewindOutcome::Unavailable;
                    };
                    filesToWrite.push((targetPath, bytes));
                }
                None => filesToDelete.push(targetPath),
            }
        }
        for (targetPath, bytes) in filesToWrite {
            if let Some((parent, _)) = targetPath.rsplit_once('/') {
                if !parent.is_empty() {
                    ensureDirectory(&vfs, parent);
                }
            }
            let _ = vfs.writeFileBytes(&targetPath, &bytes);
        }
        for targetPath in filesToDelete {
            let _ = vfs.deleteFile(&targetPath, false);
        }

        // Leave a watermark only if this is still the retained snapshot.
        let manager = self.clone();
        let key = self.backupScopeKey(&workspacePath, chatId.as_deref());
        enqueueBackupWrite(key, Arc::new(move || {
            let current = manager.loadTurnSnapshot(&vfs, &workspacePath, chatId.as_deref());
            if current.as_ref() == Some(&snapshot) {
                let watermark = WorkspaceTurnSnapshot {
                    turnTimestamp: snapshot.turnTimestamp,
                    workspacePath: snapshot.workspacePath.clone(),
                    files: BTreeMap::new(),
                };
                if manager.saveTurnSnapshot(&vfs, chatId.as_deref(), &watermark).is_ok() {
                    manager.removeUnusedObjects(&vfs, &objectsDir, &snapshot, &watermark);
                }
            }
        }));
        WorkspaceRewindOutcome::Restored
    }

    /// Drops all retained snapshot data owned by one chat.
    #[allow(non_snake_case)]
    pub fn deleteChatState(&self, workspacePath: String, chatId: Option<String>) {
        let vfs = self.vfs();
        let dir = self.chatBackupDir(&workspacePath, chatId.as_deref());
        enqueueBackupWrite(self.backupScopeKey(&workspacePath, chatId.as_deref()), Arc::new(move || {
            let _ = vfs.deleteFile(&dir, true);
        }));
    }

    /// Identifies a chat's backup files within their owning storage namespace.
    fn backupScopeKey(&self, workspacePath: &str, chatId: Option<&str>) -> BackupScopeKey {
        let root = self.context.runtimeStorageHost.as_ref()
            .map(|storage| Arc::as_ptr(storage) as *const () as usize)
            .expect("workspace backup requires runtime storage");
        (root, self.chatBackupDir(workspacePath, chatId))
    }

    fn vfs(&self) -> VisualFileSystem {
        self.context.vfs().expect("VFS must be configured for WorkspaceBackupManager")
    }

    fn chatBackupDir(&self, workspacePath: &str, chatId: Option<&str>) -> String {
        joinPath(
            &joinPath(workspacePath, BACKUP_DIR_NAME),
            &normalizeChatScope(chatId),
        )
    }

    fn objectsDir(&self, workspacePath: &str, chatId: Option<&str>) -> String {
        joinPath(&self.chatBackupDir(workspacePath, chatId), OBJECTS_DIR_NAME)
    }

    fn statePath(&self, workspacePath: &str, chatId: Option<&str>) -> String {
        joinPath(&self.chatBackupDir(workspacePath, chatId), STATE_FILE_NAME)
    }

    fn loadTurnSnapshot(
        &self,
        vfs: &VisualFileSystem,
        workspacePath: &str,
        chatId: Option<&str>,
    ) -> Option<WorkspaceTurnSnapshot> {
        let content = vfs.readFile(&self.statePath(workspacePath, chatId)).ok()?;
        if content.trim().is_empty() {
            return None;
        }
        serde_json::from_str(&content).ok()
    }

    /// Publishes a snapshot after every referenced object has been stored.
    fn saveTurnSnapshot(
        &self,
        vfs: &VisualFileSystem,
        chatId: Option<&str>,
        snapshot: &WorkspaceTurnSnapshot,
    ) -> Result<(), String> {
        let content = serde_json::to_string(snapshot).map_err(|error| error.to_string())?;
        vfs.writeFile(&self.statePath(&snapshot.workspacePath, chatId), &content, false)
    }

    /// Reads the workspace configuration lazily without changing the retained snapshot.
    fn beginTurn(&self, vfs: &VisualFileSystem, workspacePath: &str) -> Option<Vec<String>> {
        let workspace = vfs.fileExists(workspacePath).ok()?;
        (workspace.exists && workspace.isDirectory)
            .then(|| self.loadGitignoreRulesProvider(vfs, workspacePath))
    }

    /// Persists the closed turn and retires only objects absent from the committed manifest.
    fn finalizeTurn(
        &self,
        vfs: VisualFileSystem,
        chatId: Option<String>,
        snapshot: WorkspaceTurnSnapshot,
        before: CapturedPaths,
        after: CapturedPaths,
    ) {
        let manager = self.clone();
        let key = self.backupScopeKey(&snapshot.workspacePath, chatId.as_deref());
        enqueueBackupWrite(key, Arc::new(move || {
            let chatId = chatId.as_deref();
            let previous = manager.loadTurnSnapshot(&vfs, &snapshot.workspacePath, chatId);
            if previous.as_ref().is_some_and(|previous| previous.turnTimestamp > snapshot.turnTimestamp) {
                return;
            }
            let objectsDir = manager.objectsDir(&snapshot.workspacePath, chatId);
            ensureDirectory(&vfs, &objectsDir);
            for hash in snapshotHashes(&snapshot) {
                let target = joinPath(&objectsDir, hash);
                if vfs.fileExists(&target).is_ok_and(|info| info.exists) {
                    continue;
                }
                let bytes = before.objects.get(hash).or_else(|| after.objects.get(hash))
                    .expect("retained hashes come from captured objects");
                if let Err(error) = vfs.writeFileBytes(&target, bytes) {
                    operit_util::AppLogger::AppLogger::e("WorkspaceBackupManager", &error);
                    return;
                }
            }
            match manager.saveTurnSnapshot(&vfs, chatId, &snapshot) {
                Ok(()) => {
                    if let Some(previous) = previous {
                        manager.removeUnusedObjects(&vfs, &objectsDir, &previous, &snapshot);
                    }
                }
                Err(error) => { operit_util::AppLogger::AppLogger::e("WorkspaceBackupManager", &error); }
            }
        }));
    }

    /// Removes objects superseded by a successful commit after checking current references.
    fn removeUnusedObjects(
        &self,
        vfs: &VisualFileSystem,
        objectsDir: &str,
        previous: &WorkspaceTurnSnapshot,
        current: &WorkspaceTurnSnapshot,
    ) {
        let retained = snapshotHashes(current);
        for hash in snapshotHashes(previous).difference(&retained) {
            let _ = vfs.deleteFile(&joinPath(objectsDir, hash), false);
        }
    }

    /// Captures one affected path; the first capture of a file wins in a turn.
    fn capturePath(
        &self,
        vfs: &VisualFileSystem,
        workspacePath: &str,
        targetPath: &str,
        gitignoreRules: &[String],
        captures: &mut CapturedPaths,
    ) {
        let normalizedTargetPath = targetPath.trim().trim_end_matches('/');
        let Some(relativeTarget) = makeRelativePath(workspacePath, normalizedTargetPath) else {
            return;
        };
        let Ok(existsData) = vfs.fileExists(normalizedTargetPath) else {
            return;
        };
        if !existsData.exists {
            return;
        }
        if existsData.isDirectory {
            for childPath in self.listWorkspaceTextFilesUnderPathProvider(
                vfs,
                workspacePath,
                normalizedTargetPath,
                gitignoreRules,
            ) {
                let Some(relativeChildPath) = makeRelativePath(workspacePath, &childPath) else {
                    continue;
                };
                if captures.files.contains_key(&relativeChildPath) {
                    continue;
                }
                captureFile(vfs, &childPath, relativeChildPath, captures);
            }
            return;
        }
        if relativeTarget.is_empty() {
            return;
        }
        let fileName = relativeTarget.rsplit('/').next().unwrap_or(&relativeTarget);
        if !isTextBasedFileName(fileName)
            || GitIgnoreFilter::shouldIgnore(&relativeTarget, fileName, false, gitignoreRules)
        {
            return;
        }
        if captures.files.contains_key(&relativeTarget) {
            return;
        }
        captureFile(vfs, normalizedTargetPath, relativeTarget, captures);
    }

    fn listWorkspaceTextFilesUnderPathProvider(
        &self,
        vfs: &VisualFileSystem,
        workspacePath: &str,
        startPath: &str,
        gitignoreRules: &[String],
    ) -> Vec<String> {
        let Ok(allFiles) = vfs.findFiles(FindFilesRequest {
            path: startPath.to_string(),
            pattern: "*".to_string(),
            maxDepth: -1,
            usePathPattern: false,
            caseInsensitive: false,
        }) else {
            return Vec::new();
        };

        allFiles
            .into_iter()
            .filter(|fullPath| {
                let Some(relative) = makeRelativePath(workspacePath, fullPath) else {
                    return false;
                };
                if relative.is_empty() {
                    return false;
                }
                let fileName = relative.rsplit('/').next().unwrap_or(relative.as_str());
                isTextBasedFileName(fileName)
                    && !GitIgnoreFilter::shouldIgnore(&relative, fileName, false, gitignoreRules)
            })
            .collect()
    }

    fn loadGitignoreRulesProvider(
        &self,
        vfs: &VisualFileSystem,
        workspacePath: &str,
    ) -> Vec<String> {
        let gitignorePath = joinPath(workspacePath, ".gitignore");
        match vfs.readFile(&gitignorePath) {
            Ok(content) if !content.trim().is_empty() => {
                GitIgnoreFilter::buildRulesFromContent(&content)
            }
            _ => GitIgnoreFilter::defaultRules(),
        }
    }

    fn changesFromSnapshot(
        &self,
        vfs: &VisualFileSystem,
        chatId: Option<&str>,
        snapshot: &WorkspaceTurnSnapshot,
    ) -> Vec<WorkspaceFileChange> {
        let objectsDir = self.objectsDir(&snapshot.workspacePath, chatId);
        let mut changes = Vec::new();
        for (path, entry) in &snapshot.files {
            match (&entry.before, &entry.after) {
                (Some(before), Some(after)) => {
                    let changedLines = self.estimateChangedLinesBetweenHashesProvider(
                        vfs, &objectsDir, after, before,
                    );
                    if changedLines > 0 {
                        changes.push(WorkspaceFileChange {
                            path: path.clone(),
                            changeType: ChangeType::MODIFIED,
                            changedLines,
                        });
                    }
                }
                (Some(before), None) => {
                    changes.push(WorkspaceFileChange {
                        path: path.clone(),
                        changeType: ChangeType::ADDED,
                        changedLines: self.estimateLineCountFromHashProvider(
                            vfs, &objectsDir, before,
                        ),
                    });
                }
                (None, Some(after)) => {
                    changes.push(WorkspaceFileChange {
                        path: path.clone(),
                        changeType: ChangeType::DELETED,
                        changedLines: self.estimateLineCountFromHashProvider(
                            vfs, &objectsDir, after,
                        ),
                    });
                }
                (None, None) => {}
            }
        }
        changes.sort_by(|left, right| left.path.cmp(&right.path));
        changes
    }

    fn readTextFromObjectHashProvider(
        &self,
        vfs: &VisualFileSystem,
        objectsDir: &str,
        hash: &str,
    ) -> Option<String> {
        let bytes = vfs.readFileBytes(&joinPath(objectsDir, hash)).ok()?;
        String::from_utf8(bytes).ok()
    }

    fn estimateLineCountFromHashProvider(
        &self,
        vfs: &VisualFileSystem,
        objectsDir: &str,
        hash: &str,
    ) -> i32 {
        let Some(text) = self.readTextFromObjectHashProvider(vfs, objectsDir, hash) else {
            return 0;
        };
        normalizeTextLinesForDiff(&text).len() as i32
    }

    fn estimateChangedLinesBetweenHashesProvider(
        &self,
        vfs: &VisualFileSystem,
        objectsDir: &str,
        currentHash: &str,
        targetHash: &str,
    ) -> i32 {
        if currentHash == targetHash {
            return 0;
        }
        let Some(currentText) = self.readTextFromObjectHashProvider(vfs, objectsDir, currentHash)
        else {
            return 0;
        };
        let Some(targetText) = self.readTextFromObjectHashProvider(vfs, objectsDir, targetHash)
        else {
            return 0;
        };
        estimateChangedLines(&currentText, &targetText)
    }
}

impl WorkspaceToolHookSession {
    #[allow(non_snake_case)]
    pub fn hookId(&self) -> &str {
        &self.id
    }

    /// Takes the session once and captures after-state before queuing persistence.
    pub fn close(&self) {
        let Some(state) = self.state.swap(None) else { return; };
        self.closed.store(true, Ordering::SeqCst);
        let Some(gitignoreRules) = &state.gitignoreRules else { return; };
        let vfs = self.manager.vfs();
        let mut after = CapturedPaths::default();
        for path in &state.affectedPaths {
            self.manager.capturePath(&vfs, &self.workspacePath, path, gitignoreRules, &mut after);
        }
        let snapshot = WorkspaceTurnSnapshot {
            turnTimestamp: self.messageTimestamp,
            workspacePath: normalizeWorkspacePath(&self.workspacePath),
            files: mergeTurnFiles(&state.before.files, &after.files),
        };
        self.manager.finalizeTurn(vfs, self.chatScopeId.clone(), snapshot, state.before.clone(), after);
    }
}

impl AIToolHook for WorkspaceToolHookSession {
    /// Identifies this turn's hook registration.
    fn id(&self) -> &str {
        &self.id
    }

    /// Reads before-state before the tool can mutate files, then atomically merges the capture.
    fn onToolExecutionStarted(&self, tool: &AITool) {
        if !isWorkspaceMutatingTool(&tool.name) {
            return;
        }
        let affectedPaths = extractWorkspaceAffectedPaths(tool, &self.workspacePath);
        if affectedPaths.is_empty() {
            return;
        }
        let Some(previous) = self.state.load_full() else { return; };
        let vfs = self.manager.vfs();
        let Some(rules) = previous.gitignoreRules.clone()
            .or_else(|| self.manager.beginTurn(&vfs, &self.workspacePath)) else { return; };
        let mut before = CapturedPaths::default();
        for path in &affectedPaths {
            if !isCoveredByAffectedPath(&previous.affectedPaths, path) {
                self.manager.capturePath(&vfs, &self.workspacePath, path, &rules, &mut before);
            }
        }

        self.state.rcu(|current| {
            let mut next = current.as_deref()?.clone();
            for (path, capture) in &before.files {
                if isCoveredByAffectedPath(&next.affectedPaths, &joinPath(&self.workspacePath, path))
                    || next.before.files.contains_key(path) {
                    continue;
                }
                if let Capture::Present(hash) = capture {
                    next.before.objects.entry(hash.clone()).or_insert_with(|| before.objects[hash].clone());
                }
                next.before.files.insert(path.clone(), capture.clone());
            }
            next.affectedPaths.extend(affectedPaths.iter().cloned());
            next.gitignoreRules.get_or_insert_with(|| rules.clone());
            Some(Arc::new(next))
        });
    }

    /// Adds successful tool paths only while the initialized session remains open.
    fn onToolExecutionResult(&self, tool: &AITool, result: &ToolResult) {
        if !result.success || !isWorkspaceMutatingTool(&tool.name) {
            return;
        }
        let affectedPaths = extractWorkspaceAffectedPaths(tool, &self.workspacePath);
        if affectedPaths.is_empty() {
            return;
        }
        self.state.rcu(|current| {
            let current = current.as_ref()?;
            if current.gitignoreRules.is_none() {
                return Some(current.clone());
            }
            let mut next = (**current).clone();
            next.affectedPaths.extend(affectedPaths.iter().cloned());
            Some(Arc::new(next))
        });
    }
}

/// Captures bytes without writing backup files or overwriting an earlier capture.
fn captureFile(vfs: &VisualFileSystem, path: &str, relative: String, captures: &mut CapturedPaths) {
    let capture = match vfs.readFileBytes(path) {
        Ok(bytes) => {
            let hash = format!("{:x}", Sha256::digest(&bytes));
            captures.objects.entry(hash.clone()).or_insert_with(|| Arc::from(bytes));
            Capture::Present(hash)
        }
        Err(_) => Capture::Unknown,
    };
    captures.files.insert(relative, capture);
}

/// Collects the object hashes referenced by the snapshot's before and after records.
fn snapshotHashes(snapshot: &WorkspaceTurnSnapshot) -> BTreeSet<&str> {
    snapshot.files.values()
        .flat_map(|entry| [entry.before.as_deref(), entry.after.as_deref()])
        .flatten().collect()
}

fn isWorkspaceMutatingTool(toolName: &str) -> bool {
    WORKSPACE_MUTATING_TOOLS.contains(&toolName)
}

/// Reports whether this path or one of its ancestors was already touched in the
/// current turn, so a later tool cannot overwrite the original before-state.
fn isCoveredByAffectedPath(affectedPaths: &BTreeSet<String>, path: &str) -> bool {
    if affectedPaths.contains(path) {
        return true;
    }
    let mut current = path;
    while let Some((parent, _)) = current.rsplit_once('/') {
        if affectedPaths.contains(parent) {
            return true;
        }
        current = parent;
    }
    false
}

fn extractWorkspaceAffectedPaths(tool: &AITool, workspacePath: &str) -> Vec<String> {
    let mut result = Vec::<String>::new();
    match tool.name.as_str() {
        "apply_file" | "create_file" | "edit_file" | "delete_file" | "write_file"
        | "write_file_binary" | "make_directory" => {
            collectWorkspacePath(&mut result, toolParam(tool, "path"), workspacePath);
        }
        "move_file" => {
            collectWorkspacePath(&mut result, toolParam(tool, "source"), workspacePath);
            collectWorkspacePath(&mut result, toolParam(tool, "destination"), workspacePath);
        }
        "copy_file" => {
            collectWorkspacePath(&mut result, toolParam(tool, "source"), workspacePath);
            collectWorkspacePath(&mut result, toolParam(tool, "destination"), workspacePath);
        }
        _ => {}
    }
    result
}

fn toolParam<'a>(tool: &'a AITool, name: &str) -> Option<&'a str> {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.as_str())
}

fn collectWorkspacePath(result: &mut Vec<String>, path: Option<&str>, workspacePath: &str) {
    let Some(rawPath) = path else {
        return;
    };
    let normalizedPath = rawPath.trim().trim_end_matches('/').to_string();
    if normalizedPath.is_empty() {
        return;
    }
    let normalizedPath = if makeRelativePath(workspacePath, &normalizedPath).is_none()
        && !startsWithAbsoluteRoot(&normalizedPath)
    {
        joinPath(workspacePath, &normalizedPath)
    } else {
        normalizedPath
    };
    if makeRelativePath(workspacePath, &normalizedPath).is_some() {
        result.push(normalizedPath);
    }
}

fn startsWithAbsoluteRoot(path: &str) -> bool {
    let normalized = GitIgnoreFilter::normalizePath(path);
    normalized.starts_with('/') || normalized.as_bytes().get(1) == Some(&b':')
}

fn ensureDirectory(vfs: &VisualFileSystem, path: &str) {
    let _ = vfs.makeDirectory(path, true);
}

fn normalizeChatScope(chatId: Option<&str>) -> String {
    let raw = chatId.unwrap_or("").trim();
    if raw.is_empty() {
        return "__default__".to_string();
    }
    raw.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn normalizeWorkspacePath(path: &str) -> String {
    GitIgnoreFilter::normalizePath(path)
        .trim_end_matches('/')
        .to_string()
}

fn joinPath(parent: &str, child: &str) -> String {
    let parent = GitIgnoreFilter::normalizePath(parent);
    let child = GitIgnoreFilter::normalizePath(child)
        .trim_start_matches('/')
        .to_string();
    if parent.is_empty() {
        format!("/{child}")
    } else if parent == "/" {
        format!("/{child}")
    } else {
        format!("{}/{}", parent.trim_end_matches('/'), child)
    }
}

fn makeRelativePath(root: &str, fullPath: &str) -> Option<String> {
    let normalizedRoot = normalizeWorkspacePath(root);
    if normalizedRoot.is_empty() {
        return None;
    }
    let normalizedFullPath = GitIgnoreFilter::normalizePath(fullPath);
    makeRelativePathForNormalizedRoot(&normalizedRoot, &normalizedFullPath)
}

fn makeRelativePathForNormalizedRoot(root: &str, fullPath: &str) -> Option<String> {
    if fullPath == root {
        return Some(String::new());
    }
    let prefix = format!("{root}/");
    if !fullPath.starts_with(&prefix) {
        return None;
    }
    Some(fullPath[prefix.len()..].trim_start_matches('/').to_string())
}

/// Keeps only real changes and never restores files whose capture failed.
fn mergeTurnFiles(
    beforeFiles: &BTreeMap<String, Capture>,
    afterFiles: &BTreeMap<String, Capture>,
) -> BTreeMap<String, TurnFileSnapshot> {
    let mut files = BTreeMap::new();
    for path in beforeFiles
        .keys()
        .chain(afterFiles.keys())
        .collect::<BTreeSet<_>>()
    {
        let before = beforeFiles.get(path).cloned().unwrap_or(Capture::Absent);
        let after = afterFiles.get(path).cloned().unwrap_or(Capture::Absent);
        if before == after {
            continue;
        }
        let (before, after) = match (before, after) {
            (Capture::Present(before), Capture::Present(after)) => (Some(before), Some(after)),
            (Capture::Present(before), Capture::Absent) => (Some(before), None),
            (Capture::Absent, Capture::Present(after)) => (None, Some(after)),
            _ => continue,
        };
        files.insert(path.clone(), TurnFileSnapshot { before, after });
    }
    files
}

fn normalizeTextLinesForDiff(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| line.to_string())
        .collect()
}

fn estimateChangedLines(beforeText: &str, afterText: &str) -> i32 {
    if beforeText == afterText {
        return 0;
    }
    let beforeLines = normalizeTextLinesForDiff(beforeText);
    let afterLines = normalizeTextLinesForDiff(afterText);
    let common = longestCommonSubsequenceLength(&beforeLines, &afterLines);
    let deleted = beforeLines.len().saturating_sub(common);
    let inserted = afterLines.len().saturating_sub(common);
    deleted.max(inserted) as i32
}

fn longestCommonSubsequenceLength(left: &[String], right: &[String]) -> usize {
    if left.is_empty() || right.is_empty() {
        return 0;
    }
    let mut previous = vec![0usize; right.len() + 1];
    let mut current = vec![0usize; right.len() + 1];
    for leftLine in left {
        for (rightIndex, rightLine) in right.iter().enumerate() {
            current[rightIndex + 1] = if leftLine == rightLine {
                previous[rightIndex] + 1
            } else {
                previous[rightIndex + 1].max(current[rightIndex])
            };
        }
        std::mem::swap(&mut previous, &mut current);
        current.fill(0);
    }
    previous[right.len()]
}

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
    ) || !lower.contains('.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_tools::ToolExecutionManager::ToolParameter;

    struct BackupFixture {
        root: std::path::PathBuf,
        manager: WorkspaceBackupManager,
    }

    impl BackupFixture {
        fn new() -> Self {
            let root = std::env::temp_dir()
                .join(format!("operit-workspace-backup-{}", uuid::Uuid::new_v4()));
            let runtime = root.join("runtime");
            let workspaces = root.join("workspaces");
            std::fs::create_dir_all(&runtime).unwrap();
            std::fs::create_dir_all(&workspaces).unwrap();
            let context = HostManager {
                fileSystemHost: Some(Arc::new(PosixFileSystemHost::new())),
                runtimeStorageHost: Some(Arc::new(NativeRuntimeStorageHost::new(
                    runtime, workspaces,
                ))),
                ..HostManager::default()
            };
            Self {
                root,
                manager: WorkspaceBackupManager::new(context),
            }
        }

        fn edit(&self, workspace: &str, chat: &str, path: &str, timestamp: i64, content: &str) {
            let session = self.manager.createWorkspaceToolHookSession(
                workspace.to_string(),
                timestamp,
                Some(chat.to_string()),
            );
            session.onToolExecutionStarted(&AITool {
                name: "edit_file".to_string(),
                parameters: vec![ToolParameter {
                    name: "path".to_string(),
                    value: path.to_string(),
                }],
            });
            self.manager.vfs().writeFile(path, content, false).unwrap();
            session.close();
        }
    }

    impl Drop for BackupFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn snapshots_live_in_operit_and_restore_without_capturing_workspace_metadata() {
        let fixture = BackupFixture::new();
        let manager = &fixture.manager;
        let vfs = manager.vfs();
        let workspace = "/operitapp/workspaces/project";
        vfs.makeDirectory(&joinPath(workspace, ".operit"), true)
            .unwrap();
        let file = joinPath(workspace, "main.rs");
        vfs.writeFile(&file, "before\n", false).unwrap();
        vfs.writeFile(&joinPath(workspace, ".operit/config.json"), "{}", false)
            .unwrap();
        let session =
            manager.createWorkspaceToolHookSession(workspace.into(), 100, Some("chat-a".into()));
        // Capturing a whole directory must exclude its configuration and backup objects.
        session.onToolExecutionStarted(&AITool {
            name: "delete_file".into(),
            parameters: vec![ToolParameter {
                name: "path".into(),
                value: workspace.into(),
            }],
        });
        vfs.writeFile(&file, "after\n", false).unwrap();
        session.close();

        let backup = fixture
            .root
            .join("workspaces/project/.operit/backups/chat-a");
        assert!(backup.join("state.json").is_file());
        assert!(backup.join("objects").is_dir());
        assert!(!fixture.root.join("runtime/workspace_backups").exists());
        let snapshot = manager
            .loadTurnSnapshot(&vfs, workspace, Some("chat-a"))
            .unwrap();
        assert_eq!(
            snapshot
                .files
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["main.rs"]
        );
        assert_eq!(
            manager
                .previewChangesForMessage(workspace.into(), 100, Some("chat-a".into()))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            manager.restoreWorkspaceForMessage(workspace.into(), 100, Some("chat-a".into())),
            WorkspaceRewindOutcome::Restored
        );
        assert_eq!(vfs.readFile(&file).unwrap(), "before\n");
        assert_eq!(
            vfs.readFile(&joinPath(workspace, ".operit/config.json"))
                .unwrap(),
            "{}"
        );
    }

    #[test]
    fn deleting_chat_backups_is_scoped_to_its_workspace_and_preserves_other_operit_data() {
        let fixture = BackupFixture::new();
        let manager = &fixture.manager;
        let vfs = manager.vfs();
        for workspace in ["/operitapp/workspaces/first", "/operitapp/workspaces/second"] {
            vfs.makeDirectory(&joinPath(workspace, ".operit"), true)
                .unwrap();
            vfs.writeFile(&joinPath(workspace, ".operit/config.json"), "{}", false)
                .unwrap();
            let file = joinPath(workspace, "main.rs");
            vfs.writeFile(&file, "original", false).unwrap();
            fixture.edit(workspace, "chat-a", &file, 100, "edited");
        }
        let first = "/operitapp/workspaces/first";
        let other = joinPath(first, "other.rs");
        vfs.writeFile(&other, "original", false).unwrap();
        fixture.edit(first, "chat-b", &other, 200, "edited");

        manager.deleteChatState(first.into(), Some("chat-a".into()));

        assert!(
            !vfs.fileExists(&manager.chatBackupDir(first, Some("chat-a")))
                .unwrap()
                .exists
        );
        assert!(manager
            .loadTurnSnapshot(&vfs, "/operitapp/workspaces/second", Some("chat-a"))
            .is_some());
        assert!(manager
            .loadTurnSnapshot(&vfs, first, Some("chat-b"))
            .is_some());
        assert_eq!(
            vfs.readFile(&joinPath(first, ".operit/config.json"))
                .unwrap(),
            "{}"
        );
    }

    fn present(hash: &str) -> Capture {
        Capture::Present(hash.to_string())
    }

    #[test]
    fn merge_turn_files_keeps_only_real_changes() {
        let before = BTreeMap::from([
            ("same.rs".to_string(), present("same")),
            ("modified.rs".to_string(), present("old")),
            ("deleted.rs".to_string(), present("gone")),
        ]);
        let after = BTreeMap::from([
            ("same.rs".to_string(), present("same")),
            ("modified.rs".to_string(), present("new")),
            ("added.rs".to_string(), present("added")),
        ]);

        let files = mergeTurnFiles(&before, &after);

        assert_eq!(files.len(), 3);
        assert!(!files.contains_key("same.rs"));
        let modified = files.get("modified.rs").expect("modified entry");
        assert_eq!(modified.before.as_deref(), Some("old"));
        assert_eq!(modified.after.as_deref(), Some("new"));
        let deleted = files.get("deleted.rs").expect("deleted entry");
        assert_eq!(deleted.before.as_deref(), Some("gone"));
        assert_eq!(deleted.after, None);
        let added = files.get("added.rs").expect("added entry");
        assert_eq!(added.before, None);
        assert_eq!(added.after.as_deref(), Some("added"));
    }

    #[test]
    fn merge_turn_files_never_restores_unreadable_captures() {
        let before = BTreeMap::from([("a.rs".to_string(), Capture::Unknown)]);
        let after = BTreeMap::from([("a.rs".to_string(), present("new"))]);

        assert!(mergeTurnFiles(&before, &after).is_empty());
    }

    #[test]
    fn affected_paths_cover_their_descendants() {
        let affected = BTreeSet::from(["/operitapp/workspaces/w/dir".to_string()]);

        assert!(isCoveredByAffectedPath(&affected, "/operitapp/workspaces/w/dir"));
        assert!(isCoveredByAffectedPath(
            &affected,
            "/operitapp/workspaces/w/dir/new.rs"
        ));
        assert!(!isCoveredByAffectedPath(
            &affected,
            "/operitapp/workspaces/w/other.rs"
        ));
    }

    /// Records hook removals so guard tests can assert unregistration without
    /// constructing a full AIToolHandler runtime.
    #[derive(Clone, Default)]
    struct RecordingHookRegistry {
        removedHookIds: Arc<Mutex<Vec<String>>>,
    }

    impl ToolHookRegistry for RecordingHookRegistry {
        fn removeToolHook(&mut self, hookId: &str) {
            self.removedHookIds.lock().unwrap().push(hookId.to_string());
        }
    }

    fn editTool(path: &str) -> AITool {
        AITool {
            name: "edit_file".to_string(),
            parameters: vec![ToolParameter {
                name: "path".to_string(),
                value: path.to_string(),
            }],
        }
    }

    #[test]
    fn drop_guard_removes_hook_and_finalizes_session_when_worker_is_dropped() {
        let fixture = BackupFixture::new();
        let manager = &fixture.manager;
        let vfs = manager.vfs();
        let workspace = "/operitapp/workspaces/guard-drop";
        vfs.makeDirectory(workspace, true).unwrap();
        let file = joinPath(workspace, "main.rs");
        vfs.writeFile(&file, "before\n", false).unwrap();
        let session = manager.createWorkspaceToolHookSession(
            workspace.into(),
            100,
            Some("chat-guard".into()),
        );
        let registry = RecordingHookRegistry::default();
        session.onToolExecutionStarted(&editTool(&file));
        vfs.writeFile(&file, "after\n", false).unwrap();

        // Simulates the worker future being dropped mid-stream: the guard is
        // its local and drops without the completion path ever running.
        {
            let _guard = WorkspaceToolHookDropGuard::new(Some(session.clone()), registry.clone());
        }

        assert_eq!(
            *registry.removedHookIds.lock().unwrap(),
            vec![session.hookId().to_string()]
        );
        let snapshot = manager
            .loadTurnSnapshot(&vfs, workspace, Some("chat-guard"))
            .expect("dropped worker must still finalize its turn snapshot");
        assert_eq!(snapshot.turnTimestamp, 100);
        assert!(snapshot.files.contains_key("main.rs"));
    }

    /// Closes queued closures, unpolled futures and futures suspended during collection.
    #[tokio::test]
    async fn queued_and_running_task_drop_remove_hooks() {
        let fixture = BackupFixture::new();
        for stage in 0..3 {
            let session = fixture.manager.createWorkspaceToolHookSession(
                "/operitapp/workspaces/queued".into(), 100, Some("queued-chat".into()),
            );
            let registry = RecordingHookRegistry::default();
            let guard = WorkspaceToolHookDropGuard::new(Some(session.clone()), registry.clone());
            let task: operit_host_api::HostRuntimeAsyncTask = Box::new(move || Box::pin(async move {
                let _guard = guard;
                std::future::pending::<()>().await;
            }));
            if stage == 0 {
                drop(task);
            } else {
                let mut future = task();
                if stage == 2 {
                    assert!(futures_util::poll!(&mut future).is_pending());
                }
                drop(future);
            }
            assert_eq!(*registry.removedHookIds.lock().unwrap(), vec![session.hookId().to_string()]);
            assert!(session.closed.load(Ordering::SeqCst));
        }
    }

    /// Makes explicit completion and a later guard drop share one finalization.
    #[test]
    fn explicit_close_and_guard_drop_unregister_once() {
        let fixture = BackupFixture::new();
        let manager = &fixture.manager;
        let vfs = manager.vfs();
        let workspace = "/operitapp/workspaces/guard-complete";
        vfs.makeDirectory(workspace, true).unwrap();
        let file = joinPath(workspace, "main.rs");
        vfs.writeFile(&file, "before\n", false).unwrap();
        let session = manager.createWorkspaceToolHookSession(
            workspace.into(),
            100,
            Some("chat-complete".into()),
        );
        let registry = RecordingHookRegistry::default();
        session.onToolExecutionStarted(&editTool(&file));
        vfs.writeFile(&file, "after\n", false).unwrap();

        let guard = WorkspaceToolHookDropGuard::new(Some(session.clone()), registry.clone());
        guard.registration.close();
        let statePath = manager.statePath(workspace, Some("chat-complete"));
        let finalized = vfs.readFile(&statePath).unwrap();

        drop(guard);
        assert_eq!(*registry.removedHookIds.lock().unwrap(), vec![session.hookId().to_string()]);
        assert_eq!(vfs.readFile(&statePath).unwrap(), finalized);
    }

    /// Finishes cancellation before the next turn and rejects late callbacks from the old hook.
    #[test]
    fn cancelled_session_cannot_modify_the_next_turn_snapshot() {
        let fixture = BackupFixture::new();
        let manager = &fixture.manager;
        let vfs = manager.vfs();
        let workspace = "/operitapp/workspaces/cancelled";
        vfs.makeDirectory(workspace, true).unwrap();
        let oldFile = joinPath(workspace, "old.rs");
        let newFile = joinPath(workspace, "new.rs");
        vfs.writeFile(&oldFile, "v1\n", false).unwrap();
        let session1 = manager.createWorkspaceToolHookSession(
            workspace.into(),
            100,
            Some("chat-cancelled".into()),
        );
        session1.onToolExecutionStarted(&editTool(&oldFile));
        vfs.writeFile(&oldFile, "v2\n", false).unwrap();
        let guard = WorkspaceToolHookDropGuard::new(Some(session1.clone()), RecordingHookRegistry::default());
        // Cancellation finalizes the session before the chat admits its next turn.
        guard.registration.close();
        let session2 = manager.createWorkspaceToolHookSession(
            workspace.into(),
            200,
            Some("chat-cancelled".into()),
        );
        // The previous snapshot remains available until the next editing turn begins.
        let snapshot = manager
            .loadTurnSnapshot(&vfs, workspace, Some("chat-cancelled"))
            .unwrap();
        assert_eq!(snapshot.turnTimestamp, 100);
        assert!(snapshot.files.contains_key("old.rs"));

        session2.onToolExecutionStarted(&editTool(&newFile));
        // A previously captured hook reference receives its callback after cancellation.
        session1.onToolExecutionStarted(&editTool(&newFile));
        vfs.writeFile(&newFile, "created\n", false).unwrap();
        session2.close();
        // A late worker drop must not finalize the old snapshot again.
        drop(guard);

        let snapshot = manager
            .loadTurnSnapshot(&vfs, workspace, Some("chat-cancelled"))
            .expect("turn 2 snapshot must survive the stale session");
        assert_eq!(snapshot.turnTimestamp, 200);
        assert_eq!(
            snapshot.files.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["new.rs"],
            "turn 2 snapshot must not mix in turn 1's files"
        );
    }

    #[test]
    fn continuation_sessions_get_unique_hook_ids() {
        let fixture = BackupFixture::new();
        let manager = &fixture.manager;
        let workspace = "/operitapp/workspaces/continuation";
        // Continuation turns reuse the same user message timestamp.
        let first = manager.createWorkspaceToolHookSession(
            workspace.into(),
            100,
            Some("chat-cont".into()),
        );
        let second = manager.createWorkspaceToolHookSession(
            workspace.into(),
            100,
            Some("chat-cont".into()),
        );
        assert_ne!(first.hookId(), second.hookId());
    }

    #[test]
    fn rewind_availability_uses_the_latest_editing_turn_as_watermark() {
        assert_eq!(
            rewindAvailability(200, 100),
            RewindAvailability::Unavailable
        );
        assert_eq!(
            rewindAvailability(200, 200),
            RewindAvailability::UseSnapshot
        );
        assert_eq!(
            rewindAvailability(200, 300),
            RewindAvailability::NoRestoreNeeded
        );
        assert_eq!(
            rewindAvailability(0, 100),
            RewindAvailability::NoRestoreNeeded
        );
    }
}
