#![allow(non_snake_case)]

use serde_json::json;

use operit_host_api::HttpRequestData;

use crate::tts::VoiceService::VoiceService;
use operit_host_api::HostManager::defaultHttpHost;
use operit_model::TtsConfig::TtsConfig;

pub struct OpenAIVoiceProvider;

impl OpenAIVoiceProvider {
    pub fn new() -> Self {
        Self
    }
}

#[operit_host_api::async_trait]
impl VoiceService for OpenAIVoiceProvider {
    async fn synthesize(&self, config: &TtsConfig, text: &str) -> Result<Vec<u8>, String> {
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        if !config.apiKey.trim().is_empty() {
            headers.push((
                "Authorization".to_string(),
                format!("Bearer {}", config.apiKey.trim()),
            ));
        }
        let body = serde_json::to_vec(&json!({
            "model": config.model,
            "voice": config.voice,
            "input": text,
            "response_format": config.responseFormat,
            "speed": config.speed,
        }))
        .map_err(|error| error.to_string())?;
        let response = defaultHttpHost()
            .executeHttpRequest(HttpRequestData {
                tlsProfile: None,
                url: config.endpoint.clone(),
                method: "POST".to_string(),
                headers,
                body,
                formFields: Vec::new(),
                fileParts: Vec::new(),
                connectTimeoutSeconds: 30,
                readTimeoutSeconds: 120,
                followRedirects: true,
                ignoreSsl: false,
                proxyHost: String::new(),
                proxyPort: 0,
            }).await
            .map_err(|error| error.to_string())?;
        if response.statusCode < 200 || response.statusCode >= 300 {
            let body = String::from_utf8_lossy(&response.body);
            return Err(format!(
                "tts request failed with status {}: {body}",
                response.statusCode
            ));
        }
        Ok(response.body)
    }
}
