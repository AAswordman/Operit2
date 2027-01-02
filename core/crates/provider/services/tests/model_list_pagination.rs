//! Exercises the production discovery API against isolated scripted HTTP responses.
use operit_host_api::{
    HostError, HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpImageDelivery, HttpRequestData, HttpResponseData,
    HttpStreamChunkCallback, HttpStreamClosedCallback, HttpStreamHost, HttpStreamOpenedCallback,
};
use operit_model::{
    ModelCatalog::ModelCatalog,
    ModelConfigData::{ApiProviderType, ProviderProfile},
};
use operit_providers::chat::llmprovider::{
    ApiKeyProvider::{ApiKeyOutcome, KeyGetter},
    ModelListFetcher::ModelListFetcher,
};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

static HOST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct ScriptHost {
    responses: Mutex<VecDeque<(i32, Value)>>,
    requests: Mutex<Vec<HttpRequestData>>,
}
impl ScriptHost {
    fn install(responses: Vec<(i32, Value)>) -> Arc<Self> {
        static HOST: OnceLock<Arc<ScriptHost>> = OnceLock::new();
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
    fn requests(&self) -> Vec<HttpRequestData> {
        self.requests.lock().unwrap().clone()
    }
}
impl HttpStreamHost for ScriptHost {
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("model discovery must use buffered HTTP")
    }
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        panic!("no stream was opened")
    }
}
#[operit_host_api::async_trait]
impl HttpHost for ScriptHost {
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        self.requests.lock().unwrap().push(request.clone());
        let (status, body) = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| HostError::new("unexpected model discovery request"))?;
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
        panic!("no file downloads")
    }
}
fn provider(kind: ApiProviderType) -> ProviderProfile {
    let mut provider = ProviderProfile::new(
        "fixture".into(),
        "Fixture".into(),
        kind,
        "https://fixture.invalid/tenant/v1".into(),
    );
    provider.customHeaders = r#"{"X-Custom":"kept"}"#.into();
    provider
}
fn gemini_model(id: &str, methods: &[&str]) -> Value {
    json!({"name":format!("models/{id}"), "supportedGenerationMethods":methods})
}
fn anthro_page(id: &str, more: bool, last: Value) -> Value {
    json!({"data":[{"id":id}],"has_more":more,"last_id":last})
}
fn query(request: &HttpRequestData, name: &str) -> Option<String> {
    url::Url::parse(&request.url)
        .unwrap()
        .query_pairs()
        .find_map(|(k, v)| (k == name).then(|| v.into_owned()))
}
fn header(request: &HttpRequestData, name: &str) -> Option<String> {
    request
        .headers
        .iter()
        .find_map(|(k, v)| k.eq_ignore_ascii_case(name).then(|| v.clone()))
}
async fn fetch_models(
    provider: &ProviderProfile,
    getter: KeyGetter,
) -> Result<Vec<String>, String> {
    let catalog = ModelCatalog::provider(provider.providerType.name()).unwrap();
    ModelListFetcher::fetch(provider, &catalog, getter)
        .await
        .map(|models| models.into_iter().map(|m| m.modelId).collect())
}

#[tokio::test]
async fn gemini_keeps_paging_past_non_generation_items_and_sorts_the_complete_list() {
    let _guard = HOST_LOCK.lock().await;
    let opaque = "cursor+/=&?# with spaces";
    let host = ScriptHost::install(vec![
        (
            200,
            json!({"models":[gemini_model("embedding", &["embedContent"])],"nextPageToken":opaque}),
        ),
        (
            200,
            json!({"models":[gemini_model("zeta", &["generateContent"]),gemini_model("beta", &["generateContent"])],"nextPageToken":"last"}),
        ),
        (
            200,
            json!({"models":[gemini_model("alpha", &["generateContent"])]}),
        ),
    ]);
    let result = fetch_models(
        &provider(ApiProviderType::GEMINI_GENERIC),
        "fixture-key".into(),
    )
    .await
    .unwrap();
    assert_eq!(result, ["alpha", "beta", "zeta"]);
    let requests = host.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests
            .iter()
            .map(|r| query(r, "pageToken"))
            .collect::<Vec<_>>(),
        [None, Some(opaque.to_owned()), Some("last".to_owned())]
    );
    for request in requests {
        let url = url::Url::parse(&request.url).unwrap();
        assert_eq!(url.host_str(), Some("fixture.invalid"));
        assert_eq!(url.path(), "/tenant/v1/models");
        assert!(url.fragment().is_none());
        assert_eq!(query(&request, "key").as_deref(), Some("fixture-key"));
        assert_eq!(header(&request, "X-Custom").as_deref(), Some("kept"));
        assert!(header(&request, "Authorization").is_none());
    }
}

#[tokio::test]
async fn anthropic_follows_after_id_and_keeps_order_and_custom_authentication() {
    let _guard = HOST_LOCK.lock().await;
    let host = ScriptHost::install(vec![
        (200, anthro_page("zeta", true, json!("last+/&=?#"))),
        (200, anthro_page("alpha", false, Value::Null)),
    ]);
    let mut provider = provider(ApiProviderType::ANTHROPIC_GENERIC);
    provider.customHeaders = r#"{"x-api-key":"explicit-fixture","X-Custom":"kept"}"#.into();
    let models = fetch_models(&provider, "unused".into()).await.unwrap();
    assert_eq!(models, ["zeta", "alpha"]);
    let requests = host.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(query(&requests[0], "after_id"), None);
    assert_eq!(
        query(&requests[1], "after_id").as_deref(),
        Some("last+/&=?#")
    );
    for request in requests {
        assert_eq!(
            header(&request, "x-api-key").as_deref(),
            Some("explicit-fixture")
        );
        assert_eq!(
            header(&request, "anthropic-version").as_deref(),
            Some("2023-06-01")
        );
        assert_eq!(header(&request, "X-Custom").as_deref(), Some("kept"));
    }
}

#[tokio::test]
async fn failed_malformed_or_cyclic_continuations_never_return_partial_lists() {
    let _guard = HOST_LOCK.lock().await;
    let google = provider(ApiProviderType::GOOGLE);
    let first =
        json!({"models":[gemini_model("first", &["generateContent"])],"nextPageToken":"cursor"});
    for (status, body) in [
        (503, json!({"error":"temporary"})),
        (
            200,
            json!({"models":[gemini_model("second", &["generateContent"])],"nextPageToken":"cursor"}),
        ),
        (
            200,
            json!({"models":[gemini_model("second", &["generateContent"])],"nextPageToken":17}),
        ),
        (200, json!({"unexpected":[]})),
    ] {
        let host = ScriptHost::install(vec![(200, first.clone()), (status, body)]);
        assert!(fetch_models(&google, "fixture-key".into()).await.is_err());
        assert_eq!(host.requests().len(), 2);
    }
    let claude = provider(ApiProviderType::ANTHROPIC);
    for body in [
        anthro_page("first", true, Value::Null),
        anthro_page("first", true, json!("")),
        json!({"data":[{"id":"first"}],"has_more":"true"}),
    ] {
        let host = ScriptHost::install(vec![(200, body)]);
        assert!(fetch_models(&claude, "fixture-key".into()).await.is_err());
        assert_eq!(host.requests().len(), 1);
    }
}

#[tokio::test]
async fn discovery_keeps_successful_account_affinity_and_preserves_initial_failover() {
    let _guard = HOST_LOCK.lock().await;
    let claude = provider(ApiProviderType::ANTHROPIC);
    fn scripted_keys(keys: &[&str]) -> (KeyGetter, Arc<Mutex<Vec<(String, ApiKeyOutcome)>>>) {
        let keys = Arc::new(Mutex::new(
            keys.iter()
                .map(|key| key.to_string())
                .collect::<VecDeque<_>>(),
        ));
        let outcomes = Arc::new(Mutex::new(Vec::new()));
        let reported = outcomes.clone();
        let getter = KeyGetter::from_callbacks(
            Arc::new(move || {
                let key = keys
                    .lock()
                    .unwrap()
                    .pop_front()
                    .ok_or_else(|| "no further credential".into());
                Box::pin(std::future::ready(key))
            }),
            Arc::new(move |key, _, outcome| {
                reported.lock().unwrap().push((key, outcome));
                Box::pin(std::future::ready(Ok(())))
            }),
        );
        (getter, outcomes)
    }
    let host = ScriptHost::install(vec![
        (401, json!({"error":"fixture"})),
        (200, anthro_page("one", true, json!("next"))),
        (200, anthro_page("two", false, Value::Null)),
    ]);
    let (getter, reports) = scripted_keys(&["first-key", "second-key", "second-key"]);
    assert_eq!(fetch_models(&claude, getter).await.unwrap(), ["one", "two"]);
    assert_eq!(
        host.requests()
            .iter()
            .map(|r| header(r, "x-api-key").unwrap())
            .collect::<Vec<_>>(),
        ["first-key", "second-key", "second-key"]
    );
    assert_eq!(
        *reports.lock().unwrap(),
        [
            ("first-key".to_owned(), ApiKeyOutcome::Authentication),
            ("second-key".to_owned(), ApiKeyOutcome::Success),
            ("second-key".to_owned(), ApiKeyOutcome::Success)
        ]
    );
    let host = ScriptHost::install(vec![(200, anthro_page("one", true, json!("next")))]);
    let (getter, reports) = scripted_keys(&["account-a", "account-b"]);
    assert!(fetch_models(&claude, getter).await.is_err());
    assert_eq!(host.requests().len(), 1);
    assert_eq!(
        *reports.lock().unwrap(),
        [("account-a".to_owned(), ApiKeyOutcome::Success)]
    );
    // A failed continuation must report the actual account's failure, but not
    // retry the cursor using another account selected by the shared pool.
    let host = ScriptHost::install(vec![
        (200, anthro_page("one", true, json!("next"))),
        (503, json!({"error":"fixture"})),
    ]);
    let (getter, reports) = scripted_keys(&["account-a", "account-a", "account-b"]);
    assert!(fetch_models(&claude, getter).await.is_err());
    assert_eq!(
        host.requests()
            .iter()
            .map(|r| header(r, "x-api-key").unwrap())
            .collect::<Vec<_>>(),
        ["account-a", "account-a"]
    );
    assert_eq!(
        *reports.lock().unwrap(),
        [
            ("account-a".to_owned(), ApiKeyOutcome::Success),
            ("account-a".to_owned(), ApiKeyOutcome::Transient)
        ]
    );
}

#[tokio::test]
async fn endless_unique_cursors_fail_with_a_bounded_number_of_requests() {
    let _guard = HOST_LOCK.lock().await;
    let host = ScriptHost::install(
        (0..101)
            .map(|i| (200, anthro_page("one", true, json!(format!("cursor-{i}")))))
            .collect(),
    );
    assert!(
        fetch_models(&provider(ApiProviderType::ANTHROPIC), "fixture-key".into())
            .await
            .is_err()
    );
    assert_eq!(host.requests().len(), 100);
    let host = ScriptHost::install(
        (0..100)
            .map(|i| {
                (
                    200,
                    anthro_page(
                        "one",
                        i < 99,
                        if i < 99 {
                            json!(format!("cursor-{i}"))
                        } else {
                            Value::Null
                        },
                    ),
                )
            })
            .collect(),
    );
    assert_eq!(
        fetch_models(&provider(ApiProviderType::ANTHROPIC), "fixture-key".into())
            .await
            .unwrap()
            .len(),
        100
    );
    assert_eq!(host.requests().len(), 100);
}

#[tokio::test]
async fn single_page_compatible_anthropic_and_bearer_protocols_remain_supported() {
    let _guard = HOST_LOCK.lock().await;
    let host = ScriptHost::install(vec![
        (200, json!({"data":[{"id":"one"}]})),
        (
            200,
            json!({"data":[{"id":"two"}],"has_more":true,"last_id":"ignored"}),
        ),
        (
            200,
            json!({"models":[gemini_model("three", &["generateContent"])],"nextPageToken":""}),
        ),
    ]);
    assert_eq!(
        fetch_models(
            &provider(ApiProviderType::ANTHROPIC_GENERIC),
            "fixture-key".into()
        )
        .await
        .unwrap(),
        ["one"]
    );
    assert_eq!(
        fetch_models(
            &provider(ApiProviderType::OPENAI_GENERIC),
            "fixture-key".into()
        )
        .await
        .unwrap(),
        ["two"]
    );
    assert_eq!(
        fetch_models(
            &provider(ApiProviderType::GEMINI_GENERIC),
            "fixture-key".into()
        )
        .await
        .unwrap(),
        ["three"]
    );
    assert_eq!(host.requests().len(), 3);
}
