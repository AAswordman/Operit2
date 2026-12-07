#![allow(non_snake_case)]

use base64::{engine::general_purpose::STANDARD, Engine as _};
use operit_host_api::HostManager::defaultHttpHost;
use operit_host_api::{HttpFilePart, HttpRequestData};
use operit_model::SttConfig::{SttConfig, SttProviderType, SttRecognitionResult};
use serde_json::Value;

use crate::stt::SpeechToTextService::SpeechToTextService;

pub struct HttpSpeechToTextProvider;

impl HttpSpeechToTextProvider {
    /// Creates an HTTP speech-to-text provider.
    pub fn new() -> Self {
        Self
    }
}

#[operit_host_api::async_trait]
impl SpeechToTextService for HttpSpeechToTextProvider {
    /// Uploads one in-memory audio payload and extracts text from the configured JSON response path.
    async fn transcribe(
        &self,
        config: &SttConfig,
        audioBytes: &[u8],
        fileName: &str,
        contentType: &str,
        language: Option<&str>,
    ) -> Result<SttRecognitionResult, String> {
        if audioBytes.is_empty() {
            return Err("STT audio payload is empty".to_string());
        }
        let fileName = fileName.trim();
        if fileName.is_empty() {
            return Err("STT audio file name is empty".to_string());
        }
        let contentType = contentType.trim();
        if contentType.is_empty() {
            return Err("STT audio content type is empty".to_string());
        }
        let mut headers = config
            .headers
            .iter()
            .map(|header| {
                (
                    header.name.clone(),
                    header.value.replace("{apiKey}", config.apiKey.trim()),
                )
            })
            .collect::<Vec<_>>();
        let mut body = Vec::new();
        let mut formFields = Vec::new();
        let mut fileParts = Vec::new();
        let language = language.map(str::trim).filter(|value| !value.is_empty());
        if SttProviderType::usesJsonAudio(&SttProviderType::normalize(&config.providerType)) {
            let mut template = config.jsonAudioTemplate()?;
            let audio = STANDARD.encode(audioBytes);
            renderAudioTemplate(
                &mut template,
                &audio,
                contentType,
                &config.model,
                language.unwrap_or("auto"),
            );
            body = serde_json::to_vec(&template).map_err(|error| error.to_string())?;
            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("Content-Type"));
            headers.push(("Content-Type".into(), "application/json".into()));
        } else {
            if !config.modelFieldName.trim().is_empty() {
                if config.model.trim().is_empty() {
                    return Err("STT model is empty".to_string());
                }
                formFields.push((config.modelFieldName.clone(), config.model.clone()));
            }
            if let Some(language) = language {
                if config.languageFieldName.is_empty() {
                    return Err("STT provider does not declare a language field".to_string());
                }
                formFields.push((config.languageFieldName.clone(), language.to_string()));
            }
            fileParts.push(HttpFilePart {
                fieldName: config.fileFieldName.clone(),
                fileName: fileName.to_string(),
                contentType: contentType.to_string(),
                content: audioBytes.to_vec(),
            });
        }
        let response = defaultHttpHost()
            .executeHttpRequest(HttpRequestData {
                tlsProfile: None,
                url: config.endpoint.clone(),
                method: "POST".to_string(),
                headers,
                body,
                formFields,
                fileParts,
                connectTimeoutSeconds: 30,
                readTimeoutSeconds: 180,
                followRedirects: true,
                ignoreSsl: false,
                proxyHost: String::new(),
                proxyPort: 0,
            })
            .await
            .map_err(|error| error.to_string())?;
        if response.statusCode < 200 || response.statusCode >= 300 {
            let body = String::from_utf8_lossy(&response.body);
            return Err(format!(
                "STT request failed with status {}: {body}",
                response.statusCode
            ));
        }
        let json = serde_json::from_slice::<Value>(&response.body)
            .map_err(|error| format!("STT response is not valid JSON: {error}"))?;
        let text = selectJsonPath(&json, &config.responseTextJsonPath)?
            .as_str()
            .ok_or_else(|| "STT response text value is not a string".to_string())?;
        Ok(SttRecognitionResult {
            text: text.to_string(),
        })
    }
}

/// Replaces exact JSON string placeholders while preserving JSON escaping.
fn renderAudioTemplate(value: &mut Value, audio: &str, mime: &str, model: &str, language: &str) {
    match value {
        Value::Object(fields) => fields
            .values_mut()
            .for_each(|value| renderAudioTemplate(value, audio, mime, model, language)),
        Value::Array(values) => values
            .iter_mut()
            .for_each(|value| renderAudioTemplate(value, audio, mime, model, language)),
        Value::String(text) => {
            *text = match text.as_str() {
                "{audioBase64}" => audio.to_string(),
                "{audioDataUrl}" => format!("data:{mime};base64,{audio}"),
                "{audioMimeType}" => mime.to_string(),
                "{audioFormat}" => match mime {
                    "audio/mpeg" => "mp3",
                    "audio/mp4" => "m4a",
                    _ => mime.trim_start_matches("audio/"),
                }
                .to_string(),
                "{model}" => model.to_string(),
                "{language}" => language.to_string(),
                _ => return,
            };
        }
        _ => {}
    }
}

/// Selects one exact value from a JSON document using dot and array tokens.
fn selectJsonPath<'a>(value: &'a Value, path: &str) -> Result<&'a Value, String> {
    let path = path.trim();
    if path == "$" {
        return Ok(value);
    }
    let path = path
        .strip_prefix("$.")
        .ok_or_else(|| "STT response JSON path must start with $.".to_string())?;
    let mut current = value;
    for segment in path.split('.') {
        current = selectJsonSegment(current, segment)?;
    }
    Ok(current)
}

/// Selects one object key and its optional array indices.
fn selectJsonSegment<'a>(value: &'a Value, segment: &str) -> Result<&'a Value, String> {
    let keyEnd = match segment.find('[') {
        Some(index) => index,
        None => segment.len(),
    };
    let key = &segment[..keyEnd];
    if key.is_empty() {
        return Err("STT response JSON path key is empty".to_string());
    }
    let mut current = value
        .get(key)
        .ok_or_else(|| format!("STT response JSON path key is missing: {key}"))?;
    let mut rest = &segment[keyEnd..];
    while !rest.is_empty() {
        let end = rest
            .find(']')
            .ok_or_else(|| "STT response JSON path index is not closed".to_string())?;
        if !rest.starts_with('[') {
            return Err("STT response JSON path index is invalid".to_string());
        }
        let index = rest[1..end]
            .parse::<usize>()
            .map_err(|error| format!("invalid STT response JSON path index: {error}"))?;
        current = current
            .as_array()
            .ok_or_else(|| "STT response JSON path value is not an array".to_string())?
            .get(index)
            .ok_or_else(|| format!("STT response JSON path index is missing: {index}"))?;
        rest = &rest[end + 1..];
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies STT response extraction follows exact object and array tokens.
    #[test]
    fn selectsConfiguredResponseTextPath() {
        let value = serde_json::json!({"results": [{"text": "hello"}]});
        let selected = selectJsonPath(&value, "$.results[0].text").unwrap();
        assert_eq!(selected.as_str(), Some("hello"));
    }
}
