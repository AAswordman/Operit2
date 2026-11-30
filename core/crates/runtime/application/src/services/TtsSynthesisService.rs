#![allow(non_snake_case)]

use uuid::Uuid;

use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_util::RuntimeStorageLayout::RUNTIME_TTS_AUDIO_DIR_PATH;

use crate::data::preferences::TtsConfigManager::TtsConfigManager;
use crate::services::LocalProviderService::LocalProviderService;
use operit_host_api::HostManager::HostManager;
use operit_local_models::LocalInference::LocalModelSelection;
use operit_model::TtsConfig::{TtsConfig, TtsProviderType, TtsSynthesisResult};
use operit_providers::tts::VoiceService::VoiceService;
use operit_providers::tts::VoiceServiceFactory::VoiceServiceFactory;
use operit_util::TtsCleaner::TtsCleaner;
use operit_util::TtsSegmenter::TtsSegmenter;

#[derive(Clone)]
/// Synthesizes speech audio using exact resolved TTS configurations.
pub struct TtsSynthesisService {
    paths: RuntimeStorePaths,
    ttsConfigManager: TtsConfigManager,
    storageHost: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    context: Option<HostManager>,
}

/// Adapts the runtime local model provider to the shared TTS voice contract.
struct LocalModelVoiceProvider {
    service: LocalProviderService,
    model: LocalModelSelection,
}

impl LocalModelVoiceProvider {
    /// Creates a voice provider for one exact installed local model binding.
    fn new(config: &TtsConfig, context: &HostManager) -> Result<Self, String> {
        let service = LocalProviderService::getInstance(context)?;
        let model = LocalProviderService::parseModelBinding(config.model.clone())?;
        Ok(Self { service, model })
    }
}

impl VoiceService for LocalModelVoiceProvider {
    /// Synthesizes one text segment through the installed local TTS engine.
    fn synthesize(&self, config: &TtsConfig, text: &str) -> Result<Vec<u8>, String> {
        let response = self.service.synthesizeAudio(
            self.model.clone(),
            text.to_string(),
            config.voice.clone(),
            config.speed,
        )?;
        if response.outputFormat != "wav" {
            return Err(format!(
                "LOCAL_MODEL TTS returned unsupported format: {}",
                response.outputFormat
            ));
        }
        Ok(response.audioBytes)
    }
}

impl TtsSynthesisService {
    /// Creates a synthesis service from application host context.
    pub fn getInstance(context: &HostManager) -> Self {
        let paths = RuntimeStorePaths::default();
        Self::newWithContext(paths, context.clone())
    }

    /// Creates a synthesis service for explicit runtime paths.
    ///
    /// Process-default entry: synthesized audio is written through the ambient runtime
    /// storage host. Production callers holding a host pass it to [`Self::newWithStorage`].
    pub fn new(paths: RuntimeStorePaths) -> Self {
        Self::newWithStorage(
            paths,
            operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(),
        )
    }

    /// Creates a synthesis service backed by an explicit runtime storage host.
    pub fn newWithStorage(
        paths: RuntimeStorePaths,
        storageHost: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    ) -> Self {
        Self {
            ttsConfigManager: TtsConfigManager::newWithStorage(paths.clone(), storageHost.clone()),
            paths,
            storageHost,
            context: None,
        }
    }

    /// Creates a synthesis service with runtime paths and host context.
    pub fn newWithContext(paths: RuntimeStorePaths, context: HostManager) -> Self {
        let storageHost = context
            .runtimeStorageHost
            .clone()
            .expect("TTS synthesis requires the runtime storage host");
        Self {
            ttsConfigManager: TtsConfigManager::newWithStorage(paths.clone(), storageHost.clone()),
            paths,
            storageHost,
            context: Some(context),
        }
    }

    /// Synthesizes text with the exact configuration selected by a resolved chat profile.
    pub fn synthesizeWithConfig(
        &self,
        ttsConfigId: &str,
        text: &str,
    ) -> Result<TtsSynthesisResult, String> {
        let ttsConfigId = ttsConfigId.trim();
        if ttsConfigId.is_empty() {
            return Err("tts config id is empty".to_string());
        }
        let cleanedText = TtsCleaner::clean(text);
        if cleanedText.is_empty() {
            return Err("tts text is empty".to_string());
        }
        let config = self
            .ttsConfigManager
            .getTtsConfig(ttsConfigId)
            .map_err(|error| error.to_string())?;
        self.synthesizeWithResolvedConfig(ttsConfigId, &config, &cleanedText)
    }

    /// Returns provider audio directly for host plugins and remote device playback.
    pub fn synthesizeAudioWithConfig(&self, id: &str, text: &str)
        -> Result<operit_plugin_sdk::js_sdk::results::TtsSynthesizeResultData, String> {
        if id.trim().is_empty() { return Err("tts config id is empty".into()); }
        let text = TtsCleaner::clean(text);
        if text.is_empty() { return Err("tts text is empty".into()); }
        let config = self.ttsConfigManager.getTtsConfig(id).map_err(|e| e.to_string())?;
        let provider = self.createVoiceService(&config)?;
        let extension = provider.outputExtension(&config)?;
        let contentType = match extension {
            "wav" => "audio/wav", "mp3" => "audio/mpeg", "ogg" => "audio/ogg",
            "opus" => "audio/opus", "flac" => "audio/flac", "aac" => "audio/aac",
            "pcm" => "application/octet-stream",
            _ => return Err(format!("Unsupported TTS output format: {extension}")),
        };
        let mut segments = Vec::new();
        for segment in TtsSegmenter::segment(&text, 4000) {
            let audio = provider.synthesize(&config, &segment)?;
            if audio.is_empty() { return Err("TTS provider returned empty audio".into()); }
            segments.push(operit_plugin_sdk::js_sdk::results::TtsAudioSegment { audio, contentType: contentType.into() });
        }
        Ok(operit_plugin_sdk::js_sdk::results::TtsSynthesizeResultData { segments })
    }

    /// Synthesizes cleaned text and writes every generated segment to runtime storage.
    pub(crate) fn synthesizeWithResolvedConfig(
        &self,
        audioNamePrefix: &str,
        config: &TtsConfig,
        cleanedText: &str,
    ) -> Result<TtsSynthesisResult, String> {
        let voiceService = self.createVoiceService(config)?;
        let segments = TtsSegmenter::segment(&cleanedText, 4000);
        let storageHost = self.storageHost.clone();
        let mut audioPaths = Vec::new();
        let mut audioStoragePaths = Vec::new();
        for (index, segment) in segments.iter().enumerate() {
            let bytes = voiceService.synthesize(config, segment)?;
            if bytes.is_empty() {
                return Err("TTS provider returned empty audio".into());
            }
            let extension = voiceService.outputExtension(config)?;
            let fileName = format!(
                "{}_{}_{}.{}",
                audioNamePrefix,
                Uuid::new_v4(),
                index,
                extension
            );
            let storagePath = format!("{RUNTIME_TTS_AUDIO_DIR_PATH}/{fileName}");
            storageHost
                .writeBytes(&storagePath, &bytes)
                .map_err(|error| error.message)?;
            let path = self.paths.runtime_storage_path(&storagePath);
            audioPaths.push(path.to_string_lossy().to_string());
            audioStoragePaths.push(storagePath);
        }
        Ok(TtsSynthesisResult {
            audioPaths,
            audioStoragePaths,
        })
    }

    /// Creates the provider adapter selected by one normalized TTS configuration.
    fn createVoiceService(&self, config: &TtsConfig) -> Result<Box<dyn VoiceService>, String> {
        let providerType = TtsProviderType::normalize(&config.providerType);
        match providerType.as_str() {
            TtsProviderType::LOCAL_MODEL => {
                let context = self.context.as_ref().ok_or_else(|| {
                    "HostManager is required for LOCAL_MODEL TTS synthesis".to_string()
                })?;
                Ok(Box::new(LocalModelVoiceProvider::new(config, context)?))
            }
            _ => VoiceServiceFactory::createVoiceService(config, self.context.as_ref()),
        }
    }
}
