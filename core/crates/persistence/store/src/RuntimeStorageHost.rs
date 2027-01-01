use std::path::Path;
use std::sync::Arc;

use arc_swap::ArcSwapOption;

use operit_host_api::{HostSecretStore, RuntimeSqliteHost, RuntimeStorageHost};
use operit_util::RuntimeStorageLayout::{RUNTIME_ROOT_PATH_PREFIX, WORKSPACE_ROOT_PATH_PREFIX};

use crate::RuntimeStorePaths::RuntimeStorePaths;

/// Transfer owned input and any active lease to the Host until the operation has finished.
/// Dropping the receiver cannot release a connection while the Host is still using it.
pub(crate) async fn storageOperation<T: Send + 'static>(
    host: &dyn RuntimeStorageHost,
    name: &'static str,
    operation: impl FnOnce() -> T + Send + 'static,
) -> operit_host_api::HostResult<T> {
    storageFuture(host, name, async move { operation() }).await
}

/// Await admission without retaining the caller's worker. Once started, commit and notification
/// share one Host task so cancellation never requires submitting a second task after a commit.
pub(crate) async fn storageFuture<T: Send + 'static>(
    host: &dyn RuntimeStorageHost,
    name: &'static str,
    operation: impl std::future::Future<Output = T> + Send + 'static,
) -> operit_host_api::HostResult<T> {
    use crate::SyncOperationStore::RESTORING;
    let restoring = RESTORING.try_with(|_| ()).is_ok();
    let notices = crate::SyncOperationStore::CommitNotices::current();
    let (complete, result) = tokio::sync::oneshot::channel();
    host.submitStorageTask(name, Box::pin(async move {
        if complete.is_closed() {
            drop(operation);
            return;
        }
        let work = async move {
            match notices {
                Some(queue) => queue.scope(operation).await,
                None => operation.await,
            }
        };
        let output = if restoring { RESTORING.scope((), work).await } else { work.await };
        let _ = complete.send(output);
    })).await?;
    result.await.map_err(|_| operit_host_api::HostError::new(format!("Host stopped storage operation {name}")))
}

/// Registers the runtime storage host used by store helpers and repositories.
#[allow(non_snake_case)]
pub fn setDefaultRuntimeStorageHost(host: Arc<dyn RuntimeStorageHost>) {
    DEFAULT_RUNTIME_STORAGE_HOST.store(Some(Arc::new(host)));
}

/// Registers the SQLite host used by database-backed runtime stores.
#[allow(non_snake_case)]
pub fn setDefaultRuntimeSqliteHost(host: Arc<dyn RuntimeSqliteHost>) {
    DEFAULT_RUNTIME_SQLITE_HOST.store(Some(Arc::new(host)));
}

/// Registers the host secret store used by encrypted runtime stores.
#[allow(non_snake_case)]
pub fn setDefaultHostSecretStore(host: Arc<dyn HostSecretStore>) {
    DEFAULT_HOST_SECRET_STORE.store(Some(Arc::new(host)));
}

/// Installs the runtime storage host only when the process default is still unowned.
///
/// Returns `false` when an earlier application already registered a host: that application
/// keeps the process-default slot and this caller must rely on its own explicit hosts.
/// Later `OperitApplication` instances assembling in one process call this instead of
/// [`setDefaultRuntimeStorageHost`] so a second identity never hijacks the first.
#[allow(non_snake_case)]
pub fn installDefaultRuntimeStorageHostIfAbsent(host: Arc<dyn RuntimeStorageHost>) -> bool {
    DEFAULT_RUNTIME_STORAGE_HOST.compare_and_swap(&None::<Arc<Arc<dyn RuntimeStorageHost>>>, Some(Arc::new(host))).is_none()
}

/// Returns the registered runtime storage host.
#[allow(non_snake_case)]
pub fn defaultRuntimeStorageHost() -> Arc<dyn RuntimeStorageHost> {
    defaultRuntimeStorageHostOption().expect("default runtime storage host is not registered")
}

/// Returns the registered runtime storage host without requiring runtime initialization.
#[allow(non_snake_case)]
pub fn defaultRuntimeStorageHostOption() -> Option<Arc<dyn RuntimeStorageHost>> {
    DEFAULT_RUNTIME_STORAGE_HOST.load().as_deref().cloned()
}

/// Installs the runtime SQLite host only when the process default is still unowned.
///
/// Returns `false` when an earlier application already registered a host; see
/// [`installDefaultRuntimeStorageHostIfAbsent`] for the ownership semantics.
#[allow(non_snake_case)]
pub fn installDefaultRuntimeSqliteHostIfAbsent(host: Arc<dyn RuntimeSqliteHost>) -> bool {
    DEFAULT_RUNTIME_SQLITE_HOST.compare_and_swap(&None::<Arc<Arc<dyn RuntimeSqliteHost>>>, Some(Arc::new(host))).is_none()
}

/// Returns the registered runtime SQLite host.
#[allow(non_snake_case)]
pub fn defaultRuntimeSqliteHost() -> Arc<dyn RuntimeSqliteHost> {
    defaultRuntimeSqliteHostOption().expect("default runtime sqlite host is not registered")
}

/// Returns the registered SQLite capability when runtime assembly has supplied it.
#[allow(non_snake_case)]
pub fn defaultRuntimeSqliteHostOption() -> Option<Arc<dyn RuntimeSqliteHost>> {
    DEFAULT_RUNTIME_SQLITE_HOST.load().as_deref().cloned()
}
/// Installs the host secret store only when the process default is still unowned.
///
/// Returns `false` when an earlier application already registered a store; see
/// [`installDefaultRuntimeStorageHostIfAbsent`] for the ownership semantics.
#[allow(non_snake_case)]
pub fn installDefaultHostSecretStoreIfAbsent(host: Arc<dyn HostSecretStore>) -> bool {
    DEFAULT_HOST_SECRET_STORE.compare_and_swap(&None::<Arc<Arc<dyn HostSecretStore>>>, Some(Arc::new(host))).is_none()
}

/// Returns the registered host secret store.
#[allow(non_snake_case)]
pub fn defaultHostSecretStore() -> Arc<dyn HostSecretStore> {
    defaultHostSecretStoreOption().expect("default host secret store is not registered")
}

/// Returns the registered host secret store when one is available.
#[allow(non_snake_case)]
pub fn defaultHostSecretStoreOption() -> Option<Arc<dyn HostSecretStore>> {
    DEFAULT_HOST_SECRET_STORE.load().as_deref().cloned()
}

/// Converts an absolute runtime path into the host-relative storage path.
#[allow(non_snake_case)]
pub fn runtimeStoragePath(path: &Path) -> String {
    let paths = RuntimeStorePaths::default();
    if let Ok(relative) = path.strip_prefix(paths.runtime_dir()) {
        return format!(
            "{RUNTIME_ROOT_PATH_PREFIX}{}",
            relative.to_string_lossy().replace('\\', "/")
        );
    }
    if let Ok(relative) = path.strip_prefix(paths.workspace_dir()) {
        return format!(
            "{WORKSPACE_ROOT_PATH_PREFIX}{}",
            relative.to_string_lossy().replace('\\', "/")
        );
    }
    panic!(
        "runtime storage path must be under {} or {}",
        paths.runtime_dir().display(),
        paths.workspace_dir().display()
    )
}

static DEFAULT_RUNTIME_STORAGE_HOST: ArcSwapOption<Arc<dyn RuntimeStorageHost>> = ArcSwapOption::const_empty();
static DEFAULT_RUNTIME_SQLITE_HOST: ArcSwapOption<Arc<dyn RuntimeSqliteHost>> = ArcSwapOption::const_empty();
static DEFAULT_HOST_SECRET_STORE: ArcSwapOption<Arc<dyn HostSecretStore>> = ArcSwapOption::const_empty();
