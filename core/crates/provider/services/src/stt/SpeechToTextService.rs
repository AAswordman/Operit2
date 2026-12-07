#![allow(non_snake_case)]

use operit_model::SttConfig::{SttConfig, SttRecognitionResult};

#[operit_host_api::async_trait]
pub trait SpeechToTextService: Send + Sync {
    /// Transcribes one in-memory audio payload with the supplied provider configuration.
    async fn transcribe(
        &self,
        config: &SttConfig,
        audioBytes: &[u8],
        fileName: &str,
        contentType: &str,
        language: Option<&str>,
    ) -> Result<SttRecognitionResult, String>;
}
