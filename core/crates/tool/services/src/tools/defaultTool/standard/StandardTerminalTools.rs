use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use operit_host_api::{
    HiddenTerminalCommandOutput, HostError, HostResult, TerminalCloseOutput, TerminalCommandOutput,
    TerminalHost, TerminalInfo, TerminalScreenOutput, TerminalSessionInfo,
};

use operit_tools::tools::ToolResultDataClasses::{
    HiddenTerminalCommandResultData, JsOptional, StringResultData, TerminalCommandResultData,
    TerminalImplementation, TerminalInfoResultData, TerminalProfileInfoData, TerminalSessionCloseResultData,
    TerminalSessionCreationResultData, TerminalSessionScreenResultData,
    TerminalType, TerminalTypeInfoData, ToolResultData,
};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{
    AITool, ToolExecutionManager, ToolAccessSpec, ToolBoundary, ToolEffect, AsyncToolExecutor, ToolInvocationContext, ToolInvocationFuture, ToolValidationResult,
};
use operit_vfs::{VfsPath, VisualFileSystem::VisualFileSystem};
use operit_host_api::TerminalWorkingDirectory::{directoryChangeCommand, enterTerminalDirectory};
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use crate::files::RemoteFileGateway::{PeerDirectory, toolRuntimeFileGateway};
use crate::runtime_support::{QualifiedVfsResolution, RuntimeCoreNodeRouteState};

#[path = "StandardTerminalTools.routing.rs"]
mod routing;
pub(crate) use routing::routed_terminal;

const HIDDEN_TERMINAL_TIMEOUT_MS: u64 = 120000;

/// The host owns live sessions. Keep only bounded, host-scoped closure facts,
/// without retaining commands, outputs, or any replacement session mapping.
#[derive(Clone, Default)]
struct ClosedSessions(Arc<Mutex<VecDeque<(String, String)>>>);

impl ClosedSessions {
    fn record(&self, id: &str, idle: bool, exit: Option<i32>) {
        let reason = match (idle, exit) {
            (true, _) => "idle close".to_string(),
            (false, Some(code)) => format!("closed after command completion, exitCode={code}"),
            (false, None) => "explicit close".to_string(),
        };
        let mut closed = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if closed.len() == 128 { closed.pop_front(); }
        closed.push_back((id.into(), reason));
    }

    fn check(&self, id: &str) -> Result<(), String> {
        let closed = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, reason)) = closed.iter().rev().find(|(key, _)| key == id) {
            return Err(format!("[session_closed] {id}: {reason}. Do not send input or poll this ID. Open an interactive session only if needed."));
        }
        Ok(())
    }

    fn opened(&self, id: &str) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).retain(|(key, _)| key != id);
    }
}

#[derive(Clone)]
/// Terminal tool facade backed by the host terminal API.
pub struct StandardTerminalTools {
    pub terminalHost: Option<Arc<dyn TerminalHost>>,
    closed: ClosedSessions,
    filesystem: Option<VisualFileSystem>,
    storage: Option<Arc<dyn operit_host_api::RuntimeStorageHost>>,
}

#[derive(Clone, Copy)]
/// Supported terminal tool operations.
pub enum TerminalToolOperation {
    GetTerminalInfo,
    CreateSession,
    ExecuteHiddenCommand,
    InputInSession,
    CloseSession,
    GetSessionScreen,
}

#[derive(Clone)]
/// Tool executor adapter for one terminal operation.
pub struct TerminalToolExecutor {
    pub tools: StandardTerminalTools,
    pub operation: TerminalToolOperation,
}

impl StandardTerminalTools {
    pub(crate) fn share_session_history(&mut self, other: &Self) {
        self.closed = other.closed.clone();
    }

    pub(crate) fn ensure_not_closed(&self, id: &str) -> Result<(), String> {
        self.closed.check(id)
    }

    pub(crate) fn record_close(&self, id: &str, idle: bool, exit: Option<i32>) {
        self.closed.record(id, idle, exit);
    }

    /// Host cancellation or closure outside this executor has no known close reason.
    pub(crate) fn session_error(&self, id: &str, message: String) -> String {
        if let Err(error) = self.ensure_not_closed(id) { return error; }
        if message.contains("session is not registered") || message.contains("session does not exist") {
            return format!("[session_not_registered] {id} is not registered on this node. Verify the session owner and lifecycle. Do not retry this ID here.");
        }
        message
    }

    /// Selects the same terminal, interpreter and session family for both launch modes.
    fn selectSession(host: &dyn TerminalHost, name: &str, requestedType: Option<&str>, requestedProfile: Option<&str>) -> HostResult<(String, String, String)> {
        if requestedType.is_some() && requestedProfile.is_some() {
            return Err(HostError::new("Specify profileId or terminalType, not both"));
        }
        if let Some(kind) = requestedType {
            let info = host.terminalInfo()?;
            let entry = info.types.into_iter().find(|entry| entry.terminalType == kind)
                .ok_or_else(|| HostError::new("Terminal interpreter is not registered"))?;
            if !entry.available { return Err(HostError::new("Terminal interpreter is unavailable")); }
            Ok((entry.terminal, kind.to_string(), name.to_string()))
        } else {
            let settings = host.terminalProfileSettings()?;
            let id = requestedProfile.unwrap_or(&settings.defaultProfileId);
            let profile = settings.profiles.into_iter().find(|profile| profile.id == id)
                .ok_or_else(|| HostError::new(format!("Terminal profile is not registered: {id}")))?;
            Ok((format!("profile:{}", profile.id), profile.terminalType, format!("{name}_profile_{}", profile.id)))
        }
    }

    /// Resolves aliases and IDs against the same snapshot for both the requested path and every root.
    fn workspaceCwd(&self, base: Option<&str>, folders: &[String], cwd: &str, routes: Option<&RuntimeCoreNodeRouteState>) -> HostResult<String> {
        let cwd = cwd.trim();
        if cwd.is_empty() || cwd.starts_with('/') || cwd.contains('\\') || cwd.as_bytes().get(1) == Some(&b':') {
            return Err(HostError::new("cwd requires a workspace-relative path or node-qualified workspace address"));
        }
        let address = VfsPath::resolveAddress(base, cwd).map_err(HostError::new)?;
        let canonical = |address: &str| -> Result<_, String> {
            let Some(routes) = routes else {
                return Ok((None, CoreNodeIdentityStore::localVfsPath(address, self.storage.clone())?.to_owned()));
            };
            match routes.resolveQualifiedVfsPath(address)? {
                QualifiedVfsResolution::LocalPath(path) => Ok((None, path.to_owned())),
                QualifiedVfsResolution::RemoteTarget { node, innerPath, .. } => {
                    if !node.canExecute { return Err(format!("Device cannot run file operations: {}", node.nodeId)); }
                    if !node.reachable { return Err(format!("Device is currently unreachable: {}", node.nodeId)); }
                    Ok((Some(node.nodeId.clone()), innerPath.to_owned()))
                }
            }
        };
        let (node, target) = canonical(&address).map_err(HostError::new)?;
        let mounted = base.into_iter().chain(folders.iter().map(String::as_str)).any(|folder| {
            canonical(folder).is_ok_and(|(owner, root)| owner == node && VfsPath::relativePath(&root, &target).is_ok_and(|path| path.is_some()))
        });
        if !mounted { return Err(HostError::new("cwd must be inside a listed workspace folder")); }
        Ok(match node { Some(node) => VfsPath::nodePath(&node, &target), None => target })
    }

    /// Resolves cwd with file-tool semantics before the host starts the process.
    pub(crate) fn openSelectedSession(
        &self, name: &str, requestedType: Option<&str>, requestedProfile: Option<&str>,
        cwd: Option<&str>, command: Option<String>,
    ) -> HostResult<TerminalSessionInfo> {
        let request = self.sessionRequest(name, requestedType, requestedProfile, cwd, command)?;
        let session = self.host()?.openTerminalSession(&request)?;
        self.closed.opened(&session.sessionId);
        Ok(session)
    }

    /// Only this operation issues a private name and launches an actual command
    /// process. Never infer ownership from an existing handle or hidden key.
    pub(crate) fn openOneShot(&self, command: String) -> HostResult<TerminalSessionInfo> {
        let name = format!("operit-once-{}", uuid::Uuid::new_v4());
        let request = self.sessionRequest(&name, None, None, None, Some(command))?;
        let session = self.host()?.openTerminalSession(&request)?;
        verify_private_session(&request.sessionName, &session)?;
        self.closed.opened(&session.sessionId);
        Ok(session)
    }

    fn sessionRequest(
        &self, name: &str, requestedType: Option<&str>, requestedProfile: Option<&str>,
        cwd: Option<&str>, command: Option<String>,
    ) -> HostResult<operit_host_api::TerminalSessionRequest> {
        let host = self.host()?;
        let (terminal, terminalType, sessionName) = Self::selectSession(host, name, requestedType, requestedProfile)?;
        let resolve = |address: &str, primary| {
            let path = CoreNodeIdentityStore::localVfsPath(address, self.storage.clone()).map_err(HostError::new)?;
            self.filesystem.as_ref().ok_or_else(|| HostError::new("Workspace VFS is not configured for terminal tools"))?
                .terminalWorkspace(host, &terminal, &terminalType, path, primary)
        };
        let base = self.fileDirectory()?;
        let context = ToolExecutionManager::currentToolRuntimeContext();
        let folders = context.as_ref().map_or(&[][..], |context| context.workspaceFolders.as_slice());
        let requested = cwd.or_else(|| base.as_ref().map(|_| "."));
        let gateway = ToolExecutionManager::currentToolInvocationContext()
            .map(|context| toolRuntimeFileGateway(context.host().runtimeSupport()));
        let qualified = cwd.and_then(VfsPath::splitNodePath).or_else(|| base.as_deref().and_then(VfsPath::splitNodePath));
        let remote = qualified.is_some_and(|(owner, _)| {
            self.storage.as_ref().and_then(|storage| CoreNodeIdentityStore::new(storage.clone()).identity().ok())
                .is_none_or(|local| local.nodeId != owner)
        });
        let routes = gateway.as_ref().filter(|_| remote).map(|gateway| gateway.routeState()).transpose().map_err(HostError::new)?;
        let primary = requested.map(|path| self.workspaceCwd(base.as_deref(), folders, path, routes.as_ref())).transpose()?;
        let remoteDirectory = match primary.as_deref().and_then(VfsPath::splitNodePath) {
            Some((node, root)) => Some(Arc::new(PeerDirectory {
                gateway: gateway.ok_or_else(|| HostError::new("Remote file routing is unavailable"))?,
                node: node.into(), root: root.into(),
            }) as Arc<dyn operit_host_api::TerminalDirectory>),
            None => None,
        };
        let mut mounts = std::collections::BTreeSet::new();
        let workingDir = primary.as_deref().filter(|_| remoteDirectory.is_none()).map(|path| resolve(path, true)).transpose()?.map(|(guest, native)| {
            mounts.extend(native);
            guest
        });
        for folder in base.iter().chain(folders).filter(|path| Some(*path) != primary.as_ref()) {
            if let Ok((_, Some(native))) = resolve(folder, false) { mounts.insert(native); }
        }
        Ok(operit_host_api::TerminalSessionRequest {
            sessionName, terminal, terminalType, workingDir, remoteDirectory, workspaceDirectories: mounts.into_iter().collect(), command,
        })
    }

    /// Acquires a session in an exact saved profile or explicitly requested legacy interpreter.
    pub(crate) fn availableSelectedSession(
        &self,
        name: &str,
        requestedType: Option<&str>,
        requestedProfile: Option<&str>,
        reserved: &std::collections::BTreeSet<String>,
    ) -> HostResult<TerminalSessionInfo> {
        let host = self.host()?;
        let (terminal, kind, scopedName) = Self::selectSession(host, name, requestedType, requestedProfile)?;
        let terminalType = kind.as_str();
        let prefix = format!("{scopedName}_generation_");
        // Rank idle sessions first, then the newest generation in the selected family.
        let newest = host.listSessions()?.into_iter()
            .filter(|session| session.terminalType == terminalType)
            .filter_map(|session| {
                let generation = if session.sessionName == scopedName {
                    0
                } else {
                    session.sessionName.strip_prefix(&prefix)?.parse::<u64>().ok()?
                };
                let idle = !session.commandRunning && !reserved.contains(&session.sessionId);
                Some((idle, generation))
            }).max();
        let sessionName = match newest {
            None | Some((true, 0)) => scopedName,
            Some((true, generation)) => format!("{prefix}{generation}"),
            Some((false, generation)) => {
                let next = generation.checked_add(1).ok_or_else(|| HostError::new("Terminal session generation exhausted"))?;
                format!("{prefix}{next}")
            }
        };
        let directory = self
            .fileDirectory()?
            .map(|workspace| self.resolveFileDirectory(host, &terminal, terminalType, &workspace))
            .transpose()?;
        let session = match terminal.strip_prefix("profile:") {
            Some(id) => host.createOrGetProfileSession(&sessionName, id)?,
            None => host.createOrGetTypedSession(&sessionName, terminalType)?,
        };
        self.closed.opened(&session.sessionId);
        if let Some(directory) = directory {
            if let Err(error) =
                enterTerminalDirectory(host, &session.sessionId, terminalType, &directory)
            {
                if session.isNewSession {
                    let _ = host.closeSession(&session.sessionId);
                }
                return Err(error);
            }
        }
        Ok(session)
    }

    /// Creates terminal tools from an optional host implementation.
    pub fn new(terminalHost: Option<Arc<dyn TerminalHost>>) -> Self {
        Self { terminalHost, filesystem: None, storage: None, closed: ClosedSessions::default() }
    }

    /// Supplies the runtime VFS for the current chat file directory.
    pub fn withVfs(mut self, filesystem: VisualFileSystem) -> Self {
        self.filesystem = Some(filesystem);
        self
    }

    pub fn withStorage(mut self, storage: Arc<dyn operit_host_api::RuntimeStorageHost>) -> Self {
        self.storage = Some(storage);
        self
    }

    fn fileDirectory(&self) -> HostResult<Option<String>> {
        let Some(context) = ToolExecutionManager::currentToolRuntimeContext() else { return Ok(None); };
        let directory = if let Some(storage) = &self.storage {
            context.fileDirectory(storage.clone()).map_err(HostError::new)?
        } else {
            context.workspacePath.clone().filter(|p| !p.trim().is_empty())
        };
        if directory.is_none() && context.callerChatId.is_some() {
            return Err(HostError::new(
                "Current chat file directory is unavailable; cannot start a terminal in the home directory",
            ));
        }
        Ok(directory)
    }

    /// Resolves the workspace on the executing CoreNode before applying the terminal profile.
    fn resolveFileDirectory(
        &self, host: &dyn TerminalHost, terminal: &str, terminalType: &str, path: &str,
    ) -> HostResult<String> {
        let path = CoreNodeIdentityStore::localVfsPath(path, self.storage.clone())
            .map_err(HostError::new)?;
        host.resolveWorkingDirectory(terminal, terminalType, path, &|path| {
            self.filesystem.as_ref()
                .ok_or_else(|| HostError::new("Workspace VFS is not configured for terminal tools"))?
                .terminalDirectory(host, path)
                .map_err(HostError::new)
        })
    }

    #[allow(non_snake_case)]
    /// Returns terminal capabilities exposed by the host.
    pub fn getTerminalInfo(&self, tool: &AITool) -> ToolResult {
        if let Some(raw) = optionalParameterValue(tool, "check_programs") {
            return match self.check_programs(&raw) {
                Ok(result) => toolSuccessData(tool, result),
                Err(error) => toolError(tool, error),
            };
        }
        match self.host().and_then(|host| {
            let data = host.terminalInfo()?;
            let mut result = terminalInfoResultData(&data)?;
            let settings = host.terminalProfileSettings()?;
            result.defaultProfileId = settings.defaultProfileId;
            result.profiles = settings.profiles.into_iter().map(|profile| {
                let available = !profile.options.is_empty() || data.types.iter().any(|entry| {
                    entry.terminal == profile.terminal && entry.terminalType == profile.terminalType && entry.available
                });
                Ok(TerminalProfileInfoData {
                    id: profile.id, name: profile.name, available,
                    terminal: terminalImplementation(&profile.terminal)?, terminalType: terminalType(&profile.terminalType)?,
                })
            }).collect::<HostResult<Vec<_>>>()?;
            Ok((result, settings.schemaVersion, settings.revision))
        }) {
            Ok((data, schema, revision)) => {
                let result = if routing::model_request(tool) {
                    routing::capabilities(data, schema, revision)
                } else { ToolResultData::TerminalInfoResultData(data) };
                toolSuccessData(tool, result)
            }
            Err(error) => toolError(tool, format!("Error getting terminal info: {}", error.message)),
        }
    }

    // A placement check doesn't enumerate unrelated terminals and profiles.
    // Project only facts from the session which actually ran the check.
    fn check_programs(&self, raw: &str) -> Result<ToolResultData, String> {
        let names = crate::moss_execution::programs(raw)?;
        let host = self.host().map_err(|e| e.message)?;
        let check = crate::moss_execution::inspect_programs(host, &names)?;
        let info = TerminalInfoResultData {
            defaultProfileId: check.profile, profiles: Vec::new(), types: Vec::new(),
            platform: check.platform,
            terminal: terminalImplementation(&check.terminal).map_err(|e| e.message)?,
            terminalType: terminalType(&check.terminal_type).map_err(|e| e.message)?,
        };
        Ok(routing::program_receipt(info, check.schema, check.revision, names, check.present))
    }

    #[allow(non_snake_case)]
    /// Creates or returns a named terminal session with an explicitly selected or host-default type.
    pub fn createOrGetSession(&self, tool: &AITool) -> ToolResult {
        let sessionName = parameterValue(tool, "session_name");
        let requestedType = optionalParameterValue(tool, "type");
        let requestedProfile = optionalParameterValue(tool, "profile_id");
        let result = match optionalParameterValue(tool, "cwd") {
            Some(cwd) => self.openSelectedSession(&sessionName, requestedType.as_deref(),
                requestedProfile.as_deref(), Some(&cwd), None),
            None => self.availableSelectedSession(&sessionName, requestedType.as_deref(),
                requestedProfile.as_deref(), &Default::default()),
        }.and_then(|session| terminalSessionCreationResultData(&session));
        match result {
            Ok(data) => toolSuccessData(tool, ToolResultData::TerminalSessionCreationResultData(data)),
            Err(error) => toolError(tool, format!("Error creating or getting terminal session: {}", error.message)),
        }
    }

    #[allow(non_snake_case)]
    /// Executes a hidden host command outside an interactive session.
    pub fn executeHiddenCommand(&self, tool: &AITool) -> ToolResult {
        let command = parameterValue(tool, "command");
        let executorKey = stringParameterValue(tool, "executor_key", "default");
        let timeoutMs = timeoutParameterValue(tool, "timeout_ms", HIDDEN_TERMINAL_TIMEOUT_MS);
        match self
            .host()
            .and_then(|host| {
                let info = host.terminalInfo()?;
                if optionalParameterValue(tool, "type").is_some_and(|kind| kind != info.terminalType) {
                    return Err(HostError::new(format!(
                        "[profile_mismatch] Hidden commands use {} on this node. Select a different interpreter with create_terminal_session.", info.terminalType
                    )));
                }
                if let Some(profile) = optionalParameterValue(tool, "profile_id") {
                    if profile != host.terminalProfileSettings()?.defaultProfileId {
                        return Err(HostError::new("[profile_mismatch] Hidden commands require the default profile on this node"));
                    }
                }
                let base = self.fileDirectory()?;
                let workspace = match optionalParameterValue(tool, "cwd") {
                    Some(cwd) => {
                        let context = ToolExecutionManager::currentToolRuntimeContext();
                        let folders = context.as_ref().map_or(&[][..], |context| context.workspaceFolders.as_slice());
                        Some(self.workspaceCwd(base.as_deref(), folders, &cwd, None)?)
                    }
                    None => base,
                };
                let scopedCommand = if let Some(workspace) = workspace {
                    let directory = self.resolveFileDirectory(
                        host, &info.terminal, &info.terminalType, &workspace,
                    )?;
                    let cd = directoryChangeCommand(&info.terminalType, &directory)?;
                    if info.terminalType == "powershell" {
                        format!("{cd};\n{command}")
                    } else {
                        format!("{cd} && {{\n{command}\n}}")
                    }
                } else {
                    command.clone()
                };
                let mut result = host.executeHiddenCommand(&scopedCommand, &executorKey, timeoutMs)?;
                result.command = command.clone();
                Ok(result)
            })
        {
            Ok(data) => {
                if routing::model_request(tool) || data.exitCode == 0 || data.timedOut {
                    match hiddenTerminalCommandResultData(&data) {
                        Ok(data) => toolSuccessData(
                            tool,
                            ToolResultData::HiddenTerminalCommandResultData(data),
                        ),
                        Err(error) => toolError(
                            tool,
                            format!("Error executing hidden terminal command: {}", error.message),
                        ),
                    }
                } else {
                    toolError(
                        tool,
                        format!(
                            "Error executing hidden terminal command: state=EXITED, error=exitCode={}\n{}",
                            data.exitCode,
                            data.output.trim()
                        ),
                    )
                }
            }
            Err(error) => toolError(
                tool,
                format!("Error executing hidden terminal command: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Sends text or control input to an interactive session.
    pub fn inputInSession(&self, tool: &AITool) -> ToolResult {
        let sessionId = parameterValue(tool, "session_id");
        if let Err(error) = self.ensure_not_closed(&sessionId) { return toolError(tool, error); }
        let input = optionalParameterValue(tool, "input");
        let control = optionalParameterValue(tool, "control");
        match self
            .host()
            .and_then(|host| host.inputInSession(&sessionId, input.as_deref(), control.as_deref()))
        {
            Ok(data) => toolSuccessStringData(
                tool,
                StringResultData {
                    value: format!(
                        "Terminal input sent to session {}. Accepted chars: {}",
                        data.sessionId, data.acceptedChars
                    ),
                },
            ),
            Err(error) => toolError(tool, self.session_error(&sessionId, error.message)),
        }
    }

    #[allow(non_snake_case)]
    /// Closes an interactive terminal session.
    pub fn closeSession(&self, tool: &AITool) -> ToolResult {
        let sessionId = parameterValue(tool, "session_id");
        if let Err(error) = self.ensure_not_closed(&sessionId) { return toolError(tool, error); }
        let idleOnly = optionalParameterValue(tool, "if_idle").as_deref() == Some("true");
        let sessionName = parameterValue(tool, "session_name");
        match self.host().and_then(|host| {
            if idleOnly { host.closeSessionIfIdle(&sessionId, &sessionName) }
            else { host.closeSession(&sessionId) }
        }) {
            Ok(data) => {
                if data.success { self.record_close(&sessionId, idleOnly, None); }
                toolSuccessData(tool, ToolResultData::TerminalSessionCloseResultData(
                    terminalSessionCloseResultData(&data),
                ))
            }
            Err(error) => toolError(tool, self.session_error(&sessionId, error.message)),
        }
    }

    #[allow(non_snake_case)]
    /// Reads the current terminal screen for an interactive session.
    pub fn getSessionScreen(&self, tool: &AITool) -> ToolResult {
        let sessionId = parameterValue(tool, "session_id");
        if let Err(error) = self.ensure_not_closed(&sessionId) { return toolError(tool, error); }
        match self
            .host()
            .and_then(|host| host.getSessionScreen(&sessionId))
            .and_then(|data| terminalSessionScreenResultData(&data))
        {
            Ok(data) => {
                toolSuccessData(tool, ToolResultData::TerminalSessionScreenResultData(data))
            }
            Err(error) => toolError(tool, self.session_error(&sessionId, error.message)),
        }
    }

    fn host(&self) -> Result<&dyn TerminalHost, operit_host_api::HostError> {
        self.terminalHost.as_deref().ok_or_else(|| {
            operit_host_api::HostError::new("TerminalHost is not registered for this runtime.")
        })
    }
}

/// A contradictory launch reply gives us no authority to close the returned ID.
fn verify_private_session(name: &str, session: &TerminalSessionInfo) -> HostResult<()> {
    if !session.isNewSession || session.sessionName != name || session.sessionId.trim().is_empty()
        || session.sessionId.trim() != session.sessionId || session.sessionId.contains('\0')
    {
        return Err(HostError::new(
            "[ownership_unconfirmed] No matching fresh command session. Check the outcome before retrying.",
        ));
    }
    Ok(())
}

impl AsyncToolExecutor for TerminalToolExecutor {
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        validateTerminalTool(self.operation, tool)
    }

    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        let effect = match self.operation {
            TerminalToolOperation::GetTerminalInfo | TerminalToolOperation::GetSessionScreen => {
                ToolEffect::READ
            }
            TerminalToolOperation::CreateSession
            | TerminalToolOperation::ExecuteHiddenCommand
            | TerminalToolOperation::InputInSession
            | TerminalToolOperation::CloseSession => ToolEffect::WRITE,
        };
        Ok(ToolAccessSpec {
            effect,
            boundary: ToolBoundary::None,
        })
    }

    /// Runs native terminal work on Host workers while the calling executor yields.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, context: &'a ToolInvocationContext) -> ToolInvocationFuture<'a> {
        Box::pin(async move {
            let Some(scheduler) = context.host().getContext().hostRuntimeTaskSchedulerHost else {
                return vec![toolError(tool, "Runtime task scheduler host is unavailable".into())];
            };
            if matches!(self.operation, TerminalToolOperation::GetSessionScreen) {
                if let Some(raw) = optionalParameterValue(tool, "wait_ms") {
                    let Some(wait) = raw.parse::<u64>().ok().filter(|ms| *ms <= 30_000) else {
                        return vec![toolError(tool, "wait_ms must be between 0 and 30000".into())];
                    };
                    let id = parameterValue(tool, "session_id");
                    let streams = super::StandardTerminalStreaming::TerminalStreamExecutor::shared(
                        self.tools.clone(), Some(scheduler),
                    );
                    return vec![match streams.observe_one_shot(context, &id, wait).await {
                        Ok(receipt) => toolSuccessData(tool, routing::observation(receipt)),
                        Err(error) => toolError(tool, error),
                    }];
                }
            }
            let executor = self.clone();
            let request = tool.clone();
            let context = context.clone();
            match operit_host_api::TerminalCommand::runTerminalBlocking(scheduler, "terminal-tool", move || {
                Ok(context.scopeSync(|| executor.invoke(&request)))
            }).await {
                Ok(results) => results,
                Err(error) => vec![toolError(tool, error.message)],
            }
        })
    }
}

impl TerminalToolExecutor {
    /// Runs a validated operation on its native terminal worker.
    fn invoke(&self, tool: &AITool) -> Vec<ToolResult> {
        match self.operation {
            TerminalToolOperation::GetTerminalInfo => vec![self.tools.getTerminalInfo(tool)],
            TerminalToolOperation::CreateSession => vec![self.tools.createOrGetSession(tool)],
            TerminalToolOperation::ExecuteHiddenCommand => {
                vec![self.tools.executeHiddenCommand(tool)]
            }
            TerminalToolOperation::InputInSession => vec![self.tools.inputInSession(tool)],
            TerminalToolOperation::CloseSession => vec![self.tools.closeSession(tool)],
            TerminalToolOperation::GetSessionScreen => vec![self.tools.getSessionScreen(tool)],
        }
    }
}

#[allow(non_snake_case)]
fn validateTerminalTool(operation: TerminalToolOperation, tool: &AITool) -> ToolValidationResult {
    let invalid = |message: &str| ToolValidationResult {
        valid: false,
        errorMessage: message.to_string(),
    };
    match operation {
        TerminalToolOperation::ExecuteHiddenCommand => {
            if parameterValue(tool, "command").is_empty() {
                return invalid("Command parameter is required");
            }
        }
        TerminalToolOperation::CreateSession => {}
        TerminalToolOperation::InputInSession => {
            if parameterValue(tool, "session_id").is_empty() {
                return invalid("session_id is required.");
            }
            if !hasParameter(tool, "input") && optionalParameterValue(tool, "control").is_none() {
                return invalid("At least one of input or control is required.");
            }
        }
        TerminalToolOperation::CloseSession | TerminalToolOperation::GetSessionScreen => {
            if parameterValue(tool, "session_id").is_empty() {
                return invalid("session_id is required.");
            }
            if matches!(operation, TerminalToolOperation::CloseSession) {
                match optionalParameterValue(tool, "if_idle").as_deref() {
                    Some("true") if parameterValue(tool, "session_name").is_empty() => return invalid("session_name is required for idle close."),
                    Some(value) if value != "true" && value != "false" => return invalid("if_idle must be true or false."),
                    _ => {}
                }
            }
        }
        TerminalToolOperation::GetTerminalInfo => {}
    }
    match operation {
        TerminalToolOperation::ExecuteHiddenCommand => {
            if optionalParameterValue(tool, "timeout_ms")
                .as_deref()
                .is_some_and(|value| value.parse::<u64>().is_err())
            {
                return invalid("timeout_ms must be an integer.");
            }
        }
        _ => {}
    }
    ToolValidationResult {
        valid: true,
        errorMessage: String::new(),
    }
}

/// Converts the host terminal literal into the SDK terminal enum.
#[allow(non_snake_case)]
fn terminalType(value: &str) -> HostResult<TerminalType> {
    TerminalType::try_from(value).map_err(HostError::new)
}

/// Converts the host terminal implementation literal into the SDK terminal enum.
#[allow(non_snake_case)]
fn terminalImplementation(value: &str) -> HostResult<TerminalImplementation> {
    TerminalImplementation::try_from(value).map_err(HostError::new)
}

#[allow(non_snake_case)]
pub(crate) fn terminalCommandResultData(
    data: &TerminalCommandOutput,
) -> HostResult<TerminalCommandResultData> {
    Ok(TerminalCommandResultData {
        command: data.command.clone(),
        output: data.output.clone(),
        exitCode: data.exitCode,
        sessionId: data.sessionId.clone(),
        platform: data.platform.clone(),
        terminal: terminalImplementation(&data.terminal)?,
        terminalType: terminalType(&data.terminalType)?,
        timedOut: data.timedOut,
    })
}

#[allow(non_snake_case)]
fn hiddenTerminalCommandResultData(
    data: &HiddenTerminalCommandOutput,
) -> HostResult<HiddenTerminalCommandResultData> {
    Ok(HiddenTerminalCommandResultData {
        command: data.command.clone(),
        output: data.output.clone(),
        exitCode: data.exitCode,
        executorKey: data.executorKey.clone(),
        platform: data.platform.clone(),
        terminal: terminalImplementation(&data.terminal)?,
        terminalType: terminalType(&data.terminalType)?,
        timedOut: data.timedOut,
    })
}

#[allow(non_snake_case)]
pub(crate) fn terminalSessionCreationResultData(
    data: &TerminalSessionInfo,
) -> HostResult<TerminalSessionCreationResultData> {
    Ok(TerminalSessionCreationResultData {
        sessionId: data.sessionId.clone(),
        sessionName: data.sessionName.clone(),
        platform: data.platform.clone(),
        terminal: terminalImplementation(&data.terminal)?,
        terminalType: terminalType(&data.terminalType)?,
        isNewSession: data.isNewSession,
    })
}

#[allow(non_snake_case)]
fn terminalSessionCloseResultData(data: &TerminalCloseOutput) -> TerminalSessionCloseResultData {
    TerminalSessionCloseResultData {
        sessionId: data.sessionId.clone(),
        success: data.success,
        message: data.message.clone(),
    }
}

#[allow(non_snake_case)]
fn terminalSessionScreenResultData(
    data: &TerminalScreenOutput,
) -> HostResult<TerminalSessionScreenResultData> {
    Ok(TerminalSessionScreenResultData {
        sessionId: data.sessionId.clone(),
        platform: data.platform.clone(),
        terminal: terminalImplementation(&data.terminal)?,
        terminalType: terminalType(&data.terminalType)?,
        rows: data.rows,
        cols: data.cols,
        content: data.content.clone(),
        commandRunning: data.commandRunning,
    })
}

#[allow(non_snake_case)]
fn terminalInfoResultData(data: &TerminalInfo) -> HostResult<TerminalInfoResultData> {
    let types = data
        .types
        .iter()
        .map(|info| {
            Ok(TerminalTypeInfoData {
                terminal: terminalImplementation(&info.terminal)?,
                terminalType: terminalType(&info.terminalType)?,
                available: info.available,
                description: info.description.clone(),
            })
        })
        .collect::<HostResult<Vec<_>>>()?;
    Ok(TerminalInfoResultData {
        defaultProfileId: String::new(), profiles: Vec::new(),
        platform: data.platform.clone(),
        terminal: terminalImplementation(&data.terminal)?,
        terminalType: terminalType(&data.terminalType)?,
        types,
    })
}

#[allow(non_snake_case)]
fn toolSuccess(tool: &AITool, result: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: ToolResultData::StringResultData(StringResultData { value: result }),
        error: None,
    }
}

#[allow(non_snake_case)]
fn toolSuccessData(tool: &AITool, data: ToolResultData) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: data,
        error: None,
    }
}

#[allow(non_snake_case)]
fn toolSuccessStringData(tool: &AITool, data: StringResultData) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: ToolResultData::StringResultData(data),
        error: None,
    }
}

#[allow(non_snake_case)]
fn toolError(tool: &AITool, error: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: false,
        result: ToolResultData::StringResultData(StringResultData {
            value: String::new(),
        }),
        error: Some(error),
    }
}

#[allow(non_snake_case)]
fn parameterValue(tool: &AITool, name: &str) -> String {
    optionalParameterValue(tool, name)
        .map(|value| value.trim().to_string())
        .unwrap_or_default()
}

#[allow(non_snake_case)]
fn optionalParameterValue(tool: &AITool, name: &str) -> Option<String> {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.clone())
}

#[allow(non_snake_case)]
fn hasParameter(tool: &AITool, name: &str) -> bool {
    tool.parameters
        .iter()
        .any(|parameter| parameter.name == name)
}

#[allow(non_snake_case)]
fn stringParameterValue(tool: &AITool, name: &str, defaultValue: &str) -> String {
    match optionalParameterValue(tool, name)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        Some(value) => value,
        None => defaultValue.to_string(),
    }
}

#[allow(non_snake_case)]
fn timeoutParameterValue(tool: &AITool, name: &str, defaultValue: u64) -> u64 {
    match optionalParameterValue(tool, name)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        Some(value) => value
            .parse::<u64>()
            .expect("timeout_ms must be validated before terminal tool execution"),
        None => defaultValue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_api::TerminalTypeInfo;

    /// Exercises paths emitted by the workspace prompt on every host, including Windows.
    #[test]
    fn cwd_matches_file_tools_for_local_folders_only() {
        let tools = StandardTerminalTools::new(None);
        let base = "/operitapp/workspaces/demo";
        let folders = ["/operitapp/data/data/local_workspaces/demo", "/virtual/android/documents/id"].map(String::from);
        for root in &folders {
            let relative = VfsPath::relativeFileToolPath(base, root).unwrap();
            let cwd = format!("{relative}/项目 A");
            assert_eq!(tools.workspaceCwd(Some(base), &folders, &cwd, None).unwrap(), format!("{root}/项目 A"));
        }
        for invalid in ["../other", "../../../virtual/android/documents/id2", "peer://virtual/android/documents/id", ""] {
            assert!(tools.workspaceCwd(Some(base), &folders, invalid, None).is_err());
        }
    }

    /// The same VFS path on a peer must never select a local folder with the same name.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn cwd_checks_node_before_using_the_workspace_path() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        CoreNodeIdentityStore::new(storage.clone()).writeNodeId("this-core".into()).unwrap();
        let tools = StandardTerminalTools::new(None).withStorage(storage);
        let base = Some("/operitapp/workspaces/demo");
        let local = "this-core://operitapp/workspaces/demo/src";
        assert_eq!(tools.workspaceCwd(base, &[], local, None).unwrap(), "/operitapp/workspaces/demo/src");
        assert!(tools.workspaceCwd(base, &[], "other-core://operitapp/workspaces/demo/src", None).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Resolves aliases once and confines both explicit and inherited addresses to the right node.
    #[test]
    fn peer_cwd_stays_inside_the_listed_node_and_root() {
        let tools = StandardTerminalTools::new(None);
        let mut routes = RuntimeCoreNodeRouteState {
            currentNodeId: "local-core".into(),
            nodes: vec![crate::runtime_support::RuntimeCoreNodeStatus {
                nodeId: "remote-core".into(), displayName: "phone".into(), userName: String::new(),
                platform: "android".into(), model: String::new(), reachable: true, canExecute: true,
                relayHops: None, relayPath: None,
            }],
        };
        let root = "remote-core://virtual/android/documents/project";
        let target = "phone://virtual/android/documents/project/src";
        let local = Some("/virtual/android/documents/project");
        assert!(tools.workspaceCwd(local, &[], target, Some(&routes)).is_err());
        assert_eq!(tools.workspaceCwd(local, &[root.into()], target, Some(&routes)).unwrap(), format!("{root}/src"));
        assert_eq!(tools.workspaceCwd(Some(root), &[], "src", Some(&routes)).unwrap(), format!("{root}/src"));
        assert!(tools.workspaceCwd(Some(root), &[], "../other", Some(&routes)).is_err());
        routes.nodes[0].reachable = false;
        assert!(tools.workspaceCwd(Some(root), &[], ".", Some(&routes)).is_err());
        routes.nodes[0].reachable = true;
        routes.nodes[0].canExecute = false;
        assert!(tools.workspaceCwd(Some(root), &[], target, Some(&routes)).is_err());
    }

    fn terminal_info() -> TerminalInfo {
        TerminalInfo {
            platform: "macos".into(),
            terminal: "native".into(),
            terminalType: "zsh".into(),
            types: vec![TerminalTypeInfo {
                nameKey: None,
                terminal: "native".into(),
                terminalType: "zsh".into(),
                available: true,
                description: "macOS native zsh login PTY with job control".into(),
            }],
        }
    }

    #[test]
    fn zsh_host_results_preserve_terminal_type() {
        let info = terminal_info();
        let result = terminalInfoResultData(&info).unwrap();
        assert!(matches!(result.terminalType, TerminalType::Zsh));
        assert!(matches!(result.types[0].terminalType, TerminalType::Zsh));

        let session = TerminalSessionInfo {
            sessionId: "session".into(),
            sessionName: "default".into(),
            platform: info.platform.clone(),
            terminal: info.terminal.clone(),
            terminalType: info.terminalType.clone(),
            isNewSession: true,
        };
        assert!(matches!(
            terminalSessionCreationResultData(&session)
                .unwrap()
                .terminalType,
            TerminalType::Zsh
        ));

        let command = TerminalCommandOutput {
            command: "printf hello".into(),
            output: "hello".into(),
            exitCode: 0,
            sessionId: session.sessionId.clone(),
            platform: info.platform.clone(),
            terminal: info.terminal.clone(),
            terminalType: info.terminalType.clone(),
            timedOut: false,
        };
        let result = terminalCommandResultData(&command).unwrap();
        assert!(matches!(result.terminalType, TerminalType::Zsh));
        assert_eq!(result.output, "hello");
        assert_eq!(result.exitCode, 0);

        let hidden = HiddenTerminalCommandOutput {
            command: command.command,
            output: command.output,
            exitCode: command.exitCode,
            executorKey: "default".into(),
            platform: info.platform.clone(),
            terminal: info.terminal.clone(),
            terminalType: info.terminalType.clone(),
            timedOut: false,
        };
        assert!(matches!(
            hiddenTerminalCommandResultData(&hidden)
                .unwrap()
                .terminalType,
            TerminalType::Zsh
        ));

        let screen = TerminalScreenOutput {
            sessionId: session.sessionId,
            platform: info.platform,
            terminal: info.terminal,
            terminalType: info.terminalType,
            rows: 24,
            cols: 80,
            content: "hello".into(),
            commandRunning: false,
        };
        assert!(matches!(
            terminalSessionScreenResultData(&screen)
                .unwrap()
                .terminalType,
            TerminalType::Zsh
        ));
    }

    #[test]
    fn invalid_host_terminal_metadata_returns_errors() {
        let mut info = terminal_info();
        info.terminalType = "unknown-shell".into();
        assert_eq!(
            terminalInfoResultData(&info).err().unwrap().message,
            "invalid terminal type: unknown-shell"
        );

        info = terminal_info();
        info.types[0].terminalType = "unknown-shell".into();
        assert_eq!(
            terminalInfoResultData(&info).err().unwrap().message,
            "invalid terminal type: unknown-shell"
        );

        info = terminal_info();
        info.terminal = "unknown-terminal".into();
        assert!(terminalInfoResultData(&info).is_err());

        info = terminal_info();
        info.types[0].terminal = "unknown-terminal".into();
        assert!(terminalInfoResultData(&info).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn zsh_session_executes_through_terminal_tools() {
        use operit_host_native_terminal::NativePtyTerminalHost;
        use operit_tools::ToolExecutionManager::ToolParameter;

        let home = std::env::temp_dir().to_string_lossy().into_owned();
        let host = Arc::new(NativePtyTerminalHost::loginShell("/bin/zsh", "zsh", &home).unwrap());
        let tools = StandardTerminalTools::new(Some(host.clone()));
        let tool = |name: &str, parameters: &[(&str, &str)]| AITool {
            name: name.into(),
            parameters: parameters
                .iter()
                .map(|(name, value)| ToolParameter {
                    name: (*name).into(),
                    value: (*value).into(),
                })
                .collect(),
        };
        assert!(tools.getTerminalInfo(&tool("terminal_info", &[])).success);
        let created = tools.createOrGetSession(&tool(
            "terminal_create",
            &[("session_name", "zsh-regression"), ("type", "zsh")],
        ));
        assert!(created.success, "{:?}", created.error);
        let ToolResultData::TerminalSessionCreationResultData(session) = created.result else {
            panic!("expected session creation result");
        };
        let output = host.executeInSession(&session.sessionId, "printf 'operit-zsh-ok\n'", 5000).unwrap();
        let command = terminalCommandResultData(&output).unwrap();
        host.closeSession(&session.sessionId).unwrap();
        assert!(matches!(command.terminalType, TerminalType::Zsh));
        assert_eq!(command.exitCode, 0);
        assert!(
            command.output.contains("operit-zsh-ok"),
            "output: {:?}",
            command.output
        );
    }

    /// Runs local directory variants through real shells and rejects unusable directories before launch.
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
    #[tokio::test(flavor = "current_thread")]
    async fn shells_enter_workspace_or_persistent_outputs_and_reject_missing_directories() {
        use operit_host_api::RuntimeStorageHost;
        use operit_host_native_storage::NativeRuntimeStorageHost;
        use operit_host_native_terminal::NativePtyTerminalHost;
        use operit_tools::ToolExecutionManager::{ToolParameter, ToolRuntimeContext};
        let root = std::env::temp_dir().join(format!(
            "operit-terminal-directory-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(root.join("workspaces/project")).unwrap();
        let root = root.canonicalize().unwrap();
        let storage = Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        CoreNodeIdentityStore::new(storage.clone())
            .writeNodeId("shell-test".into())
            .unwrap();
        let output = operit_store::ChatOutputStore::ChatOutputStore::new(storage.clone())
            .bind("chat", 1793740800123, None)
            .unwrap();
        let filesystem = VisualFileSystem::fromStorage(
            Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()), storage.clone(),
        ).unwrap();
        let shell = Arc::new(NativePtyTerminalHost::loginShell("/bin/bash", "bash", "/").unwrap());
        let host = Arc::new(operit_host_api::ProfileTerminalHost::ProfileTerminalHost::new(shell, storage.clone()));
        let tools = StandardTerminalTools::new(Some(host.clone()))
            .withVfs(filesystem.clone())
            .withStorage(storage.clone());
        let tool = |name: &str, params: &[(&str, &str)]| AITool {
            name: name.into(),
            parameters: params
                .iter()
                .map(|(name, value)| ToolParameter {
                    name: (*name).into(),
                    value: (*value).into(),
                })
                .collect(),
        };
        for workspace in [
            None,
            Some("shell-test://operitapp/workspaces/project"),
            Some("/operitapp/workspaces/missing"),
        ] {
            let context = ToolRuntimeContext {
                callerName: None,
                callerChatId: Some("chat".into()),
                callerParticipantId: None,
                workspacePath: workspace.map(str::to_string),
                workspaceFolders: Vec::new(),

                extensionOwner: "test".into(),
                executionData: Default::default(),
            };
            ToolExecutionManager::scopeToolRuntimeContext(context, async {
                let created = tools.createOrGetSession(&tool(
                    "terminal_create",
                    &[("session_name", "directory-test")],
                ));
                if workspace == Some("/operitapp/workspaces/missing") {
                    assert!(!created.success);
                    let hidden = tools.executeHiddenCommand(&tool(
                        "terminal_execute",
                        &[("command", "printf should-not-run")],
                    ));
                    assert!(!hidden.success);
                    return;
                }
                assert!(created.success, "{:?}", created.error);
                let ToolResultData::TerminalSessionCreationResultData(session) = created.result else {
                    panic!("Expected session");
                };
                let base = operit_vfs::VfsPath::localPath(workspace.unwrap_or(&output), Some("shell-test")).unwrap();
                let pwd_command = "printf '__operit_pwd__%s__operit_pwd_end__\\n' \"$PWD\"";
                let expected = operit_host_api::FileSource::nativePath(&filesystem.file(base).unwrap()).unwrap();
                let marker = format!("__operit_pwd__{expected}__operit_pwd_end__");
                let process = tools.openSelectedSession("current-directory", None, Some("builtin_0"), None, Some(pwd_command.into())).unwrap();
                let mut output = Vec::new();
                while let Some(chunk) = host.nextPtySessionOutput(&process.sessionId).await.unwrap() {
                    output.extend_from_slice(&chunk);
                }
                host.closePtySession(&process.sessionId).unwrap();
                assert!(String::from_utf8_lossy(&output).contains(&marker));
                let command = host.executeInSession(&session.sessionId, pwd_command, 5000).unwrap();
                assert_eq!(command.exitCode, 0);
                assert!(command.output.contains(&marker), "{}", command.output);
                let hidden =
                    tools.executeHiddenCommand(&tool("terminal_execute", &[("command", pwd_command)]));
                assert!(hidden.success, "{:?}", hidden.error);
                let ToolResultData::HiddenTerminalCommandResultData(command) = hidden.result else {
                    panic!("Expected hidden command");
                };
                assert_eq!(command.exitCode, 0);
                assert!(command.output.contains(&marker), "{}", command.output);
                // Reuse must cd back after the user changes the live session.
                host.executeInSession(&session.sessionId, "cd /", 5000)
                    .unwrap();
                let reused = tools.createOrGetSession(&tool(
                    "terminal_create",
                    &[("session_name", "directory-test")],
                ));
                assert!(reused.success, "{:?}", reused.error);
                let pwd = host
                    .executeInSession(&session.sessionId, pwd_command, 5000)
                    .unwrap();
                assert_eq!(pwd.exitCode, 0);
                assert!(pwd.output.contains(&marker), "{}", pwd.output);
                host.closeSession(&session.sessionId).unwrap();
            })
            .await;
        }
        assert!(storage
            .exists(&format!(
                "{}/.operit/sync.json",
                operit_store::ChatOutputStore::ChatOutputStore::storagePath(&output).unwrap()
            ))
            .unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
    #[test]
    fn invalid_host_terminal_info_becomes_tool_error() {
        use operit_host_native_terminal::NativePtyTerminalHost;

        let home = std::env::temp_dir().to_string_lossy().into_owned();
        let host = NativePtyTerminalHost::loginShell("/bin/sh", "unknown-shell", &home).unwrap();
        let tools = StandardTerminalTools::new(Some(Arc::new(host)));
        let result = tools.getTerminalInfo(&AITool {
            name: "terminal_info".into(),
            parameters: vec![],
        });
        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("Error getting terminal info: invalid terminal type: unknown-shell")
        );
    }
}
