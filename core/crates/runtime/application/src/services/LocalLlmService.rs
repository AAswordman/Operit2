#![allow(non_snake_case)]
use operit_host_api::{HostManager::HostManager, RuntimeStorageHost};
use operit_link::CoreCallRequest;
use operit_local_models::LocalInference::LocalChatResponse;
use operit_local_models::LocalModelProvider::LocalModelProvider;
use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex};

// All bindings on this device share the native engine's single weight cache.
static ENGINE: Mutex<()> = Mutex::const_new(());
static UNLOAD_GENERATION: AtomicUsize = AtomicUsize::new(0);

/// Keeps each generation tied to the cache lifetime in which it was submitted.
enum EngineTask {
    Generate(usize),
    Unload,
}

impl EngineTask {
    /// Captures the cache lifetime before resolving the model or queueing work.
    fn generate() -> Self {
        Self::Generate(UNLOAD_GENERATION.load(Ordering::Acquire))
    }

    /// Invalidates active and queued requests without interrupting cache destruction.
    fn cancelled(&self) -> bool {
        matches!(self, Self::Generate(id) if *id != UNLOAD_GENERATION.load(Ordering::Acquire))
    }
}

/// Serializes cache access asynchronously. The worker keeps ownership even if its caller leaves.
async fn runEngineTask<T: Send + 'static>(
    context: &HostManager,
    task: EngineTask,
    work: impl FnOnce(&(dyn Fn() -> bool + Sync)) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let scheduler = context.hostRuntimeTaskSchedulerHost.as_ref()
        .ok_or("Local inference requires a task scheduler")?;
    let name = match task {
        EngineTask::Generate(_) => "local-llm-inference",
        EngineTask::Unload => {
            UNLOAD_GENERATION.fetch_add(1, Ordering::AcqRel);
            "local-llm-unload"
        }
    };
    let guard = ENGINE.lock().await;
    if task.cancelled() {
        return Err("Local inference cancelled".into());
    }
    let (sender, receiver) = oneshot::channel();
    scheduler.scheduleHostRuntimeTask(name, Box::new(move || {
        let result = work(&|| task.cancelled() || sender.is_closed());
        drop(guard);
        let _ = sender.send(result);
    })).map_err(|error| error.to_string())?;
    receiver.await.map_err(|error| error.to_string())?
}

/// Requests cancellation before waiting for the worker to release the cached weights.
pub(crate) async fn unloadLocalLlm(context: &HostManager) -> Result<(), String> {
    let host = context.localInferenceHost.clone().ok_or("LocalInferenceHost is not configured")?;
    runEngineTask(context, EngineTask::Unload, move |_| {
        host.unloadLocalChat().map_err(|error| error.to_string())
    }).await
}

/// Identifies the automatic binding for one installation of a model revision.
pub(crate) fn localLlmBindingKey(node: &str, modelBinding: &str) -> String {
    format!("local-llm:{node}:{modelBinding}")
}

/// Allocates a stable inference Binding on the device holding these weights.
pub(crate) async fn ensureLocalLlmBinding(
    storage: Arc<dyn RuntimeStorageHost>,
    modelBinding: &str,
) -> Result<String, String> {
    let node = CoreNodeIdentityStore::new(storage.clone())
        .initialize().await?
        .nodeId;
    let key = localLlmBindingKey(&node, modelBinding);
    let store = CoreNodeBindingStore::new(storage).await?;
    match store.bindingOptional(&key)? {
        Some(binding) if binding.nodeId != node => {
            return Err("Local inference Binding no longer belongs to this device".into())
        }
        Some(_) => {}
        None => {
            if let Err(error) = store.create(&key, &node).await {
                // Another caller may have created this same binding while we waited for the journal writer.
                match store.bindingOptional(&key) {
                    Ok(Some(binding)) if binding.nodeId == node => {},
                    Ok(Some(_)) => return Err("Local inference Binding no longer belongs to this device".into()),
                    _ => return Err(error),
                }
            }
        }
    }
    Ok(key)
}

/// Uses the same Binding route and target execution permission as other Core calls.
pub(crate) async fn generateRoutedLocalLlm(
    context: HostManager,
    bindingKey: String,
    modelBinding: String,
    requestJson: String,
    settingsJson: String,
    onToken: Option<Box<dyn Fn(bool, &str) + Send>>,
) -> Result<LocalChatResponse, String> {
    generateWithRoute(
        context,
        bindingKey,
        modelBinding,
        requestJson,
        settingsJson,
        onToken,
        operit_link::coreRouteRuntime(),
    )
    .await
}

/// Resolves the owning device before executing a local inference request.
async fn generateWithRoute(
    context: HostManager,
    bindingKey: String,
    modelBinding: String,
    requestJson: String,
    settingsJson: String,
    onToken: Option<Box<dyn Fn(bool, &str) + Send>>,
    route: Option<Arc<dyn operit_link::CoreRouteRuntime>>,
) -> Result<LocalChatResponse, String> {
    let storage = context
        .runtimeStorageHost
        .clone()
        .ok_or("Local inference requires runtime storage")?;
    let request = CoreCallRequest::new(
        operit_link::nextCoreRouteRequestId("generateLocalLlm"),
        operit_link::CORE_INTERNAL_TARGET,
        "generateLocalLlm",
        operit_link::toCoreValue(
            serde_json::json!({ "bindingKey": bindingKey, "modelBinding": modelBinding,
            "requestJson": requestJson, "settingsJson": settingsJson }),
        )
        .map_err(|error| error.to_string())?,
    );
    if let Some(runtime) = route {
        if runtime
            .shouldRoute("generateLocalLlm", &request.args)
            .map_err(|error| error.to_string())?
        {
            return operit_rslink_runtime::decode_core_call_response::<LocalChatResponse>(
                runtime.call(request).await,
            )
            .map_err(|error| error.to_string());
        }
    }
    if !bindingKey.is_empty() {
        let node = CoreNodeIdentityStore::new(storage.clone())
            .initialize().await?
            .nodeId;
        let binding = CoreNodeBindingStore::new(storage.clone()).await?.binding(&bindingKey)?;
        if binding.nodeId != node {
            return Err(
                "The model's inference device is unavailable; start its Core route connection"
                    .into(),
            );
        }
    }
    executeLocalLlm(context, modelBinding, requestJson, settingsJson, onToken).await
}

/// Runs CPU-intensive native inference away from the runtime event loop.
pub(crate) async fn executeLocalLlm(
    context: HostManager,
    modelBinding: String,
    requestJson: String,
    settingsJson: String,
    onToken: Option<Box<dyn Fn(bool, &str) + Send>>,
) -> Result<LocalChatResponse, String> {
    let task = EngineTask::generate();
    let selection =
        super::LocalProviderService::LocalProviderService::parseModelBinding(modelBinding)?;
    let storage = context
        .runtimeStorageHost
        .clone()
        .ok_or("Local inference requires runtime storage")?;
    let provider =
        LocalModelProvider::forRuntimeStorage(storage).map_err(|error| error.to_string())?;
    let runtime = provider
        .resolve(
            &selection,
            operit_local_models::LocalModelManifest::LocalModelKind::Chat,
        )
        .map_err(|error| error.to_string())?;
    let (engine, relative) = match runtime.model.manifest.driver.as_ref() {
        Some(operit_local_models::LocalModelManifest::LocalModelDriver::LlamaCpp { model }) => {
            ("llama-cpp", model)
        }
        Some(operit_local_models::LocalModelManifest::LocalModelDriver::Mnn { config }) => {
            ("mnn", config)
        }
        _ => return Err("Local model has no supported chat driver".into()),
    };
    if relative.starts_with(['/', '\\']) || relative.as_bytes().get(1) == Some(&b':') {
        return Err("Local model driver entry must be relative to its model directory".into());
    }
    let modelPath = operit_vfs::VfsPath::joinVfsPath(&runtime.modelDirectory, relative)?;
    let model = context.vfs()?.file(&modelPath)?;
    let host = context.localInferenceHost.clone().ok_or("LocalInferenceHost is not configured")?;
    runEngineTask(&context, task, move |cancelled| {
        let result = host.generateLocalChat(
            engine, &model, &requestJson, &settingsJson, onToken, cancelled,
        ).map_err(|error| error.to_string())?;
        serde_json::from_str(&result).map_err(|error| error.to_string())
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_link::{
        CoreCallResponse, CoreEventStream, CoreLinkError, CoreRouteRuntime, CoreValue,
        CoreWatchRequest,
    };
    use std::{future::Future, pin::Pin, sync::Mutex};

    /// Unload immediately signals the active request and skips queued work before cache cleanup.
    #[tokio::test]
    async fn unload_cancels_active_and_queued_inference() {
        use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
        let context = HostManager::default().withHostRuntimeTaskSchedulerHost(
            Arc::new(NativeHostRuntimeTaskSchedulerHost::new()),
        );
        let active = EngineTask::generate();
        let owner = ENGINE.lock().await;
        let mut queued = Box::pin(runEngineTask(&context, EngineTask::generate(), |_| {
            Err::<(), _>("stale work reached the native worker".to_string())
        }));
        assert!(futures_util::poll!(&mut queued).is_pending());
        assert!(!active.cancelled());
        let mut unload = Box::pin(runEngineTask(&context, EngineTask::Unload, |_| Ok(())));
        assert!(futures_util::poll!(&mut unload).is_pending());
        assert!(active.cancelled());
        drop(owner);
        assert_eq!(queued.await.unwrap_err(), "Local inference cancelled");
        unload.await.unwrap();
        assert!(!EngineTask::generate().cancelled());
    }

    /// Requests for a previously unseen model must converge on its single local binding.
    #[tokio::test]
    async fn simultaneous_first_requests_share_a_single_local_binding() {
        use operit_store::SyncOperationStore::{SyncClock, SyncOperationStore};
        use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
        let root = std::env::temp_dir().join(format!("operit-llm-binding-race-{}", uuid::Uuid::new_v4()));
        let storage: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
            root.clone(), root.join("workspace"),
        ));
        let node = CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap().nodeId;
        let store = CoreNodeBindingStore::new(storage.clone()).await.unwrap();
        let mut keys = Vec::new();
        for revision in 0..8 {
            let model = format!("model@{revision}");
            let key = localLlmBindingKey(&node, &model);
            assert!(store.bindingOptional(&key).unwrap().is_none());
            let results = futures_util::future::join_all((0..24).map(|_| ensureLocalLlmBinding(storage.clone(), &model))).await;
            let errors: Vec<_> = results.iter().filter_map(|r| r.as_ref().err()).collect();
            assert!(errors.is_empty(), "concurrent first requests failed: {errors:?}");
            assert!(results.iter().all(|r| r.as_ref().unwrap() == &key));
            let binding = store.binding(&key).unwrap();
            assert_eq!(binding.nodeId, node);
            assert_eq!(binding.generation, 1);
            keys.push(key);
        }
        let journal = SyncOperationStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH);
        let operations = journal.operationsSince(&SyncClock::empty(), &["binding".into()], 100).await.unwrap();
        for key in keys {
            assert_eq!(operations.iter().filter(|op| op.entityId == key).count(), 1);
        }
        // A real remote ownership conflict must never be silently treated as success.
        let remote_model = "foreign@1";
        let key = localLlmBindingKey(&node, remote_model);
        store.create(&key, "another-node").await.unwrap();
        assert!(ensureLocalLlmBinding(storage, remote_model).await.unwrap_err().contains("no longer belongs to this device"));
        assert_eq!(store.binding(&key).unwrap().nodeId, "another-node");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[derive(Default)]
    struct InferenceRoute {
        requests: Mutex<Vec<CoreCallRequest>>,
    }
    impl CoreRouteRuntime for InferenceRoute {
        fn shouldRoute(&self, method: &str, _args: &CoreValue) -> Result<bool, CoreLinkError> {
            assert_eq!(method, "generateLocalLlm");
            Ok(true)
        }
        fn call(
            &self,
            request: CoreCallRequest,
        ) -> Pin<Box<dyn Future<Output = CoreCallResponse>>> {
            let response = CoreCallResponse::ok(request.requestId.clone(), operit_link::toCoreValue(
                serde_json::json!({"text":"remote inference", "metadata":{"inputTokens":3,"outputTokens":2}})).unwrap());
            self.requests.lock().unwrap().push(request);
            Box::pin(async move { response })
        }
        fn watch(
            &self,
            _: CoreWatchRequest,
        ) -> Pin<Box<dyn Future<Output = Result<CoreEventStream, CoreLinkError>>>> {
            Box::pin(async { Err(CoreLinkError::new("UNUSED", "unused")) })
        }
    }

    #[tokio::test]
    async fn inference_routes_without_local_weights_or_chat_migration() {
        let root = std::env::temp_dir().join(format!("operit-llm-route-{}", uuid::Uuid::new_v4()));
        let storage: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
            root.clone(),
            root.join("workspace"),
        ));
        let route = Arc::new(InferenceRoute::default());
        let context = HostManager::default().withRuntimeStorageHost(storage);
        let response = generateWithRoute(
            context,
            "remote-model-binding".into(),
            "qwen@revision".into(),
            r#"{"messages":[{"role":"user","content":"hello"}]}"#.into(),
            "{}".into(),
            None,
            Some(route.clone()),
        )
        .await
        .unwrap();
        assert_eq!(response.text, "remote inference");
        let requests = route.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].target, operit_link::CORE_INTERNAL_TARGET);
        let args: Value = operit_link::fromCoreValue(requests[0].args.clone()).unwrap();
        assert_eq!(args["bindingKey"], "remote-model-binding");
        assert_eq!(args["modelBinding"], "qwen@revision");
        assert_eq!(args.as_object().unwrap().len(), 4);
        assert!(!root.join("models").exists());
    }

    #[tokio::test]
    async fn unavailable_remote_inference_never_falls_back_to_this_device() {
        let root =
            std::env::temp_dir().join(format!("operit-llm-offline-{}", uuid::Uuid::new_v4()));
        let storage: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
            root.clone(),
            root.join("workspace"),
        ));
        CoreNodeBindingStore::new(storage.clone())
            .await
            .unwrap()
            .create("remote-model", "another-node").await
            .unwrap();
        let context = HostManager::default().withRuntimeStorageHost(storage);
        let error = generateWithRoute(
            context,
            "remote-model".into(),
            "qwen@revision".into(),
            "{}".into(),
            "{}".into(),
            None,
            None,
        )
        .await
        .unwrap_err();
        assert!(error.contains("inference device is unavailable"), "{error}");
        std::fs::remove_dir_all(root).unwrap();
    }
}
