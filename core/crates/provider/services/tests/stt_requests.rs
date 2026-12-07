#![allow(non_snake_case)]

use operit_host_api::HostManager::setDefaultHttpHost;
use operit_host_api::{
    HostError, HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpRequestData, HttpResponseData, HttpStreamChunkCallback,
    HttpStreamClosedCallback, HttpStreamHost, HttpStreamOpenedCallback,
};
use operit_model::SttConfig::{SttConfig, SttHttpHeader, SttProviderType};
use operit_providers::stt::HttpSpeechToTextProvider::HttpSpeechToTextProvider;
use operit_providers::stt::SpeechToTextService::SpeechToTextService;
use serde_json::Value;
use std::sync::{Arc, Mutex};

struct CapturingHttpHost {
    request: Arc<Mutex<Option<HttpRequestData>>>,
}

impl HttpStreamHost for CapturingHttpHost {
    /// Rejects byte streams because STT tests only exercise buffered multipart requests.
    fn openHttpByteStream(
        &self,
        _streamId: String,
        _request: HttpRequestData,
        _onOpened: HttpStreamOpenedCallback,
        _onChunk: HttpStreamChunkCallback,
        _onClosed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        Err(HostError::new(
            "STT test HTTP byte streams are not configured",
        ))
    }

    /// Rejects byte-stream close requests because no STT test stream can be opened.
    fn closeHttpByteStream(&self, _streamId: &str) -> HostResult<()> {
        Err(HostError::new(
            "STT test HTTP byte stream close is not configured",
        ))
    }
}

#[operit_host_api::async_trait]
impl HttpHost for CapturingHttpHost {
    /// Declares the image delivery supported by this HTTP host.
    fn imageDelivery(&self) -> operit_host_api::HttpImageDelivery {
        operit_host_api::HttpImageDelivery::Bytes
    }

    /// Captures one buffered HTTP request and returns a valid STT response.
    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        *self.request.lock().unwrap() = Some(request);
        let body = br#"{"text":"recognized","choices":[{"message":{"content":"recognized"}}]}"#;
        Ok(HttpResponseData {
            finalUrl: "https://speech.example.test/transcribe".to_string(),
            statusCode: 200,
            statusMessage: "OK".to_string(),
            headers: Vec::new(),
            body: body.to_vec(),
        })
    }

    /// Rejects downloads because STT only sends buffered multipart requests.
    fn downloadFiles(
        &self,
        _request: HttpDownloadRequest,
        _control: HttpDownloadControl,
        _onProgress: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        Err(HostError::new("STT test host does not download files"))
    }
}

/// Creates one complete remote STT configuration for provider tests.
fn testConfig() -> SttConfig {
    SttConfig {
        id: "test-stt".to_string(),
        name: "Test STT".to_string(),
        providerType: SttProviderType::HTTP_STT.to_string(),
        endpoint: "https://speech.example.test/transcribe".to_string(),
        apiKey: "secret".to_string(),
        model: "speech-model".to_string(),
        fileFieldName: "file".to_string(),
        modelFieldName: "model".to_string(),
        languageFieldName: "language".to_string(),
        requestBody: None,
        responseTextJsonPath: "$.text".to_string(),
        headers: vec![SttHttpHeader {
            name: "Authorization".to_string(),
            value: "Bearer {apiKey}".to_string(),
        }],
        createdAt: 1,
        updatedAt: 1,
    }
}

/// Verifies in-memory audio metadata reaches the multipart HTTP host unchanged.
#[tokio::test]
async fn uploadsInMemoryAudioPayload() {
    let captured = Arc::new(Mutex::new(None));
    setDefaultHttpHost(Arc::new(CapturingHttpHost {
        request: captured.clone(),
    }));
    let response = HttpSpeechToTextProvider::new()
        .transcribe(
            &testConfig(),
            &[0x52, 0x49, 0x46, 0x46],
            "voice.wav",
            "audio/wav",
            Some("zh"),
        )
        .await
        .unwrap();
    assert_eq!(response.text, "recognized");

    let request = captured.lock().unwrap().take().unwrap();
    assert_eq!(
        request.formFields,
        vec![
            ("model".to_string(), "speech-model".to_string()),
            ("language".to_string(), "zh".to_string()),
        ]
    );
    assert_eq!(
        request.headers,
        vec![("Authorization".to_string(), "Bearer secret".to_string())]
    );
    assert_eq!(request.fileParts.len(), 1);
    let file = &request.fileParts[0];
    assert_eq!(file.fieldName, "file");
    assert_eq!(file.fileName, "voice.wav");
    assert_eq!(file.contentType, "audio/wav");
    assert_eq!(file.content, vec![0x52, 0x49, 0x46, 0x46]);

    for provider in ["DEEPSEEK_STT", "SILICONFLOW_STT", "ZHIPU_STT"] {
        let catalog = operit_model::SttCatalog::SttCatalog::provider(provider).unwrap();
        let config = SttConfig {
            providerType: catalog.providerTypeId,
            endpoint: catalog.defaultEndpoint,
            model: catalog.defaultModel,
            fileFieldName: catalog.defaultFileFieldName,
            modelFieldName: catalog.defaultModelFieldName,
            languageFieldName: catalog.defaultLanguageFieldName,
            responseTextJsonPath: catalog.defaultResponseTextJsonPath,
            headers: catalog.defaultHeaders,
            ..testConfig()
        };
        let result = HttpSpeechToTextProvider::new()
            .transcribe(&config, b"audio", "voice.wav", "audio/wav", None)
            .await
            .unwrap();
        assert_eq!(result.text, "recognized");
        let request = captured.lock().unwrap().take().unwrap();
        assert_eq!(request.url, config.endpoint);
        assert_eq!(request.fileParts[0].fieldName, "file");
        assert_eq!(
            request.headers,
            vec![("Authorization".into(), "Bearer secret".into())]
        );
        let expectedFields = if provider == "DEEPSEEK_STT" {
            Vec::new()
        } else {
            vec![("model".to_string(), config.model.clone())]
        };
        assert_eq!(request.formFields, expectedFields, "{provider}");
        let error = HttpSpeechToTextProvider::new()
            .transcribe(&config, b"audio", "voice.wav", "audio/wav", Some("zh"))
            .await
            .unwrap_err();
        assert_eq!(error, "STT provider does not declare a language field");
        assert!(captured.lock().unwrap().is_none());
    }

    for (provider, audio) in [
        (SttProviderType::MIMO_STT, "data:audio/wav;base64,UklGRg=="),
        (SttProviderType::MULTIMODAL_STT, "UklGRg=="),
    ] {
        let catalog = operit_model::SttCatalog::SttCatalog::provider(provider).unwrap();
        let config = SttConfig {
            providerType: catalog.providerTypeId,
            model: "test-model".to_string(),
            requestBody: catalog.defaultRequestBody,
            responseTextJsonPath: catalog.defaultResponseTextJsonPath,
            headers: catalog.defaultHeaders,
            ..testConfig()
        };
        let result = HttpSpeechToTextProvider::new()
            .transcribe(&config, b"RIFF", "voice.wav", "audio/wav", None)
            .await
            .unwrap();
        assert_eq!(result.text, "recognized");
        let request = captured.lock().unwrap().take().unwrap();
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let (index, auth) = if provider == SttProviderType::MIMO_STT {
            assert_eq!(body["asr_options"]["language"], "auto");
            (0, ("api-key".into(), "secret".into()))
        } else {
            assert_eq!(
                body["messages"][0]["content"][1]["input_audio"]["format"],
                "wav"
            );
            (1, ("Authorization".into(), "Bearer secret".into()))
        };
        assert_eq!(
            body["messages"][0]["content"][index]["input_audio"]["data"],
            audio
        );
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["stream"], false);
        assert_eq!(
            request.headers,
            vec![auth, ("Content-Type".into(), "application/json".into())]
        );
        assert!(request.formFields.is_empty());
        assert!(request.fileParts.is_empty());
    }
}
