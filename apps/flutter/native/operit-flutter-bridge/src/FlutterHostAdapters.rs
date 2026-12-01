use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use operit_runtime::services::RuntimeHostInteractionService::{
    requestOwnerComposeFilePicker,
    requestOwnerComposeFileSave, requestOwnerComposeWebViewController, requestOwnerWebVisit,
    RuntimeHostInteractionComposeFilePickerPayload,
    RuntimeHostInteractionComposeFileSavePayload,
    RuntimeHostInteractionComposeWebViewControllerPayload, RuntimeHostInteractionWebVisitHeader,
    RuntimeHostInteractionWebVisitPayload,
};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use async_trait::async_trait;
use operit_host_api::{
    HostError, HostResult,
};

use operit_vfs::{VfsPath, VisualFileSystem::VisualFileSystem};

use crate::current_time_millis_u64;

pub(crate) use operit_runtime::services::OwnerBrowserHosts::{
    OwnerBrowserAutomationHost as FlutterBrowserAutomationBridge,
    OwnerBrowserSessionHost as FlutterBrowserSessionBridge,
};

/// Forwards web visits from the runtime to the Flutter owner.
#[derive(Clone)]
pub(crate) struct FlutterWebVisitBridge {}

impl FlutterWebVisitBridge {
    /// Creates the web visit owner bridge.
    pub(crate) fn new() -> Self {
        Self {}
    }
}

impl operit_host_api::WebVisitHost for FlutterWebVisitBridge {
    /// Visits one web page through the Flutter owner.
    fn visitWeb(
        &self,
        request: operit_host_api::WebVisitRequest,
    ) -> operit_host_api::HostResult<operit_host_api::WebVisitResult> {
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
        let response = requestOwnerWebVisit(pending, Duration::from_secs(60))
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
    }
}

/// Forwards Compose DSL view commands from the runtime to the Flutter owner.
#[derive(Clone)]
pub(crate) struct FlutterComposeDslWebViewBridge {
    vfs: VisualFileSystem,
}

impl FlutterComposeDslWebViewBridge {
    /// Binds Compose host responses to the owning runtime's VFS capabilities.
    pub(crate) fn new(host: &operit_host_api::HostManager::HostManager) -> HostResult<Self> {
        Ok(Self {
            vfs: (host).vfs().map_err(HostError::new)?,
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

impl operit_host_api::ComposeDslWebViewHost for FlutterComposeDslWebViewBridge {
    /// Handles one Compose DSL controller command through the Flutter owner.
    fn handleControllerCommand(
        &self,
        payload: &serde_json::Value,
    ) -> operit_host_api::HostResult<serde_json::Value> {
        let response = requestOwnerComposeWebViewController(
            RuntimeHostInteractionComposeWebViewControllerPayload {
                commandJson: payload.to_string(),
            },
            Duration::from_secs(60),
        )
        .map_err(operit_host_api::HostError::new)?;
        serde_json::from_str(&response.result).map_err(|error| {
            operit_host_api::HostError::new(format!(
                "Invalid Compose controller owner response: {error}"
            ))
        })
    }

    /// Opens one Compose DSL file picker through the Flutter owner surface.
    fn openFilePicker(
        &self,
        request: operit_host_api::ComposeDslFilePickerRequest,
    ) -> operit_host_api::HostResult<serde_json::Value> {
        let requestJson = serde_json::to_string(&request).map_err(|error| {
            operit_host_api::HostError::new(format!(
                "Compose DSL file picker request encode failed: {error}"
            ))
        })?;
        let response = requestOwnerComposeFilePicker(
            RuntimeHostInteractionComposeFilePickerPayload { requestJson },
            Duration::from_secs(600),
        )
        .map_err(operit_host_api::HostError::new)?;
        let result = serde_json::from_str(&response.resultJson).map_err(|error| {
            HostError::new(format!("Invalid Compose file-picker owner response: {error}"))
        })?;
        self.validateFilePickerResult(
            result,
            request.picker == operit_host_api::ComposeDslFilePickerMode::Directory,
        )
    }
    /// Saves text or binary content through the same Flutter owner as file selection.
    fn saveFile(
        &self,
        request: operit_host_api::ComposeDslFileSaveRequest,
    ) -> operit_host_api::HostResult<serde_json::Value> {
        let requestJson = serde_json::to_string(&request).map_err(|error| {
            HostError::new(format!("Compose DSL file save request encode failed: {error}"))
        })?;
        let response = requestOwnerComposeFileSave(
            RuntimeHostInteractionComposeFileSavePayload { requestJson },
            Duration::from_secs(600),
        ).map_err(HostError::new)?;
        serde_json::from_str(&response.resultJson).map_err(|error| {
            HostError::new(format!("Invalid Compose file-save owner response: {error}"))
        })
    }
}
