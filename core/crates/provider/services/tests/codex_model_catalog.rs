//! Verifies the settings fetcher against a Codex catalog through the shared HTTP host.
#![allow(non_snake_case)]

use operit_host_api::HostManager::setDefaultHttpHost;
use operit_host_api::{
    HostError, HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpImageDelivery, HttpRequestData, HttpResponseData,
    HttpStreamChunkCallback, HttpStreamClosedCallback, HttpStreamHost, HttpStreamOpenedCallback,
};
use operit_model::ModelCatalog::ModelCatalog;
use operit_model::ModelConfigData::{ApiProviderType, AvailableProviderModelSource, ProviderProfile};
use operit_model::ModelThinking::ThinkingLevel;
use operit_providers::chat::llmprovider::ModelListFetcher::ModelListFetcher;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

struct CatalogHost {
    requests: Mutex<Vec<HttpRequestData>>,
    responses: Mutex<VecDeque<(i32, serde_json::Value)>>,
}

impl HttpStreamHost for CatalogHost {
    fn openHttpByteStream(
        &self, _: String, _: HttpRequestData, _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback, _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        Err(HostError::new("catalog test does not stream"))
    }
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl HttpHost for CatalogHost {
    fn imageDelivery(&self) -> HttpImageDelivery { HttpImageDelivery::Bytes }

    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        let finalUrl = request.url.clone();
        self.requests.lock().unwrap().push(request);
        let (statusCode, body) = self.responses.lock().unwrap().pop_front().expect("unexpected HTTP request");
        Ok(HttpResponseData {
            finalUrl, statusCode, statusMessage: String::new(), headers: Vec::new(),
            body: serde_json::to_vec(&body).unwrap(),
        })
    }

    fn downloadFiles(
        &self, _: HttpDownloadRequest, _: HttpDownloadControl, _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        Err(HostError::new("catalog test does not download"))
    }
}

#[tokio::test]
async fn codex_catalog_uses_account_identity_and_service_models() {
    let host = Arc::new(CatalogHost {
        requests: Mutex::new(Vec::new()),
        responses: Mutex::new(VecDeque::from([
            (200, json!({"models": [
                {"slug":"gpt-codex-new", "display_name":"New Codex", "visibility":"list",
                 "supported_in_api":false, "context_window":1050000, "input_modalities":["text","image"],
                 "supported_reasoning_levels":[{"effort":"high"},{"effort":"low"},{"effort":"xhigh"}]},
                {"slug":"gpt-codex-new", "visibility":"list"},
                {"slug":"internal-model", "visibility":"hide"},
                {"slug":"gpt-codex-text", "visibility":"list", "input_modalities":["text"]}
            ]})),
            (401, json!({"error":{"message":"expired session"}})),
            (200, json!({"models": []})),
            (200, json!({"data": []})),
        ])),
    });
    setDefaultHttpHost(host.clone());
    let mut provider = ProviderProfile::new(
        "codex-test".into(), "Codex".into(), ApiProviderType::OPENAI_CODEX,
        "https://chatgpt.com/backend-api/codex/responses".into(),
    );
    provider.customHeaders = json!({
        "ChatGPT-Account-Id":"account-test", "User-Agent":"old-client",
        "Originator":"old-client", "X-Custom":"kept"
    }).to_string();
    let catalog = ModelCatalog::provider("OPENAI_CODEX").unwrap();
    let models = ModelListFetcher::fetch(&provider, &catalog, "oauth-test".to_string().into()).await.unwrap();
    assert_eq!(models.iter().map(|m| m.modelId.as_str()).collect::<Vec<_>>(), ["gpt-codex-new", "gpt-codex-text"]);
    assert!(models.iter().all(|m| m.source == AvailableProviderModelSource::Remote));
    assert_eq!(models[0].context.as_ref().unwrap().maxContextTokens, 1_050_000);
    assert!(models[0].capabilities.as_ref().unwrap().directImage);
    assert!(models[0].capabilities.as_ref().unwrap().toolCall);
    assert!(models[0].request.as_ref().unwrap().supportsStructuredTools);
    assert!(!models[1].capabilities.as_ref().unwrap().directImage);
    let listed = models[0].listed.as_ref().unwrap();
    assert_eq!(listed.name.as_deref(), Some("New Codex"));
    assert_eq!(listed.thinking.as_ref().unwrap().efforts, [ThinkingLevel::Low, ThinkingLevel::High, ThinkingLevel::Xhigh]);
    {
        let requests = host.requests.lock().unwrap();
        let request = &requests[0];
        assert_eq!(request.method, "GET");
        assert_eq!(request.url, "https://chatgpt.com/backend-api/codex/models?client_version=0.177.3");
        for (name, expected) in [
            ("Authorization", "Bearer oauth-test"), ("ChatGPT-Account-Id", "account-test"),
            ("originator", "codex_cli_rs"), ("user-agent", "codex_cli_rs/0.177.3 operit"), ("x-custom", "kept"),
        ] {
            let values: Vec<_> = request.headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str()).collect();
            assert_eq!(values, [expected], "{name}");
        }
    }
    let error = ModelListFetcher::fetch(&provider, &catalog, "oauth-test".to_string().into()).await.unwrap_err();
    assert!(error.contains("401") && error.contains("expired session"), "{error}");
    assert!(ModelListFetcher::fetch(&provider, &catalog, "oauth-test".to_string().into()).await.unwrap().is_empty());
    assert!(ModelListFetcher::fetch(&provider, &catalog, "oauth-test".to_string().into()).await.is_err());
}
