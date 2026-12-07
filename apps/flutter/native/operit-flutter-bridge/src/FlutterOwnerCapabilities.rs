//! Typed owner adapters implementing the existing host capability interfaces.
//! No platform selection, string heuristics, or alternate backend policy belongs here.

use std::sync::Arc;

pub(crate) use crate::FlutterSystemOperationBridge::{FlutterSystemBindings, FlutterSystemOperationBridge};
use std::time::Duration;

use operit_host_api::{
    AppListData, AppOperationData, AppUsageTimeResultData, AudioPlaybackHost, AudioPlaybackStatus,
    DeviceInfoData, HostError, HostResult, LocalInferenceHost, LocalSttInferenceHostRequest,
    LocalSttInferenceHostResponse, LocalTtsInferenceHostRequest, LocalTtsInferenceHostResponse,
    LocationData, MusicPlaybackRequest, MusicPlaybackStatus, NotificationData, OCRLanguage,
    OCRQuality, SystemNotificationRequest, SystemOperationHost, SystemSettingData, TtsPlaybackHost,
    TtsPlaybackRequest, TtsPlaybackStatus, TtsSynthesisHost, TtsSynthesisRequest,
    TtsSynthesisResponse,
};
use operit_runtime::services::RuntimeHostInteractionService::{
    requestOwnerAudioPlay, requestOwnerBluetooth, requestOwnerFileOpen, requestOwnerFileShare,
    requestOwnerLocalInference, requestOwnerMusicPlayback, requestOwnerSystemCaptureScreenshot,
    requestOwnerSystemRecognizeText, requestOwnerTtsPlayback,
    requestOwnerTtsSynthesis, RuntimeHostInteractionAudioPlayPayload,
    RuntimeHostInteractionBluetoothPayload, RuntimeHostInteractionFileOpenPayload,
    RuntimeHostInteractionFileSharePayload, RuntimeHostInteractionLocalInferencePayload,
    RuntimeHostInteractionMusicPlaybackPayload, RuntimeHostInteractionSystemOperationPayload,
    RuntimeHostInteractionSystemRecognizeTextPayload, RuntimeHostInteractionTtsPlaybackPayload,
    RuntimeHostInteractionTtsSynthesisPayload,
};

/// Reads the shared binary envelope and rejects trailing or non-video owner output.
pub(crate) async fn ownerSystemVideoRead(session_id: &str) -> HostResult<operit_host_api::UiAutomation::UiVideoBatch> {
    use operit_runtime::services::RuntimeHostInteractionService::{requestOwnerSystemVideoRead, RuntimeHostInteractionSystemVideoReadPayload};
    let response = requestOwnerSystemVideoRead(
        RuntimeHostInteractionSystemVideoReadPayload { sessionId: session_id.to_owned() },
        Duration::from_secs(40),
    ).await.map_err(HostError::new)?;
    let mut input = std::io::Cursor::new(response.data);
    let batch = match operit_host_api::UiVideoWire::read_response(&mut input)? {
        operit_host_api::UiVideoWire::Response::Video(batch) => batch,
        _ => return Err(HostError::new("Expected binary owner video output")),
    };
    if input.position() != input.get_ref().len() as u64 {
        return Err(HostError::new("Unexpected owner video trailing bytes"));
    }
    Ok(batch)
}


/// Executes an operation for an embedded owner whose interaction scope is empty.
pub(crate) async fn ownerSystemOperation<T: serde::de::DeserializeOwned + Send + 'static>(operation: &str, params: serde_json::Value) -> HostResult<T> {
    operit_runtime::services::OwnerViewHosts::ownerSystemOperation("", operation, params).await
}

/// Reads a location from the owner that can display its authorization UI.
pub(crate) async fn ownerLocation(
    timeout: i32,
    highAccuracy: bool,
    includeAddress: bool,
) -> HostResult<LocationData> {
    ownerSystemOperation(
        "get_device_location",
        serde_json::json!({
            "timeout": timeout, "highAccuracy": highAccuracy, "includeAddress": includeAddress,
        }),
    ).await
}

/// Reads a location through the foreground owner permission boundary.
pub(crate) async fn ownerLocationForeground(
    timeout: i32,
    highAccuracy: bool,
    includeAddress: bool,
) -> HostResult<LocationData> {
    ownerSystemOperation(
        "get_device_location_foreground",
        serde_json::json!({
            "timeout": timeout, "highAccuracy": highAccuracy, "includeAddress": includeAddress,
        }),
    ).await
}

/// Sends the owner a notification request and resumes on its matching reply.
pub(crate) fn ownerSendNotification(request: SystemNotificationRequest) -> operit_host_api::SystemNotificationFuture<'static> {
    Box::pin(async move {
        let response = operit_runtime::services::RuntimeHostInteractionService::requestOwnerSystemOperationAsync(
            "",
            operit_runtime::services::RuntimeHostInteractionService::RuntimeHostInteractionSystemOperationPayload {
                operation: "send_notification".into(),
                paramsJson: serde_json::json!({
                    "title": request.title, "message": request.message, "activation": request.activation,
                }).to_string(),
            },
            Duration::from_secs(120),
        ).await.map_err(HostError::new)?;
        #[derive(serde::Deserialize)]
        struct Confirmation { success: bool }
        let confirmation: Confirmation = serde_json::from_str(&response.resultJson)
            .map_err(|error| HostError::new(format!("send_notification response decode failed: {error}")))?;
        if confirmation.success { Ok(()) } else {
            Err(HostError::new("send_notification was not confirmed by the owner"))
        }
    })
}

/// Reads notifications through an explicitly authorized owner listener.
pub(crate) async fn ownerNotifications(limit: i32, includeOngoing: bool) -> HostResult<NotificationData> {
    ownerSystemOperation(
        "get_notifications",
        serde_json::json!({ "limit": limit, "includeOngoing": includeOngoing }),
    ).await
}

/// Reads a system setting through the owner's exact settings response schema.
pub(crate) async fn ownerGetSystemSetting(namespace: &str, setting: &str) -> HostResult<SystemSettingData> {
    ownerSystemSetting(
        "get_system_setting",
        serde_json::json!({ "namespace": namespace, "setting": setting }),
    ).await
}

/// Modifies a system setting through the owner's settings authorization boundary.
pub(crate) async fn ownerModifySystemSetting(
    namespace: &str,
    setting: &str,
    value: &str,
) -> HostResult<SystemSettingData> {
    ownerSystemSetting(
        "modify_system_setting",
        serde_json::json!({ "namespace": namespace, "setting": setting, "value": value }),
    ).await
}

/// Decodes the owner's required setting fields into the shared host data type.
async fn ownerSystemSetting(operation: &str, params: serde_json::Value) -> HostResult<SystemSettingData> {
    #[derive(serde::Deserialize)]
    struct SettingResponse {
        namespace: String,
        setting: String,
        value: String,
    }
    let response: SettingResponse = ownerSystemOperation(operation, params).await?;
    Ok(SystemSettingData {
        namespace: response.namespace,
        setting: response.setting,
        value: response.value,
    })
}

/// Reads device information through the owner system API.
pub(crate) async fn ownerDeviceInfo() -> HostResult<DeviceInfoData> {
    ownerSystemOperation("get_device_info", serde_json::json!({})).await
}

/// Captures a screenshot through the owner screen capture boundary.
pub(crate) async fn ownerScreenshot() -> HostResult<String> {
    requestOwnerSystemCaptureScreenshot(Duration::from_secs(60)).await
        .map(|response| response.path)
        .map_err(HostError::new)
}

/// Recognizes text through the owner OCR boundary.
pub(crate) async fn ownerRecognizeText(
    source: &dyn operit_host_api::FileSource,
    language: OCRLanguage,
    quality: OCRQuality,
) -> HostResult<String> {
    let payload = RuntimeHostInteractionSystemRecognizeTextPayload {
        imagePath: source.nativePath()?,
        language: language.asHostValue().to_string(),
        quality: quality.asHostValue().to_string(),
    };
    requestOwnerSystemRecognizeText(payload, Duration::from_secs(60)).await
        .map(|response| response.text)
        .map_err(HostError::new)
}

/// Forwards a typed Bluetooth command without interpreting or rewriting its operation name.
pub(crate) async fn ownerBluetooth(
    command: &str,
    params: serde_json::Value,
) -> HostResult<serde_json::Value> {
    let command = command.to_owned();
    let response = requestOwnerBluetooth(
        RuntimeHostInteractionBluetoothPayload {
            command,
            paramsJson: serde_json::to_string(&params).map_err(|error| {
                HostError::new(format!("Bluetooth request encode failed: {error}"))
            })?,
        },
        Duration::from_secs(120),
    ).await.map_err(HostError::new)?;
    serde_json::from_str(&response.resultJson)
        .map_err(|error| HostError::new(format!("Bluetooth response decode failed: {error}")))
}

/// Opens an owner-visible file using the installed platform file capability.
pub(crate) async fn ownerFileOpen(path: &str) -> HostResult<()> {
    let path = path.to_owned();
    let response = requestOwnerFileOpen(
        RuntimeHostInteractionFileOpenPayload {
            path,
        },
        Duration::from_secs(60),
    ).await.map_err(HostError::new)?;
    if response.success {
        return Ok(());
    }
    Err(HostError::new(response.error.ok_or_else(|| {
        HostError::new("File open response omitted its error")
    })?))
}

/// Shares an owner-visible file using the installed platform sharing capability.
pub(crate) async fn ownerFileShare(path: &str, title: &str) -> HostResult<()> {
    let path = path.to_owned();
    let title = title.to_owned();
    let response = requestOwnerFileShare(
        RuntimeHostInteractionFileSharePayload {
            path,
            title,
        },
        Duration::from_secs(60),
    ).await.map_err(HostError::new)?;
    if response.success {
        return Ok(());
    }
    Err(HostError::new(response.error.ok_or_else(|| {
        HostError::new("File share response omitted its error")
    })?))
}

/// Implements audio and music directly against typed host methods.
pub(crate) struct FlutterAudioPlaybackHost;

impl FlutterAudioPlaybackHost {
    /// Sends one typed music payload and decodes the exact host status fields.
    async fn music(
        payload: RuntimeHostInteractionMusicPlaybackPayload,
    ) -> HostResult<MusicPlaybackStatus> {
        let result =
            requestOwnerMusicPlayback(payload, Duration::from_secs(60)).await.map_err(HostError::new)?;
        Ok(MusicPlaybackStatus {
            state: result.state,
            source: result.source,
            sourceType: result.sourceType,
            title: result.title,
            artist: result.artist,
            durationMs: result.durationMs,
            positionMs: result.positionMs,
            bufferedPositionMs: result.bufferedPositionMs,
            volume: result.volume,
            loopPlayback: result.loopPlayback,
            message: result.message,
        })
    }
    /// Creates a control payload with no playback source or implicit action.
    fn control(command: &str) -> RuntimeHostInteractionMusicPlaybackPayload {
        RuntimeHostInteractionMusicPlaybackPayload {
            command: command.to_string(),
            source: None,
            sourceType: None,
            title: None,
            artist: None,
            loopPlayback: false,
            volume: 1.0,
            positionMs: 0,
        }
    }
}

#[operit_host_api::async_trait]
impl AudioPlaybackHost for FlutterAudioPlaybackHost {
    /// Plays one explicit audio file through the owner.
    async fn playAudio(&self, path: &str) -> HostResult<AudioPlaybackStatus> {
        let path = path.to_owned();
        let result = requestOwnerAudioPlay(
            RuntimeHostInteractionAudioPlayPayload {
                path,
            },
            Duration::from_secs(60),
        ).await.map_err(HostError::new)?;
        Ok(AudioPlaybackStatus {
            path: result.path,
            started: result.started,
            details: result.details,
        })
    }
    /// Plays the exact requested music source.
    async fn playMusic(&self, request: MusicPlaybackRequest) -> HostResult<MusicPlaybackStatus> {
        Self::music(RuntimeHostInteractionMusicPlaybackPayload {
            command: "play".to_string(),
            source: Some(request.source),
            sourceType: Some(request.sourceType),
            title: request.title,
            artist: request.artist,
            loopPlayback: request.loopPlayback,
            volume: request.volume,
            positionMs: request.startPositionMs,
        }).await
    }
    /// Pauses the current music session.
    async fn pauseMusic(&self) -> HostResult<MusicPlaybackStatus> {
        Self::music(Self::control("pause")).await
    }
    /// Resumes the current music session.
    async fn resumeMusic(&self) -> HostResult<MusicPlaybackStatus> {
        Self::music(Self::control("resume")).await
    }
    /// Stops the current music session.
    async fn stopMusic(&self) -> HostResult<MusicPlaybackStatus> {
        Self::music(Self::control("stop")).await
    }
    /// Seeks the current session to the requested position.
    async fn seekMusic(&self, positionMs: i64) -> HostResult<MusicPlaybackStatus> {
        Self::music(RuntimeHostInteractionMusicPlaybackPayload {
            positionMs,
            ..Self::control("seek")
        }).await
    }
    /// Sets the current session's explicit volume.
    async fn setMusicVolume(&self, volume: f64) -> HostResult<MusicPlaybackStatus> {
        Self::music(RuntimeHostInteractionMusicPlaybackPayload {
            volume,
            ..Self::control("set_volume")
        }).await
    }
    /// Reads the current music status.
    async fn musicStatus(&self) -> HostResult<MusicPlaybackStatus> {
        Self::music(Self::control("status")).await
    }
}

/// Implements speech playback without parsing a second command protocol inside Rust.
pub(crate) struct FlutterTtsPlaybackHost {
    pub systemSpeech: bool,
}

impl FlutterTtsPlaybackHost {
    /// Sends one speech operation with its exact typed payload.
    async fn send(payload: RuntimeHostInteractionTtsPlaybackPayload) -> HostResult<TtsPlaybackStatus> {
        let result =
            requestOwnerTtsPlayback(payload, Duration::from_secs(120)).await.map_err(HostError::new)?;
        Ok(TtsPlaybackStatus {
            path: result.path,
            active: result.active,
            paused: result.paused,
            details: result.details,
        })
    }
    /// Creates a speech control operation without inventing audio or text input.
    fn control(command: &str) -> RuntimeHostInteractionTtsPlaybackPayload {
        RuntimeHostInteractionTtsPlaybackPayload {
            command: command.to_string(),
            audioPath: None,
            text: String::new(),
            voice: String::new(),
            locale: String::new(),
            speed: 1.0,
            pitch: 1.0,
            interrupt: false,
        }
    }
}

#[operit_host_api::async_trait]
impl TtsPlaybackHost for FlutterTtsPlaybackHost {
    /// Reports the system speech capability selected during host assembly.
    fn supportsSystemSpeech(&self) -> bool {
        self.systemSpeech
    }
    /// Plays an explicit speech audio file.
    async fn playAudio(&self, path: &str) -> HostResult<TtsPlaybackStatus> {
        Self::send(RuntimeHostInteractionTtsPlaybackPayload {
            audioPath: Some(path.to_string()),
            interrupt: true,
            ..Self::control("play")
        }).await
    }
    /// Speaks an explicit request only when the selected owner supports system speech.
    async fn speakText(&self, request: TtsPlaybackRequest) -> HostResult<TtsPlaybackStatus> {
        if !self.systemSpeech {
            return Err(HostError::new("This owner does not expose system speech"));
        }
        Self::send(RuntimeHostInteractionTtsPlaybackPayload {
            command: "speak".to_string(),
            audioPath: None,
            text: request.text,
            voice: request.voice,
            locale: request.locale,
            speed: request.speed,
            pitch: request.pitch,
            interrupt: request.interrupt,
        }).await
    }
    /// Pauses the current speech session.
    async fn pauseSpeech(&self) -> HostResult<TtsPlaybackStatus> {
        Self::send(Self::control("pause")).await
    }
    /// Resumes the current speech session.
    async fn resumeSpeech(&self) -> HostResult<TtsPlaybackStatus> {
        Self::send(Self::control("resume")).await
    }
    /// Stops the current speech session.
    async fn stopSpeech(&self) -> HostResult<TtsPlaybackStatus> {
        Self::send(Self::control("stop")).await
    }
    /// Reads the current speech session state.
    async fn speechState(&self) -> HostResult<TtsPlaybackStatus> {
        Self::send(Self::control("state")).await
    }
}

/// Synthesizes speech directly through the owner capability boundary.
pub(crate) struct FlutterTtsSynthesisHost;

#[operit_host_api::async_trait]
impl TtsSynthesisHost for FlutterTtsSynthesisHost {
    /// Exports synthesized audio while keeping temporary native files inside the host.
    async fn synthesizeSpeechBytes(&self, request: TtsSynthesisRequest) -> HostResult<Vec<u8>> {
        let result = self.synthesizeSpeech(request).await?;
        let bytes = std::fs::read(&result.audioPath).map_err(|error| operit_host_api::HostError::new(error.to_string()))?;
        std::fs::remove_file(&result.audioPath).map_err(|error| operit_host_api::HostError::new(error.to_string()))?;
        Ok(bytes)
    }

    /// Forwards the exact synthesis request to the authorized owner.
    async fn synthesizeSpeech(&self, request: TtsSynthesisRequest) -> HostResult<TtsSynthesisResponse> {
        let result = requestOwnerTtsSynthesis(
            RuntimeHostInteractionTtsSynthesisPayload {
                text: request.text,
                voice: request.voice,
                locale: request.locale,
                speed: request.speed,
                pitch: request.pitch,
                outputFormat: request.outputFormat,
            },
            Duration::from_secs(120),
        ).await.map_err(HostError::new)?;
        Ok(TtsSynthesisResponse {
            audioPath: result.audioPath,
            details: result.details,
        })
    }
}

/// Executes local inference through the owner's installed engine, never another provider.
pub(crate) struct FlutterLocalInferenceHost;

impl FlutterLocalInferenceHost {
    /// Executes one typed local inference operation and validates its response schema.
    async fn execute<T: serde::de::DeserializeOwned + Send + 'static>(
        method: &str,
        request: impl serde::Serialize + Send,
    ) -> HostResult<T> {
        let requestJson = serde_json::to_string(&request).map_err(|error| {
            HostError::new(format!("Local inference request encode failed: {error}"))
        })?;
        let method = method.to_owned();
        let result = requestOwnerLocalInference(
            RuntimeHostInteractionLocalInferencePayload {
                method,
                requestJson,
            },
            Duration::from_secs(600),
        ).await.map_err(HostError::new)?;
        serde_json::from_str(&result.resultJson).map_err(|error| {
            HostError::new(format!("Local inference response decode failed: {error}"))
        })
    }
}

#[operit_host_api::async_trait]
impl LocalInferenceHost for FlutterLocalInferenceHost {
    /// Transcribes the requested audio using the owner's local model engine.
    async fn transcribeLocalSpeech(
        &self,
        request: LocalSttInferenceHostRequest,
    ) -> HostResult<LocalSttInferenceHostResponse> {
        Self::execute("transcribeLocalSpeech", request).await
    }
    /// Synthesizes the requested text using the owner's local model engine.
    async fn synthesizeLocalSpeech(
        &self,
        request: LocalTtsInferenceHostRequest,
    ) -> HostResult<LocalTtsInferenceHostResponse> {
        Self::execute("synthesizeLocalSpeech", request).await
    }
}
