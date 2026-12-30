use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::RuntimeHostInteractionService::{
    requestOwnerSystemOperationAsync, RuntimeHostInteractionSystemOperationPayload,
    requestOwnerComposeFilePickerScoped,
    requestOwnerComposeFileSaveScoped, requestOwnerComposeWebViewControllerScoped, requestOwnerWebVisit,
    RuntimeHostInteractionComposeFilePickerPayload,
    RuntimeHostInteractionComposeFileSavePayload,
    RuntimeHostInteractionComposeWebViewControllerPayload, RuntimeHostInteractionWebVisitHeader,
    RuntimeHostInteractionWebVisitPayload,
};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use operit_host_api::{
    HostError, HostResult,
};

use operit_vfs::{VfsPath, VisualFileSystem::VisualFileSystem};

/// Reads the Host clock without selecting process-global storage or capabilities.
fn current_time_millis_u64() -> u64 {
    operit_host_api::TimeUtils::currentTimeMillisU128().min(u64::MAX as u128) as u64
}

/// Forwards web visits from the runtime to the Flutter owner.
#[derive(Clone)]
pub struct OwnerWebVisitHost { scope: String }

impl OwnerWebVisitHost {
    /// Creates the web visit owner bridge.
    pub fn new(scope: String) -> Self {
        Self { scope }
    }
}

impl operit_host_api::WebVisitHost for OwnerWebVisitHost {
    /// Visits one web page through the Flutter owner.
    fn visitWeb(
        &self,
        request: operit_host_api::WebVisitRequest,
    ) -> operit_host_api::HostOperationFuture<'_, operit_host_api::WebVisitResult> {
        Box::pin(async move {
            static NEXT_WEB_VISIT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);
            let requestId = format!(
                "web-visit-{}-{}",
                current_time_millis_u64(),
                NEXT_WEB_VISIT_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
            );
            let pending = RuntimeHostInteractionWebVisitPayload {
                requestId: requestId.clone(),
                url: request.url,
                headers: request
                    .headers
                    .into_iter()
                    .map(|(name, value)| RuntimeHostInteractionWebVisitHeader { name, value })
                    .collect(),
                userAgent: request.userAgent,
                includeImageLinks: request.includeImageLinks,
                requestedAtMillis: current_time_millis_u64(),
            };
            let response = requestOwnerWebVisit(&self.scope, pending, Duration::from_secs(60)).await
                .map_err(operit_host_api::HostError::new)?;
            if response.requestId != requestId {
                return Err(operit_host_api::HostError::new(format!(
                    "web visit response requestId mismatch: {} != {requestId}",
                    response.requestId
                )));
            }
            if response.success {
                let Some(result) = response.result else {
                    return Err(operit_host_api::HostError::new(
                        "web visit result is missing",
                    ));
                };
                return Ok(operit_host_api::WebVisitResult {
                    url: result.url,
                    title: result.title,
                    content: result.content,
                    metadata: result
                        .metadata
                        .into_iter()
                        .map(|entry| (entry.name, entry.value))
                        .collect(),
                    links: result
                        .links
                        .into_iter()
                        .map(|link| operit_host_api::WebVisitLinkData {
                            url: link.url,
                            text: link.text,
                        })
                        .collect(),
                    imageLinks: result.imageLinks,
                });
            }
            let Some(error) = response.error else {
                return Err(operit_host_api::HostError::new(
                    "web visit error is missing",
                ));
            };
            Err(operit_host_api::HostError::new(error))
        })
    }
}

/// Forwards Compose DSL view commands from the runtime to the Flutter owner.
#[derive(Clone)]
pub struct OwnerComposeDslWebViewHost {
    vfs: VisualFileSystem,
    scope: String,
}

impl OwnerComposeDslWebViewHost {
    /// Binds Compose host responses to the owning runtime's VFS capabilities.
    pub fn new(host: &operit_host_api::HostManager::HostManager) -> HostResult<Self> {
        Ok(Self {
            vfs: (host).vfs().map_err(HostError::new)?,
            scope: host.ownerInteractionScope.clone(),
        })
    }

    /// Requires each returned locator to address an existing resource through the VFS.
    fn validateFilePickerResult(
        &self,
        result: serde_json::Value,
        directory: bool,
    ) -> HostResult<serde_json::Value> {
        let cancelled = result
            .get("cancelled")
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| HostError::new("File-picker response requires a cancellation flag"))?;
        let files = result
            .get("files")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| HostError::new("File-picker response requires a files array"))?;
        if cancelled != files.is_empty() {
            return Err(HostError::new(
                "File-picker cancellation does not match its selection",
            ));
        }
        for file in files {
            let path = file
                .get("path")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| HostError::new("Selected resource requires a VFS path"))?;
            if file.get("uri").and_then(serde_json::Value::as_str) != Some(path) {
                return Err(HostError::new(
                    "Selected resource URI must identify its VFS path",
                ));
            }
            let canonical = operit_vfs::VfsPath::canonicalizeVfsPath(path).map_err(HostError::new)?;
            if canonical != path {
                return Err(HostError::new(
                    "Selected resource requires a canonical VFS path",
                ));
            }
            let entry = self.vfs.fileExists(path).map_err(HostError::new)?;
            if !entry.exists || entry.isDirectory != directory {
                return Err(HostError::new(
                    "Selected resource is not accessible through its VFS path",
                ));
            }
            if !directory
                && file.get("size").and_then(serde_json::Value::as_i64) != Some(entry.size)
            {
                return Err(HostError::new(
                    "Selected file size does not match its VFS resource",
                ));
            }
        }
        Ok(result)
    }
}

impl operit_host_api::ComposeDslWebViewHost for OwnerComposeDslWebViewHost {
    /// Handles one Compose DSL controller command through the Flutter owner.
    fn handleControllerCommand(
        &self,
        payload: serde_json::Value,
    ) -> operit_host_api::HostOperationFuture<'_, serde_json::Value> {
        Box::pin(async move {
            let response = requestOwnerComposeWebViewControllerScoped(&self.scope,
                RuntimeHostInteractionComposeWebViewControllerPayload {
                    commandJson: payload.to_string(),
                },
                Duration::from_secs(60),
            ).await
            .map_err(operit_host_api::HostError::new)?;
            serde_json::from_str(&response.result).map_err(|error| {
                operit_host_api::HostError::new(format!(
                    "Invalid Compose controller owner response: {error}"
                ))
            })
        })
    }

    /// Opens one Compose DSL file picker through the Flutter owner surface.
    fn openFilePicker(
        &self,
        request: operit_host_api::ComposeDslFilePickerRequest,
    ) -> operit_host_api::HostOperationFuture<'_, serde_json::Value> {
        Box::pin(async move {
            let requestJson = serde_json::to_string(&request).map_err(|error| {
                operit_host_api::HostError::new(format!(
                    "Compose DSL file picker request encode failed: {error}"
                ))
            })?;
            let response = requestOwnerComposeFilePickerScoped(&self.scope,
                RuntimeHostInteractionComposeFilePickerPayload { requestJson },
                Duration::from_secs(600),
            ).await
            .map_err(operit_host_api::HostError::new)?;
            let result = serde_json::from_str(&response.resultJson).map_err(|error| {
                HostError::new(format!("Invalid Compose file-picker owner response: {error}"))
            })?;
            self.validateFilePickerResult(
                result,
                request.picker == operit_host_api::ComposeDslFilePickerMode::Directory,
            )
        })
    }
    /// Saves text or binary content through the same Flutter owner as file selection.
    fn saveFile(
        &self,
        request: operit_host_api::ComposeDslFileSaveRequest,
    ) -> operit_host_api::HostOperationFuture<'_, serde_json::Value> {
        Box::pin(async move {
            let requestJson = serde_json::to_string(&request).map_err(|error| {
                HostError::new(format!("Compose DSL file save request encode failed: {error}"))
            })?;
            let response = requestOwnerComposeFileSaveScoped(&self.scope,
                RuntimeHostInteractionComposeFileSavePayload { requestJson },
                Duration::from_secs(600),
            ).await.map_err(HostError::new)?;
            serde_json::from_str(&response.resultJson).map_err(|error| {
                HostError::new(format!("Invalid Compose file-save owner response: {error}"))
            })
        })
    }
}

/// Executes one owner system operation with its exact expected response schema.
pub async fn ownerSystemOperation<T: serde::de::DeserializeOwned>(
    scope: &str,
    operation: &str,
    params: serde_json::Value,
) -> HostResult<T> {
    let response = requestOwnerSystemOperationAsync(scope,
        RuntimeHostInteractionSystemOperationPayload {
            operation: operation.to_string(),
            paramsJson: serde_json::to_string(&params).map_err(|error| {
                HostError::new(format!("{operation} request encode failed: {error}"))
            })?,
        },
        Duration::from_secs(120),
    ).await
    .map_err(HostError::new)?;
    if operation == "ui_automation" {
        return operit_host_api::UiAutomation::decode_ui_json(response.resultJson.as_bytes());
    }
    serde_json::from_str(&response.resultJson)
        .map_err(|error| HostError::new(format!("{operation} response decode failed: {error}")))
}

/// Forwards a floating window command without blocking the owner event loop.
pub async fn floatingWindowCommand(scope: String, request: serde_json::Value) -> HostResult<serde_json::Value> {
    let response = requestOwnerSystemOperationAsync(&scope,
        RuntimeHostInteractionSystemOperationPayload {
            operation: "floating_window".to_string(),
            paramsJson: request.to_string(),
        },
        Duration::from_secs(120),
    ).await.map_err(HostError::new)?;
    serde_json::from_str(&response.resultJson)
        .map_err(|error| HostError::new(format!("floating_window response decode failed: {error}")))
}

/// Requires an explicit success acknowledgement from an owner operation.
pub async fn ownerConfirmed(scope: &str, operation: &str, params: serde_json::Value) -> HostResult<()> {
    #[derive(serde::Deserialize)]
    struct Confirmation {
        success: bool,
    }
    let response: Confirmation = ownerSystemOperation(scope, operation, params).await?;
    if !response.success {
        return Err(HostError::new(format!(
            "{operation} was not confirmed by the owner"
        )));
    }
    Ok(())
}

/// Presents an application toast through the existing owner interaction boundary.
pub fn presentOwnerToast(scope: &str, message: &str) -> HostResult<()> {
    let scope = scope.to_owned();
    let params = serde_json::json!({ "message": message });
    operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
        "owner-toast",
        Box::new(move || Box::pin(async move {
            if let Err(error) = ownerConfirmed(&scope, "toast", params).await {
                operit_util::AppLogger::AppLogger::e("OwnerToast", &error.message);
            }
        })),
    )
}

/// Writes system clipboard text through the owner interaction boundary.
pub async fn setOwnerClipboardText(scope: &str, text: &str) -> HostResult<String> {
    #[derive(serde::Deserialize)]
    struct ClipboardWrite {
        success: bool,
        text: String,
    }
    let response: ClipboardWrite = ownerSystemOperation(scope,
        "set_clipboard_text",
        serde_json::json!({ "text": text }),
    ).await?;
    if !response.success {
        return Err(HostError::new(
            "set_clipboard_text was not confirmed by the owner",
        ));
    }
    Ok(response.text)
}


struct OwnerClipboardHost(String);

impl operit_host_api::ClipboardHost for OwnerClipboardHost {
    /// Commits file clipboard changes through the presentation owner.
    fn setClipboardFilePath(&self, path: String, cut: bool) -> operit_host_api::HostOperationFuture<'_, i64> {
        Box::pin(async move {
            ownerSystemOperation(&self.0, "set_clipboard_file", serde_json::json!({ "path": path, "cut": cut })).await
        })
    }

    /// Waits asynchronously for the owner to commit the clipboard write.
    fn setClipboardText(&self, text: &str) -> operit_host_api::HostOperationFuture<'_, String> {
        let text = text.to_owned();
        Box::pin(async move { setOwnerClipboardText(&self.0, &text).await })
    }
}

/// Installs App-owned presentation capabilities on the runtime's explicit owner scope.
pub fn installOwnerViewHosts(mut context: operit_host_api::HostManager::HostManager) -> HostResult<operit_host_api::HostManager::HostManager> {
    use super::OwnerBrowserHosts::{OwnerBrowserAutomationHost, OwnerBrowserSessionHost};
    let browser = OwnerBrowserAutomationHost::new(&context)?;
    let session = OwnerBrowserSessionHost::withContext(&context);
    let compose = OwnerComposeDslWebViewHost::new(&context)?;
    let scope = context.ownerInteractionScope.clone();
    let toast_scope = scope.clone();
    let clipboard_scope = scope.clone();
    let floating_scope = scope.clone();
    context.webVisitHost = Some(Arc::new(OwnerWebVisitHost::new(scope)));
    Ok(context.withBrowserAutomationHost(Arc::new(browser)).withBrowserSessionHost(Arc::new(session))
        .withComposeDslWebViewHost(Arc::new(compose))
        .withFloatingWindowHost(Arc::new(move |request| floatingWindowCommand(floating_scope.clone(), request)))
        .withToastHost(Arc::new(move |message: &str| presentOwnerToast(&toast_scope, message)))
        .withClipboardHost(Arc::new(OwnerClipboardHost(clipboard_scope))))
}
