#![allow(non_snake_case)]

use super::ToolArguments::{decodeArguments, RequestArguments};
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_vfs::VfsPath;
use crate::tools::ToolInvocation::prepareInvocation;
use crate::tools::ToolResultDataClasses::{StorageRequestResultData, ToolResultData};
use crate::ToolExecutionManager::{
    PreparedToolInvocation, SharedToolExecutor, ToolCall, ToolEffect, ToolInvocationContext,
};
use operit_plugin_sdk::js_sdk::storage::StorageRequest;

use operit_store::SyncOperationStore::SyncOperationStore;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;

/// Executes owner-authenticated storage operations through the registered tool pipeline.
pub(crate) struct StorageToolExecutor;

impl SharedToolExecutor for StorageToolExecutor {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        checkAccess: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        let args: RequestArguments<StorageRequest> = decodeArguments(request)?;
        let effect = match &args.request {
            StorageRequest::PreferencesData { .. }
            | StorageRequest::PreferencesBeginEdit { .. }
            | StorageRequest::PreferencesCancelEdit { .. }
            | StorageRequest::GetMany { .. }
            | StorageRequest::Query { .. }
            | StorageRequest::Get { .. }
            | StorageRequest::List { .. }
            | StorageRequest::Close { .. } => ToolEffect::READ,
            _ => ToolEffect::WRITE,
        };
        Ok(prepareInvocation(
            request,
            checkAccess,
            effect,
            async move {
                let scheduler = operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost();
                let context = context.clone();
                let (mut sender, receiver) = tokio::sync::oneshot::channel();
                scheduler.scheduleHostRuntimeAsyncTask("plugin-storage", Box::new(move || {
                    Box::pin(async move {
                        tokio::select! {
                            biased;
                            _ = sender.closed() => {},
                            result = context.clone().scope(executePluginStorage(args.request, &context)) => {
                                let _ = sender.send(result);
                            }
                        }
                    })
                })).map_err(|error| error.to_string())?;
                let result = receiver.await.map_err(|_| "Plugin storage task ended without a result")??;
                Ok(ToolResultData::StorageRequestResultData(result))
            },
        ))
    }
}

#[path = "storage_admission.rs"]
mod storage_admission;

/// Count serialized bytes without keeping a second copy of the request.
fn requestBytes(request: &StorageRequest) -> Result<usize, String> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, request).map_err(|error| error.to_string())?;
    Ok(counter.0)
}

/// Executes plugin storage through the current engine's owned session and runtime Hosts.
pub(crate) async fn executePluginStorage(
    mut request: StorageRequest,
    context: &ToolInvocationContext,
) -> Result<StorageRequestResultData, String> {
    static GATE: std::sync::OnceLock<storage_admission::Gate> = std::sync::OnceLock::new();
    let owner = context.requirePluginOwner()?;
    let registry = context.host().getOrCreatePackageManager();
    let generation = || registry.lock().map(|r| r.storage_registry_generation())
        .map_err(|_| "Package manager mutex poisoned".to_string());
    let before = generation()?;
    let key = format!("{:p}:{owner}", std::sync::Arc::as_ptr(&registry));
    let write = !matches!(&request, StorageRequest::Query { .. } | StorageRequest::Get { .. }
        | StorageRequest::GetMany { .. } | StorageRequest::List { .. } | StorageRequest::Changes { .. }
        | StorageRequest::PreferencesData { .. });
    // Waiting callers own their request. No detached work is submitted on cancellation.
    let _permit = GATE.get_or_init(Default::default).acquire(key, requestBytes(&request)?, write).await?;
    if context.requirePluginOwner()? != owner || !std::sync::Arc::ptr_eq(&registry, &context.host().getOrCreatePackageManager())
        || generation()? != before
    {
        return Err("storage_owner_changed".into());
    }
    let hosts = context.host().getContext();
    let storage = hosts
        .runtimeStorageHost
        .ok_or("RuntimeStorageHost is not registered")?;
    if let StorageRequest::Open { path, .. } | StorageRequest::OpenPreferences { path, .. } = &mut request {
        *path = resolve_plugin_storage_path(path)?;
    }
    let session = &context.host().storageSession;
    let response = if session.isPreferencesRequest(&request).map_err(|error| error.to_string())? {
        session.requestPreferences(storage, request).await
    } else {
        let sqlite = hosts.runtimeSqliteHost.ok_or("RuntimeSqliteHost is not registered")?;
        let deviceId = SyncOperationStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH)
            .localDeviceId().await.map_err(|error| error.to_string())?;
        session.request(sqlite, storage, request, &deviceId).await
    }.map_err(|error| error.to_string())?;
    Ok(StorageRequestResultData::from(response))
}

/// Converts virtual addresses and logical storage keys to one validated runtime storage identity.
pub(crate) fn resolve_plugin_storage_path(
    path: &str,
) -> Result<String, String> {
    let normalized = path.replace('\\', "/");
    if normalized.starts_with("runtime/") {
        let path = VfsPath::runtimeDataPath(&normalized)?;
        let relative = VfsPath::relativePath("/operitapp/data", &path)?.ok_or("Storage path is outside runtime data")?;
        return Ok(format!("runtime/{relative}"));
    }
    for root in ["/app/data", "/operitapp/data"] {
        if normalized != root && !normalized.starts_with(&format!("{root}/")) { continue; }
        let relative = VfsPath::relativePath(root, &normalized)
            .map_err(|error| error.to_string())?;
        if let Some(relative) = relative {
            return Ok(format!("runtime/{relative}"));
        }
    }
    Err("Storage path must use a runtime VFS address or a registered runtime/ storage key".into())
}
