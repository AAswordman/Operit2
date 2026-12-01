//! Browser hosts forwarding through the runtime owner interaction broker.
use super::RuntimeHostInteractionService::{
    requestOwnerBrowserAutomationScoped, requestOwnerBrowserSessionAsyncScoped,
    RuntimeHostInteractionBrowserAutomationPayload, RuntimeHostInteractionBrowserSessionPayload,
};
use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use operit_host_api::{BrowserAutomationRequest, BrowserAutomationResponse, HostError, HostResult};
use operit_vfs::{VfsPath, VisualFileSystem::VisualFileSystem};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

/// Adapts browser automation operations to the Flutter owner transport.
#[derive(Clone)]
pub struct OwnerBrowserAutomationHost {
    scope: String,
    fileSystem: VisualFileSystem,
    storage: Arc<dyn operit_host_api::RuntimeStorageHost>,
}

impl OwnerBrowserAutomationHost {
    /// Creates the owner bridge with the VFS and storage of its runtime.
    pub fn new(context: &operit_host_api::HostManager::HostManager) -> HostResult<Self> {
        Ok(Self {
            scope: context.ownerInteractionScope.clone(),
            fileSystem: (context).vfs().map_err(HostError::new)?,
            storage: context
                .runtimeStorageHost
                .clone()
                .ok_or_else(|| HostError::new("Browser uploads require runtime storage"))?,
        })
    }

    /// Reads upload inputs through VFS and prepares the owner payload.
    fn fileUpload(
        &self,
        mut request: BrowserAutomationRequest,
    ) -> HostResult<BrowserAutomationResponse> {
        let parameters: BrowserFileUploadParameters = serde_json::from_str(&request.parametersJson)
            .map_err(|error| {
                HostError::new(format!("Invalid browser upload parameters: {error}"))
            })?;
        let files = parameters
            .paths()?
            .map(|paths| {
                paths
                    .iter()
                    .map(|path| {
                        let context = operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
                        let directory = context.as_ref().map(|context| context.fileDirectory(self.storage.clone()))
                            .transpose().map_err(HostError::new)?.flatten();
                        let path = self.fileSystem.resolveResourcePath(directory.as_deref(), path).map_err(HostError::new)?;
                        BrowserUploadFile::read(&self.fileSystem, &path)
                    })
                    .collect::<HostResult<Vec<_>>>()
            })
            .transpose()?;
        let payload = BrowserFileUploadOwnerParameters {
            files: serde_json::to_string(&files)
                .map_err(|error| HostError::new(error.to_string()))?,
        };
        request.parametersJson =
            serde_json::to_string(&payload).map_err(|error| HostError::new(error.to_string()))?;
        self.forward(request)
    }

    /// Persists an owner screenshot through the runtime VFS when requested.
    fn screenshot(
        &self,
        request: BrowserAutomationRequest,
    ) -> HostResult<BrowserAutomationResponse> {
        let params: serde_json::Value = serde_json::from_str(&request.parametersJson)
            .map_err(|error| HostError::new(format!("Invalid screenshot parameters: {error}")))?;
        let filename = params
            .get("filename")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let response = self.forward(request)?;
        let Some(filename) = filename else {
            return Ok(response);
        };
        let data = response
            .output
            .strip_prefix("data:image/png;base64,")
            .ok_or_else(|| HostError::new("Browser screenshot did not return PNG data"))?;
        let bytes = STANDARD
            .decode(data)
            .map_err(|error| HostError::new(error.to_string()))?;
        let context =
            operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
        let directory = context
            .as_ref()
            .map(|context| context.fileDirectory(self.storage.clone()))
            .transpose()
            .map_err(HostError::new)?
            .flatten();
        let path = self
            .fileSystem
            .resolveResourcePath(directory.as_deref(), filename)
            .map_err(HostError::new)?;
        self.fileSystem
            .writeFileBytes(&path, &bytes)
            .map_err(HostError::new)?;
        Ok(BrowserAutomationResponse { output: path })
    }

    /// Sends one prepared request and validates the owner response envelope.
    fn forward(&self, request: BrowserAutomationRequest) -> HostResult<BrowserAutomationResponse> {
        let requestId = request.requestId.clone();
        let pending = RuntimeHostInteractionBrowserAutomationPayload {
            requestId: request.requestId,
            toolName: request.toolName,
            parametersJson: request.parametersJson,
            requestedAtMillis: operit_host_api::TimeUtils::currentTimeMillisU128()
                .min(u64::MAX as u128) as u64,
        };
        let response = requestOwnerBrowserAutomationScoped(&self.scope, pending, Duration::from_secs(60))
            .map_err(HostError::new)?;
        if response.requestId != requestId {
            return Err(HostError::new(format!(
                "browser automation response requestId mismatch: {} != {requestId}",
                response.requestId
            )));
        }
        if response.success {
            return Ok(BrowserAutomationResponse {
                output: response.result,
            });
        }
        let Some(error) = response.error else {
            return Err(HostError::new("browser automation error is missing"));
        };
        Err(HostError::new(error))
    }
}

impl operit_host_api::BrowserAutomationHost for OwnerBrowserAutomationHost {
    /// Dispatches host operations to their owner-transport handlers.
    fn executeBrowserTool(
        &self,
        request: BrowserAutomationRequest,
    ) -> HostResult<BrowserAutomationResponse> {
        match request.toolName.as_str() {
            "browser_file_upload" => self.fileUpload(request),
            "browser_take_screenshot" => self.screenshot(request),
            _ => self.forward(request),
        }
    }
}

/// Describes the public upload parameters received from the tool serializer.
#[derive(serde::Deserialize)]
struct BrowserFileUploadParameters {
    paths: Option<String>,
}

impl BrowserFileUploadParameters {
    /// Decodes a selection without conflating cancellation with an empty array.
    fn paths(self) -> HostResult<Option<Vec<String>>> {
        let paths = self
            .paths
            .map(|raw| {
                serde_json::from_str::<Vec<String>>(&raw).map_err(|error| {
                    HostError::new(format!("paths must be a JSON array of file paths: {error}"))
                })
            })
            .transpose()?;
        if paths
            .as_ref()
            .is_some_and(|paths| paths.iter().any(|path| path.trim().is_empty()))
        {
            return Err(HostError::new("Browser upload paths must not be empty"));
        }
        Ok(paths)
    }
}

/// Carries one upload selection in the owner's string-valued parameter protocol.
#[derive(serde::Serialize)]
struct BrowserFileUploadOwnerParameters {
    files: String,
}

/// Carries one file across the browser owner's transport boundary.
#[derive(serde::Serialize)]
struct BrowserUploadFile {
    name: String,
    base64: String,
}

impl BrowserUploadFile {
    /// Validates and reads one file through the runtime VFS.
    fn read(fileSystem: &VisualFileSystem, path: &str) -> HostResult<Self> {
        let existence = fileSystem.fileExists(path).map_err(HostError::new)?;
        if !existence.exists || existence.isDirectory {
            return Err(HostError::new(format!(
                "Browser upload requires an existing file: {path}"
            )));
        }
        let name = path
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                HostError::new(format!("Browser upload path has no file name: {path}"))
            })?;
        let bytes = fileSystem.readFileBytes(path).map_err(|error| {
            HostError::new(format!(
                "Failed to read browser upload file {path}: {}",
                error
            ))
        })?;
        Ok(Self {
            name: name.to_string(),
            base64: STANDARD.encode(bytes),
        })
    }
}

/// Forwards browser session commands from the runtime to the Flutter owner.
#[derive(Clone)]
pub struct OwnerBrowserSessionHost { scope: String }

impl OwnerBrowserSessionHost {
    /// Creates a browser session bridge that delegates to the owner app.
    pub fn new() -> Self {
        Self { scope: String::new() }
    }

    /// Creates a session host bound to its runtime's owner namespace.
    pub fn withContext(context: &operit_host_api::HostManager::HostManager) -> Self {
        Self { scope: context.ownerInteractionScope.clone() }
    }

    /// Sends one browser session command to the owner app and waits without
    /// blocking the calling runtime worker.
    async fn requestCommand(
        &self,
        command: operit_host_api::BrowserSessionCommand,
    ) -> operit_host_api::HostResult<operit_host_api::BrowserSessionCommandResult> {
        let commandJson = serde_json::to_string(&command).map_err(|error| {
            operit_host_api::HostError::new(format!(
                "browser session command encode failed: {error}"
            ))
        })?;
        let response = requestOwnerBrowserSessionAsyncScoped(&self.scope,
            RuntimeHostInteractionBrowserSessionPayload { commandJson },
            Duration::from_secs(60),
        )
        .await
        .map_err(operit_host_api::HostError::new)?;
        serde_json::from_str(&response.resultJson).map_err(|error| {
            operit_host_api::HostError::new(format!(
                "browser session response decode failed: {error}"
            ))
        })
    }

    /// Builds a browser session command envelope.
    fn command(action: &str) -> operit_host_api::BrowserSessionCommand {
        operit_host_api::BrowserSessionCommand {
            action: action.to_string(),
            sessionId: None,
            url: None,
            script: None,
            payloadJson: String::new(),
            userAgent: None,
            headers: BTreeMap::new(),
        }
    }

    /// Requires the command result to include a browser session.
    fn requireSession(
        result: operit_host_api::BrowserSessionCommandResult,
        operation: &str,
    ) -> operit_host_api::HostResult<operit_host_api::BrowserSessionInfo> {
        result.session.ok_or_else(|| {
            operit_host_api::HostError::new(format!(
                "browser session {operation} result is missing session"
            ))
        })
    }
}

#[async_trait(?Send)]
impl operit_host_api::BrowserSessionHost for OwnerBrowserSessionHost {
    /// Lists interactive browser sessions owned by the Flutter app.
    async fn listBrowserSessions(
        &self,
    ) -> operit_host_api::HostResult<Vec<operit_host_api::BrowserSessionInfo>> {
        let result = self.requestCommand(Self::command("list")).await?;
        Ok(result.sessions)
    }

    /// Creates an interactive browser session in the Flutter app.
    async fn createBrowserSession(
        &self,
        initialUrl: &str,
        userAgent: Option<&str>,
        headers: BTreeMap<String, String>,
    ) -> operit_host_api::HostResult<operit_host_api::BrowserSessionInfo> {
        let mut command = Self::command("create");
        command.url = Some(initialUrl.to_string());
        command.userAgent = userAgent.map(str::to_string);
        command.headers = headers;
        Self::requireSession(self.requestCommand(command).await?, "create")
    }

    /// Updates a browser session owned by the Flutter app.
    async fn updateBrowserSession(
        &self,
        sessionId: &str,
        userAgent: Option<&str>,
        headers: BTreeMap<String, String>,
    ) -> operit_host_api::HostResult<operit_host_api::BrowserSessionInfo> {
        let mut command = Self::command("update");
        command.sessionId = Some(sessionId.to_string());
        command.userAgent = userAgent.map(str::to_string);
        command.headers = headers;
        Self::requireSession(self.requestCommand(command).await?, "update")
    }

    /// Submits a semantic browser command to the Flutter app.
    async fn submitBrowserCommand(
        &self,
        command: operit_host_api::BrowserSessionCommand,
    ) -> operit_host_api::HostResult<operit_host_api::BrowserSessionCommandResult> {
        self.requestCommand(command).await
    }

    /// Reads a browser session snapshot from the Flutter app.
    async fn getBrowserSessionSnapshot(
        &self,
        sessionId: &str,
    ) -> operit_host_api::HostResult<operit_host_api::BrowserSessionSnapshot> {
        let mut command = Self::command("snapshot");
        command.sessionId = Some(sessionId.to_string());
        let result = self.requestCommand(command).await?;
        let session = Self::requireSession(result.clone(), "snapshot")?;
        Ok(operit_host_api::BrowserSessionSnapshot {
            session,
            resultJson: result.resultJson,
        })
    }

    /// Closes a browser session owned by the Flutter app.
    async fn closeBrowserSession(
        &self,
        sessionId: &str,
    ) -> operit_host_api::HostResult<operit_host_api::BrowserSessionCommandResult> {
        let mut command = Self::command("close");
        command.sessionId = Some(sessionId.to_string());
        self.requestCommand(command).await
    }
}

#[cfg(test)]
mod browser_upload_tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn upload_reads_binary_files_from_vfs() {
        use operit_host_native_filesystem::PosixFileSystemHost;
        let root =
            std::env::temp_dir().join(format!("operit-browser-upload-{}", uuid::Uuid::new_v4()));
        let vfs = VisualFileSystem::builtinOnly(
            Arc::new(PosixFileSystemHost::new()),
            root.clone(),
            root.join("workspaces"),
        );
        let path = "/operitapp/data/uploads/中文 file.bin";
        vfs.makeDirectory("/operitapp/data/uploads", true).unwrap();
        vfs.writeFileBytes(path, &[0, 255, 1]).unwrap();
        let upload = BrowserUploadFile::read(&vfs, path).unwrap();
        assert_eq!(upload.name, "中文 file.bin");
        assert_eq!(STANDARD.decode(upload.base64).unwrap(), [0, 255, 1]);
        assert!(BrowserUploadFile::read(&vfs, "/operitapp/data/uploads").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Decodes the owner's public string-valued paths protocol for boundary tests.
    fn upload_paths(parameters: serde_json::Value) -> HostResult<Option<Vec<String>>> {
        let parameters: BrowserFileUploadParameters = serde_json::from_value(parameters)
            .map_err(|error| HostError::new(error.to_string()))?;
        parameters.paths()
    }

    /// Preserves cancellation and clearing as distinct upload operations.
    #[test]
    fn upload_paths_preserve_selection_intent() {
        assert_eq!(upload_paths(serde_json::json!({})).unwrap(), None);
        assert_eq!(
            upload_paths(serde_json::json!({"paths":"[]"})).unwrap(),
            Some(Vec::new())
        );
    }

    /// Rejects malformed selections instead of forwarding a fabricated upload.
    #[test]
    fn upload_paths_validate_the_host_boundary() {
        for raw in ["", "null", "{}", "42", "[1]", r#"[""]"#, r#"["  "]"#] {
            assert!(
                upload_paths(serde_json::json!({"paths":raw})).is_err(),
                "{raw}"
            );
        }
    }

    /// Keeps Unicode names, caller-defined ordering, and spaces unchanged at the host boundary.
    #[test]
    fn upload_paths_preserve_file_identity() {
        let paths = vec![
            "/tmp/中文 file.txt".to_string(),
            r"D:\uploads\second.bin".to_string(),
        ];
        let parameters = serde_json::json!({"paths":serde_json::to_string(&paths).unwrap()});
        assert_eq!(upload_paths(parameters).unwrap(), Some(paths));
    }

    /// Encodes upload intent in the exact string-valued owner parameter schema.
    #[test]
    fn owner_upload_payload_preserves_selection_intent() {
        let cancelled = BrowserFileUploadOwnerParameters {
            files: serde_json::to_string(&Option::<Vec<BrowserUploadFile>>::None).unwrap(),
        };
        let cleared = BrowserFileUploadOwnerParameters {
            files: serde_json::to_string(&Some(Vec::<BrowserUploadFile>::new())).unwrap(),
        };
        assert_eq!(
            serde_json::to_value(cancelled).unwrap(),
            serde_json::json!({"files":"null"})
        );
        assert_eq!(
            serde_json::to_value(cleared).unwrap(),
            serde_json::json!({"files":"[]"})
        );
    }
}
