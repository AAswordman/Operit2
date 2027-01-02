//! Gemini's model list describes the input budget even for uncatalogued models.
use operit_host_api::{
    HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpImageDelivery, HttpRequestData, HttpResponseData,
    HttpStreamChunkCallback, HttpStreamClosedCallback, HttpStreamHost, HttpStreamOpenedCallback,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ModelCatalog::ModelCatalog;
use operit_model::ModelConfigData::{
    ApiProviderType, ModelConfigDefaults, ModelContextSpec, ProviderProfile,
};
use operit_providers::chat::llmprovider::ModelListFetcher::ModelListFetcher;
use operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
struct TemporaryRoot(PathBuf);
impl Drop for TemporaryRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
struct ModelListHost(Mutex<Value>);
impl ModelListHost {
    fn install(response: Value) {
        static HOST: OnceLock<Arc<ModelListHost>> = OnceLock::new();
        let host = HOST.get_or_init(|| {
            let host = Arc::new(Self(Mutex::new(Value::Null)));
            operit_host_api::HostManager::setDefaultHttpHost(host.clone());
            host
        });
        *host.0.lock().unwrap() = response;
    }
}
impl HttpStreamHost for ModelListHost {
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("model discovery is buffered")
    }
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        panic!("no stream")
    }
}
#[operit_host_api::async_trait]
impl HttpHost for ModelListHost {
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        assert_eq!(
            request.url,
            "https://fixture.invalid/tenant/v1beta/models?key=fixture-key"
        );
        Ok(HttpResponseData {
            finalUrl: request.url,
            statusCode: 200,
            statusMessage: "OK".into(),
            headers: Vec::new(),
            body: serde_json::to_vec(&*self.0.lock().unwrap()).unwrap(),
        })
    }
    fn downloadFiles(
        &self,
        _: HttpDownloadRequest,
        _: HttpDownloadControl,
        _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        panic!("no downloads")
    }
}
fn provider(kind: ApiProviderType) -> ProviderProfile {
    let mut profile = ProviderProfile::new(
        String::new(),
        format!("Metadata {}", kind.name()),
        kind,
        "https://fixture.invalid/tenant/v1beta".into(),
    );
    profile.apiKey = "fixture-key".into();
    profile
}
fn item(id: &str, input: Option<Value>, output: Option<Value>) -> Value {
    let mut model =
        json!({"name":format!("models/{id}"),"supportedGenerationMethods":["generateContent"]});
    if let Some(input) = input {
        model["inputTokenLimit"] = input;
    }
    if let Some(output) = output {
        model["outputTokenLimit"] = output;
    }
    model
}

#[tokio::test]
async fn native_model_sync_retains_gemini_limits_and_existing_precedence() {
    let _guard = TEST_LOCK.lock().await;
    let root = TemporaryRoot(
        std::env::temp_dir().join(format!("operit-gemini-metadata-{}", uuid::Uuid::new_v4())),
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
    let manager = ModelConfigManager::withStorage(host);
    let uncatalogued = "fixture-relay-model-90ab51b9";
    let known = "gemini-2.5-flash";
    for kind in [ApiProviderType::GOOGLE, ApiProviderType::GEMINI_GENERIC] {
        let id = manager
            .createProviderProfile(provider(kind.clone()))
            .await
            .unwrap()
            .id;
        manager
            .createProviderModel(&id, known.into())
            .await
            .unwrap();
        let known_context = manager
            .getResolvedModelConfig(&id, known)
            .await
            .unwrap()
            .context
            .maxContextTokens;
        assert!(
            known_context > 4096,
            "the catalog must describe this known model"
        );
        // A fresh provider-list model uses the real reported input budget, not the
        // general 200k fallback. Known catalog entries retain existing precedence.
        let response = |input, output| json!({"models":[item(uncatalogued,Some(json!(input)),Some(json!(output))),item(known,Some(json!(4096)),Some(json!(2048))),item("fixture-only-output-90ab51b9",None,Some(json!(1024)))]});
        ModelListHost::install(response(32768, 8192));
        let result = manager.syncProviderModels(&id).await.unwrap();
        assert_eq!(result.totalCount, 3);
        let resolved = manager
            .getResolvedModelConfig(&id, uncatalogued)
            .await
            .unwrap();
        let profile = manager.getModelProfile(&id, uncatalogued).await.unwrap();
        eprintln!(
            "{} resolved context {} listed {:?}",
            kind.name(),
            resolved.context.maxContextTokens,
            profile.listed
        );
        assert_eq!(resolved.context.maxContextTokens, 32768);
        assert_eq!(profile.listed.as_ref().unwrap().maxOutputTokens, Some(8192));
        let known_profile = manager.getModelProfile(&id, known).await.unwrap();
        assert_eq!(
            known_profile
                .listed
                .as_ref()
                .unwrap()
                .context
                .as_ref()
                .unwrap()
                .maxContextTokens,
            4096
        );
        assert_eq!(
            manager
                .getResolvedModelConfig(&id, known)
                .await
                .unwrap()
                .context
                .maxContextTokens,
            known_context
        );
        let only_output = manager
            .getModelProfile(&id, "fixture-only-output-90ab51b9")
            .await
            .unwrap();
        assert_eq!(
            only_output.listed.as_ref().unwrap().maxOutputTokens,
            Some(1024)
        );
        assert!(only_output.listed.as_ref().unwrap().context.is_none());
        assert_eq!(
            manager
                .getResolvedModelConfig(&id, "fixture-only-output-90ab51b9")
                .await
                .unwrap()
                .context
                .maxContextTokens,
            ModelConfigDefaults::DEFAULT_MAX_CONTEXT_TOKENS
        );
        // On subsequent refresh, new remote fields persist without removing a
        // user's explicit context override.
        manager
            .updateContextForModel(
                &id,
                uncatalogued,
                ModelContextSpec {
                    maxContextTokens: 12345,
                },
            )
            .await
            .unwrap();
        ModelListHost::install(response(24576, 4096));
        assert_eq!(
            manager.syncProviderModels(&id).await.unwrap().removedCount,
            0
        );
        let profile = manager.getModelProfile(&id, uncatalogued).await.unwrap();
        let listed = profile.listed.unwrap();
        assert_eq!(listed.context.unwrap().maxContextTokens, 24576);
        assert_eq!(listed.maxOutputTokens, Some(4096));
        assert_eq!(
            manager
                .getResolvedModelConfig(&id, uncatalogued)
                .await
                .unwrap()
                .context
                .maxContextTokens,
            12345
        );
        manager
            .updateContextForModel(
                &id,
                uncatalogued,
                ModelContextSpec {
                    maxContextTokens: 24576,
                },
            )
            .await
            .unwrap();
        assert!(manager
            .getModelProfile(&id, uncatalogued)
            .await
            .unwrap()
            .contextOverride
            .is_none());
        assert_eq!(
            manager
                .getResolvedModelConfig(&id, uncatalogued)
                .await
                .unwrap()
                .context
                .maxContextTokens,
            24576
        );
    }
}

#[tokio::test]
async fn model_list_parses_only_valid_positive_integer_limits() {
    let _guard = TEST_LOCK.lock().await;
    let invalid = [
        Value::Null,
        json!(0),
        json!(-1),
        json!(1.5),
        json!("32768"),
        json!(2147483648u64),
        json!({}),
        json!(true),
    ];
    for kind in [ApiProviderType::GOOGLE, ApiProviderType::GEMINI_GENERIC] {
        let profile = provider(kind.clone());
        let catalog = ModelCatalog::provider(kind.name()).unwrap();
        let mut items = vec![
            item("valid", Some(json!(16_777_217)), Some(json!(2048))),
            item("missing", None, None),
            item("valid-input", Some(json!(32768)), Some(json!(-1))),
            item("valid-output", Some(json!(0)), Some(json!(8192))),
        ];
        for (index, val) in invalid.iter().enumerate() {
            items.push(item(
                &format!("invalid-{index}"),
                Some(val.clone()),
                Some(val.clone()),
            ));
        }
        items.push(json!({"name":"models/embedding","supportedGenerationMethods":["embedContent"],"inputTokenLimit":8192,"outputTokenLimit":1024}));
        ModelListHost::install(json!({"models":items}));
        let models = ModelListFetcher::fetch(&profile, &catalog, profile.apiKey.clone().into())
            .await
            .unwrap();
        assert_eq!(models.len(), 12);
        let model = |id: &str| models.iter().find(|model| model.modelId == id).unwrap();
        assert_eq!(
            model("valid").context.as_ref().map(|c| c.maxContextTokens),
            Some(16_777_217)
        );
        assert_eq!(
            model("valid")
                .listed
                .as_ref()
                .and_then(|l| l.maxOutputTokens),
            Some(2048)
        );
        assert_eq!(
            model("valid-input")
                .context
                .as_ref()
                .map(|c| c.maxContextTokens),
            Some(32768)
        );
        assert!(model("valid-input")
            .listed
            .as_ref()
            .and_then(|l| l.maxOutputTokens)
            .is_none());
        assert!(model("valid-output").context.is_none());
        assert_eq!(
            model("valid-output")
                .listed
                .as_ref()
                .and_then(|l| l.maxOutputTokens),
            Some(8192)
        );
        for model in models
            .iter()
            .filter(|m| m.modelId == "missing" || m.modelId.starts_with("invalid-"))
        {
            assert!(model.context.is_none());
            assert!(model
                .listed
                .as_ref()
                .and_then(|l| l.maxOutputTokens)
                .is_none());
        }
    }
}
