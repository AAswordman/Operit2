use std::sync::Arc;

use operit_host_api::{
    HostResult, TtsPlaybackHost, TtsPlaybackRequest, TtsPlaybackStatus, TtsSynthesisHost,
    TtsSynthesisRequest, TtsSynthesisResponse,
};

pub type AppleTtsSynthesizer =
    Arc<dyn Fn(TtsSynthesisRequest) -> HostResult<TtsSynthesisResponse> + Send + Sync>;
pub type AppleTtsPlaybackController =
    Arc<dyn Fn(AppleTtsPlaybackCommand) -> HostResult<TtsPlaybackStatus> + Send + Sync>;

pub struct AppleTtsPlaybackCommand {
    pub command: String,
    pub audioPath: Option<String>,
    pub request: Option<TtsPlaybackRequest>,
}

#[derive(Clone)]
pub struct AppleTtsSynthesisHost {
    synthesizer: AppleTtsSynthesizer,
}

#[derive(Clone)]
pub struct AppleTtsPlaybackHost {
    controller: AppleTtsPlaybackController,
}

impl AppleTtsSynthesisHost {
    /// Creates an Apple TTS synthesis host backed by the owner application.
    pub fn fromSynthesizer(synthesizer: AppleTtsSynthesizer) -> Self {
        Self { synthesizer }
    }
}

impl AppleTtsPlaybackHost {
    /// Creates an Apple TTS playback host backed by the owner application.
    pub fn fromController(controller: AppleTtsPlaybackController) -> Self {
        Self { controller }
    }

    /// Sends one playback command to the Apple owner application.
    fn call(
        &self,
        command: &str,
        audioPath: Option<String>,
        request: Option<TtsPlaybackRequest>,
    ) -> HostResult<TtsPlaybackStatus> {
        (self.controller)(AppleTtsPlaybackCommand {
            command: command.to_string(),
            audioPath,
            request,
        })
    }
}

#[operit_host_api::async_trait]
impl TtsSynthesisHost for AppleTtsSynthesisHost {
    /// Exports synthesized audio while keeping temporary native files inside the host.
    async fn synthesizeSpeechBytes(&self, request: TtsSynthesisRequest) -> HostResult<Vec<u8>> {
        let result = self.synthesizeSpeech(request).await?;
        let bytes = std::fs::read(&result.audioPath).map_err(|error| operit_host_api::HostError::new(error.to_string()))?;
        std::fs::remove_file(&result.audioPath).map_err(|error| operit_host_api::HostError::new(error.to_string()))?;
        Ok(bytes)
    }

    /// Synthesizes one Apple system speech request into an audio file.
    async fn synthesizeSpeech(&self, request: TtsSynthesisRequest) -> HostResult<TtsSynthesisResponse> {
        (self.synthesizer)(request)
    }
}

#[operit_host_api::async_trait]
impl TtsPlaybackHost for AppleTtsPlaybackHost {
    /// Reports Apple AVSpeechSynthesizer availability through the owner host.
    fn supportsSystemSpeech(&self) -> bool {
        true
    }

    /// Starts one generated speech audio file in the Apple owner application.
    async fn playAudio(&self, path: &str) -> HostResult<TtsPlaybackStatus> {
        self.call("play", Some(path.to_string()), None)
    }

    /// Starts one Apple system speech request.
    async fn speakText(&self, request: TtsPlaybackRequest) -> HostResult<TtsPlaybackStatus> {
        self.call("speak", None, Some(request))
    }

    /// Pauses the active Apple speech session.
    async fn pauseSpeech(&self) -> HostResult<TtsPlaybackStatus> {
        self.call("pause", None, None)
    }

    /// Resumes the active Apple speech session.
    async fn resumeSpeech(&self) -> HostResult<TtsPlaybackStatus> {
        self.call("resume", None, None)
    }

    /// Stops the active Apple speech session.
    async fn stopSpeech(&self) -> HostResult<TtsPlaybackStatus> {
        self.call("stop", None, None)
    }

    /// Returns the current Apple speech session state.
    async fn speechState(&self) -> HostResult<TtsPlaybackStatus> {
        self.call("status", None, None)
    }
}
