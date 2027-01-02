//! A paginated provider inventory is authoritative only after all pages succeed.
use operit_host_api::{
    HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpImageDelivery, HttpRequestData, HttpResponseData,
    HttpStreamChunkCallback, HttpStreamClosedCallback, HttpStreamHost, HttpStreamOpenedCallback,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::{ApiProviderType, ProviderProfile};
use operit_runtime::data::preferences::{
    FunctionalConfigManager::FunctionalConfigManager, ModelConfigManager::ModelConfigManager,
};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

struct TemporaryRoot(PathBuf);
impl Drop for TemporaryRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct InventoryHost {
    responses: Mutex<VecDeque<(i32, Value)>>,
    requests: Mutex<Vec<String>>,
}
impl InventoryHost {
    fn install(responses: Vec<(i32, Value)>) -> Arc<Self> {
        static HOST: OnceLock<Arc<InventoryHost>> = OnceLock::new();
        let host = HOST
            .get_or_init(|| {
                let host = Arc::new(Self {
                    responses: Mutex::new(VecDeque::new()),
                    requests: Mutex::new(Vec::new()),
                });
                operit_host_api::HostManager::setDefaultHttpHost(host.clone());
                host
            })
            .clone();
        *host.responses.lock().unwrap() = responses.into();
        host.requests.lock().unwrap().clear();
        host
    }
    fn request_count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}
impl HttpStreamHost for InventoryHost {
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("model list should be buffered")
    }
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        panic!("no stream was opened")
    }
}
#[operit_host_api::async_trait]
impl HttpHost for InventoryHost {
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        self.requests.lock().unwrap().push(request.url.clone());
        let (status, body) = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected inventory request");
        Ok(HttpResponseData {
            finalUrl: request.url,
            statusCode: status,
            statusMessage: String::new(),
            headers: Vec::new(),
            body: serde_json::to_vec(&body).unwrap(),
        })
    }
    fn downloadFiles(
        &self,
        _: HttpDownloadRequest,
        _: HttpDownloadControl,
        _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        panic!("no file download")
    }
}
fn gemini(ids: &[&str], token: Option<&str>) -> Value {
    let mut page = json!({"models":ids.iter().map(|id| json!({"name":format!("models/{id}"),"supportedGenerationMethods":["generateContent"]})).collect::<Vec<_>>()});
    if let Some(token) = token {
        page["nextPageToken"] = json!(token);
    }
    page
}
fn anthropic(ids: &[&str], token: Option<&str>) -> Value {
    json!({"data":ids.iter().map(|id| json!({"id":id})).collect::<Vec<_>>(),"has_more": token.is_some(), "last_id": token})
}

#[tokio::test]
async fn paginated_sync_preserves_native_model_settings_and_function_bindings() {
    let root = TemporaryRoot(
        std::env::temp_dir().join(format!("operit-pagination-{}", uuid::Uuid::new_v4())),
    );
    let host = Arc::new(NativeRuntimeStorageHost::new(
        root.0.join("runtime"),
        root.0.join("workspaces"),
    ));
    operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(host.clone());
    operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(host.clone());
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
    ));
    let manager = ModelConfigManager::withStorage(host.clone());
    let functional = FunctionalConfigManager::withStorage(host.clone());
    for (kind, page) in [
        (
            ApiProviderType::GEMINI_GENERIC,
            gemini as fn(&[&str], Option<&str>) -> Value,
        ),
        (
            ApiProviderType::ANTHROPIC_GENERIC,
            anthropic as fn(&[&str], Option<&str>) -> Value,
        ),
    ] {
        let mut provider = ProviderProfile::new(
            String::new(),
            format!("Inventory {}", kind.name()),
            kind,
            "https://fixture.invalid/tenant/v1".into(),
        );
        provider.apiKey = "fixture-key".into();
        let id = manager.createProviderProfile(provider).await.unwrap().id;
        let initial =
            InventoryHost::install(vec![(200, page(&["first-page", "later-page"], None))]);
        let result = manager.syncProviderModels(&id).await.unwrap();
        assert_eq!(result.totalCount, 2);
        assert_eq!(initial.request_count(), 1);
        let mut profile = manager.getProviderProfile(&id).await.unwrap();
        let later = profile
            .models
            .iter_mut()
            .find(|m| m.id == "later-page")
            .unwrap();
        assert!(!later.custom);
        later.capabilitiesOverride.toolCall = Some(false);
        manager.updateProviderProfile(profile).await.unwrap();
        manager
            .createProviderModel(&id, "manual-local-alias".into())
            .await
            .unwrap();
        functional
            .setModelForFunction(FunctionType::CHAT, id.clone(), "later-page".into())
            .await
            .unwrap();
        functional
            .setModelForFunction(FunctionType::SUMMARY, id.clone(), "later-page".into())
            .await
            .unwrap();
        let paginated = InventoryHost::install(vec![
            (200, page(&["first-page"], Some("next"))),
            (200, page(&["later-page"], None)),
        ]);
        let result = manager.syncProviderModels(&id).await.unwrap();
        let profile = manager.getProviderProfile(&id).await.unwrap();
        let chat = functional
            .getModelBindingForFunction(FunctionType::CHAT)
            .await
            .unwrap();
        let summary = functional
            .getModelBindingForFunction(FunctionType::SUMMARY)
            .await
            .unwrap();
        eprintln!(
            "{} sync: requests={} removed={} count={} model_ids={:?} chat={} summary={}",
            profile.providerType.name(),
            paginated.request_count(),
            result.removedCount,
            result.totalCount,
            profile
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            chat.modelId,
            summary.modelId
        );
        assert_eq!(result.removedCount, 0);
        assert!(result.bindingAdjustments.is_empty());
        assert_eq!(result.totalCount, 3);
        assert_eq!(chat.modelId, "later-page");
        assert_eq!(summary.modelId, "later-page");
        assert_eq!(
            profile
                .models
                .iter()
                .find(|m| m.id == "later-page")
                .unwrap()
                .capabilitiesOverride
                .toolCall,
            Some(false)
        );
        assert!(
            profile
                .models
                .iter()
                .any(|m| m.id == "manual-local-alias" && m.custom)
        );
        assert_eq!(paginated.request_count(), 2);
        let before = serde_json::to_value(&profile).unwrap();
        let failed = InventoryHost::install(vec![
            (200, page(&["first-page"], Some("next"))),
            (503, json!({"error":"fixture"})),
        ]);
        assert!(manager.syncProviderModels(&id).await.is_err());
        assert_eq!(failed.request_count(), 2);
        assert_eq!(
            serde_json::to_value(manager.getProviderProfile(&id).await.unwrap()).unwrap(),
            before
        );
        assert_eq!(
            functional
                .getModelBindingForFunction(FunctionType::CHAT)
                .await
                .unwrap()
                .modelId,
            "later-page"
        );
        assert_eq!(
            functional
                .getModelBindingForFunction(FunctionType::SUMMARY)
                .await
                .unwrap()
                .modelId,
            "later-page"
        );
    }
}
