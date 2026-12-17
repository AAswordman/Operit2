#![allow(non_snake_case)]

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};


use operit_host_api::HostManager::HostManager;
use operit_host_api::{
    HostManager::defaultHostRuntimeTaskSchedulerHost, HostRuntimeTaskSchedulerHost,
};
use operit_model::SttConfig::{SttConfig, SttProviderType, SttRecognitionResult};
use operit_providers::stt::SpeechToTextServiceFactory::SpeechToTextServiceFactory;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_util::RuntimeStorageLayout::RUNTIME_CLEAN_ON_EXIT_DIR_PATH;
use operit_util::stream::Stream::{CollectFuture, Stream};
use tokio::sync::{mpsc, Notify};
use uuid::Uuid;

use crate::data::preferences::SttConfigManager::SttConfigManager;
use crate::services::LocalProviderService::LocalProviderService;

const LOCAL_STT_PCM_FORMAT: u16 = 1;
const LOCAL_STT_CHANNEL_COUNT: u16 = 1;
const LOCAL_STT_BITS_PER_SAMPLE: u16 = 16;

#[derive(Clone, Debug)]
struct LocalPcmWaveInspection {
    sampleRate: u32,
    channelCount: u16,
    bitsPerSample: u16,
    dataBytes: usize,
    durationMs: u64,
    peakSample: u32,
    rmsSample: f64,
}

#[derive(Clone)]
/// Transcribes audio through the configured local or remote STT provider.
pub struct SttRecognitionService {
    configManager: SttConfigManager,
    context: HostManager,
    temporaryAudioDirectory: PathBuf,
}

impl SttRecognitionService {
    /// Creates an STT recognition service from application host context.
    pub fn getInstance(context: &HostManager) -> Self {
        Self::newWithContext(RuntimeStorePaths::default(), context.clone())
    }

    /// Creates an STT recognition service with explicit runtime paths and host context.
    pub fn newWithContext(paths: RuntimeStorePaths, context: HostManager) -> Self {
        let temporaryAudioDirectory = paths.runtime_storage_path(RUNTIME_CLEAN_ON_EXIT_DIR_PATH);
        let storageHost = context
            .runtimeStorageHost
            .clone()
            .expect("STT recognition requires the runtime storage host");
        Self {
            configManager: SttConfigManager::newWithStorage(paths, storageHost),
            context,
            temporaryAudioDirectory,
        }
    }

    /// Transcribes one in-memory audio payload with the selected STT configuration.
    pub async fn transcribeCurrent(
        &self,
        audioBytes: Vec<u8>,
        fileName: String,
        contentType: String,
        language: Option<String>,
    ) -> Result<SttRecognitionResult, String> {
        let config = self.configManager.getCurrentSttConfig()?;
        self.transcribeWithConfig(config, audioBytes, fileName, contentType, language).await
    }

    /// Transcribes one in-memory audio payload with an explicit STT configuration id.
    pub async fn transcribeWithConfigId(
        &self,
        configId: String,
        audioBytes: Vec<u8>,
        fileName: String,
        contentType: String,
        language: Option<String>,
    ) -> Result<SttRecognitionResult, String> {
        let config = self.configManager.getSttConfig(&configId)?;
        self.transcribeWithConfig(config, audioBytes, fileName, contentType, language).await
    }

    /// Routes one STT request to its configured provider implementation.
    async fn transcribeWithConfig(
        &self,
        config: SttConfig,
        audioBytes: Vec<u8>,
        fileName: String,
        contentType: String,
        language: Option<String>,
    ) -> Result<SttRecognitionResult, String> {
        if audioBytes.is_empty() {
            return Err("STT audio payload is empty".to_string());
        }
        let providerType = SttProviderType::normalize(&config.providerType);
        if providerType == SttProviderType::LOCAL_MODEL {
            let response = self.transcribeLocal(config.model, audioBytes, contentType, language).await?;
            return Ok(SttRecognitionResult {
                text: response.text,
            });
        }
        SpeechToTextServiceFactory::createService(&config)?.transcribe(
            &config,
            &audioBytes,
            &fileName,
            &contentType,
            language.as_deref(),
        ).await
    }

    /// Runs local STT from one runtime-owned temporary WAV file and removes it afterward.
    async fn transcribeLocal(
        &self,
        modelBinding: String,
        audioBytes: Vec<u8>,
        contentType: String,
        language: Option<String>,
    ) -> Result<operit_local_models::LocalInference::LocalSttResponse, String> {
        if contentType.trim() != "audio/wav" {
            return Err("LOCAL_MODEL STT requires audio/wav input".to_string());
        }
        let model = LocalProviderService::parseModelBinding(modelBinding)?;
        let localProvider = LocalProviderService::getInstance(&self.context)?;
        self.transcribeLocalWithTemporaryInput(model, localProvider, audioBytes, language).await
    }

    /// Runs local STT with a host-owned temporary audio file.
    async fn transcribeLocalWithTemporaryInput(
        &self,
        model: operit_local_models::LocalInference::LocalModelSelection,
        localProvider: LocalProviderService,
        audioBytes: Vec<u8>,
        language: Option<String>,
    ) -> Result<operit_local_models::LocalInference::LocalSttResponse, String> {
        let audioInspection = inspectLocalPcmWave(&audioBytes)?;
        if audioInspection.peakSample == 0 {
            return Err(format!(
                "LOCAL_MODEL STT received silent WAV input ({})",
                audioInspection.describe()
            ));
        }
        let inputDescription = audioInspection.describe();
        let filesystem = self.context.vfs()?;
        filesystem
            .makeDirectory(&self.temporaryAudioDirectory.to_string_lossy(), true)
            .map_err(errorString)?;
        let audioPath = self
            .temporaryAudioDirectory
            .join(format!("local-stt-{}.wav", Uuid::new_v4()));
        let audioPath = audioPath.to_string_lossy().to_string();
        let _pending = filesystem.stageCacheFile(&audioPath).map_err(errorString)?;
        filesystem
            .writeFileBytes(&audioPath, &audioBytes)
            .map_err(errorString)?;
        let recognition = localProvider.transcribeAudio(model, audioPath.clone(), language).await;
        let cleanup = filesystem
            .deleteFile(&audioPath, false)
            .map_err(errorString);
        match (recognition, cleanup) {
            (Ok(response), Ok(())) => Ok(response),
            (Err(error), Ok(())) => Err(format!("{error}; input={inputDescription}")),
            (Ok(_), Err(error)) => Err(format!(
                "failed to remove local STT input: {error}; input={inputDescription}"
            )),
            (Err(recognitionError), Err(cleanupError)) => Err(format!(
                "{recognitionError}; failed to remove local STT input: {cleanupError}; input={inputDescription}"
            )),
        }
    }

    /// Opens one live STT stream session bound to [configId], or to the selected
    /// configuration when it is `None`. Pushed audio must be 16 kHz mono PCM16.
    pub fn startStreamSession(
        &self,
        configId: Option<String>,
        language: Option<String>,
    ) -> Result<String, String> {
        let config = match configId {
            Some(configId) => self.configManager.getSttConfig(&configId)?,
            None => self.configManager.getCurrentSttConfig()?,
        };
        let incremental =
            SttProviderType::normalize(&config.providerType) == SttProviderType::LOCAL_MODEL;
        let (events, eventReceiver) = mpsc::unbounded_channel::<String>();
        let sessionId = Uuid::new_v4().to_string();
        let session = Arc::new(SttStreamSession {
            service: self.clone(),
            config,
            language,
            incremental,
            events,
            eventReceiver: Mutex::new(Some(eventReceiver)),
            state: Mutex::new(SttStreamState::default()),
            idle: Notify::new(),
        });
        lockSttStreamSessions()?.insert(sessionId.clone(), session);
        Ok(sessionId)
    }

    /// Streams the transcript recognized so far in one live STT stream session.
    pub fn streamPartialText(&self, sessionId: String) -> SttPartialTextStream {
        SttPartialTextStream {
            receiver: SttStreamSession::resolve(&sessionId).ok().and_then(|session| {
                session
                    .eventReceiver
                    .lock()
                    .ok()
                    .and_then(|mut receiver| receiver.take())
            }),
        }
    }

    /// Appends 16 kHz mono PCM16 samples to one live STT stream session.
    pub fn pushStreamAudio(
        &self,
        sessionId: String,
        audio: Vec<u8>,
    ) -> Result<(), String> {
        SttStreamSession::resolve(&sessionId)?.push(audio)
    }

    /// Recognizes the remaining audio, returns the complete transcript and
    /// releases one live STT stream session.
    pub async fn finishStreamSession(&self, sessionId: String) -> Result<String, String> {
        let session = SttStreamSession::resolve(&sessionId)?;
        session.finishInput()?;
        let _cleanup = FinishedSttSession(sessionId);
        session.waitForTranscript().await
    }

    /// Releases one live STT stream session without recognizing its audio.
    pub fn cancelStreamSession(&self, sessionId: String) -> Result<(), String> {
        let session = SttStreamSession::resolve(&sessionId)?;
        session.cancel();
        lockSttStreamSessions()?.remove(&sessionId);
        Ok(())
    }
}

impl LocalPcmWaveInspection {
    /// Formats one human-readable summary of the inspected WAV payload.
    fn describe(&self) -> String {
        format!(
            "wav={}ms, {}Hz, {}ch, {}bit, data={} bytes, peak={} ({:.1} dBFS), rms={:.1} dBFS",
            self.durationMs,
            self.sampleRate,
            self.channelCount,
            self.bitsPerSample,
            self.dataBytes,
            self.peakSample,
            sampleDbfs(self.peakSample as f64),
            sampleDbfs(self.rmsSample)
        )
    }
}

/// Inspects one local STT WAV payload and verifies the exact PCM contract.
fn inspectLocalPcmWave(audioBytes: &[u8]) -> Result<LocalPcmWaveInspection, String> {
    if audioBytes.len() < 12 {
        return Err(format!(
            "LOCAL_MODEL STT WAV is too small: {} bytes",
            audioBytes.len()
        ));
    }
    if &audioBytes[0..4] != b"RIFF" {
        return Err("LOCAL_MODEL STT WAV must start with RIFF".to_string());
    }
    if &audioBytes[8..12] != b"WAVE" {
        return Err("LOCAL_MODEL STT WAV must use WAVE format".to_string());
    }

    let mut cursor = 12usize;
    let mut fmtChunk = None;
    let mut dataChunk = None;
    while cursor + 8 <= audioBytes.len() {
        let chunkId = &audioBytes[cursor..cursor + 4];
        let chunkSize = readLeU32(audioBytes, cursor + 4)? as usize;
        let chunkDataStart = cursor + 8;
        let chunkDataEnd = chunkDataStart
            .checked_add(chunkSize)
            .ok_or_else(|| "LOCAL_MODEL STT WAV chunk size overflow".to_string())?;
        if chunkDataEnd > audioBytes.len() {
            return Err(format!(
                "LOCAL_MODEL STT WAV chunk exceeds file size: chunk={} bytes, file={} bytes",
                chunkSize,
                audioBytes.len()
            ));
        }
        if chunkId == b"fmt " {
            fmtChunk = Some(&audioBytes[chunkDataStart..chunkDataEnd]);
        }
        if chunkId == b"data" {
            dataChunk = Some(&audioBytes[chunkDataStart..chunkDataEnd]);
        }
        cursor = chunkDataEnd + (chunkSize % 2);
    }

    let fmtChunk =
        fmtChunk.ok_or_else(|| "LOCAL_MODEL STT WAV is missing fmt chunk".to_string())?;
    if fmtChunk.len() < 16 {
        return Err(format!(
            "LOCAL_MODEL STT WAV fmt chunk is too small: {} bytes",
            fmtChunk.len()
        ));
    }
    let audioFormat = readLeU16(fmtChunk, 0)?;
    let channelCount = readLeU16(fmtChunk, 2)?;
    let sampleRate = readLeU32(fmtChunk, 4)?;
    let byteRate = readLeU32(fmtChunk, 8)?;
    let bitsPerSample = readLeU16(fmtChunk, 14)?;
    if audioFormat != LOCAL_STT_PCM_FORMAT {
        return Err(format!(
            "LOCAL_MODEL STT WAV must be PCM format {}, got {}",
            LOCAL_STT_PCM_FORMAT, audioFormat
        ));
    }
    if channelCount != LOCAL_STT_CHANNEL_COUNT {
        return Err(format!(
            "LOCAL_MODEL STT WAV must be mono, got {} channels",
            channelCount
        ));
    }
    if bitsPerSample != LOCAL_STT_BITS_PER_SAMPLE {
        return Err(format!(
            "LOCAL_MODEL STT WAV must be {}-bit PCM, got {}",
            LOCAL_STT_BITS_PER_SAMPLE, bitsPerSample
        ));
    }
    if sampleRate == 0 || byteRate == 0 {
        return Err(format!(
            "LOCAL_MODEL STT WAV has invalid rate metadata: sampleRate={}, byteRate={}",
            sampleRate, byteRate
        ));
    }

    let dataChunk =
        dataChunk.ok_or_else(|| "LOCAL_MODEL STT WAV is missing data chunk".to_string())?;
    if dataChunk.is_empty() {
        return Err("LOCAL_MODEL STT WAV data chunk is empty".to_string());
    }
    if dataChunk.len() % 2 != 0 {
        return Err(format!(
            "LOCAL_MODEL STT WAV PCM16 data has an incomplete sample: {} bytes",
            dataChunk.len()
        ));
    }

    let mut peakSample = 0u32;
    let mut sumSquares = 0f64;
    let mut sampleCount = 0usize;
    for sampleBytes in dataChunk.chunks_exact(2) {
        let sample = i16::from_le_bytes([sampleBytes[0], sampleBytes[1]]);
        let magnitude = (sample as i32).abs() as u32;
        peakSample = peakSample.max(magnitude);
        let sampleValue = sample as f64;
        sumSquares += sampleValue * sampleValue;
        sampleCount += 1;
    }
    let rmsSample = (sumSquares / sampleCount as f64).sqrt();
    let durationMs = dataChunk.len() as u64 * 1000 / byteRate as u64;
    Ok(LocalPcmWaveInspection {
        sampleRate,
        channelCount,
        bitsPerSample,
        dataBytes: dataChunk.len(),
        durationMs,
        peakSample,
        rmsSample,
    })
}

/// Reads one little-endian u16 from a byte slice.
fn readLeU16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let end = offset + 2;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| "LOCAL_MODEL STT WAV numeric field is truncated".to_string())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

/// Reads one little-endian u32 from a byte slice.
fn readLeU32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let end = offset + 4;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| "LOCAL_MODEL STT WAV numeric field is truncated".to_string())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Converts one PCM amplitude into dBFS.
fn sampleDbfs(sample: f64) -> f64 {
    if sample <= 0.0 {
        return f64::NEG_INFINITY;
    }
    20.0 * (sample / 32768.0).log10()
}

/// Converts one displayable I/O error into a string.
fn errorString(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Sample rate of the PCM16 audio accepted by one stream session.
const STT_STREAM_SAMPLE_RATE: u32 = 16_000;

/// Bytes of one 20 ms analysis frame of mono PCM16.
const STT_STREAM_FRAME_BYTES: usize = STT_STREAM_SAMPLE_RATE as usize / 50 * 2;

/// Mean squared sample above which one frame counts as audible, about -39 dBFS.
const STT_STREAM_AUDIBLE_MEAN_SQUARE: i64 = 360 * 360;

/// Require 160 ms of voiced frames within 240 ms, allowing brief gaps between syllables.
const STT_STREAM_SPEECH_FRAMES: usize = 8;
const STT_STREAM_ONSET_WINDOW: usize = 12;

/// Frames kept ahead of a phrase so its first syllables are not clipped, 240 ms.
const STT_STREAM_PRE_ROLL_FRAMES: usize = 12;

/// Frames held before a phrase opens: the pre-roll plus the speech opening it.
const STT_STREAM_HISTORY_FRAMES: usize =
    STT_STREAM_PRE_ROLL_FRAMES + STT_STREAM_ONSET_WINDOW;

/// Consecutive silent frames that close a phrase, 500 ms.
const STT_STREAM_PHRASE_SILENCE_FRAMES: usize = 25;

/// Local streaming decoders need trailing context to emit their final tokens.
/// Pad in memory without extending the 500 ms end-of-speech deadline.
const STT_STREAM_PHRASE_TAIL_FRAMES: usize = 40;

/// Frames after which uninterrupted speech is cut at its quietest frame, 12 s.
const STT_STREAM_MAX_PHRASE_FRAMES: usize = 600;

/// Trailing frames searched for that cut, 1.5 s.
const STT_STREAM_CUT_SEARCH_FRAMES: usize = 75;

/// Streams the transcript recognized so far in one STT stream session.
pub struct SttPartialTextStream {
    receiver: Option<mpsc::UnboundedReceiver<String>>,
}

impl Stream for SttPartialTextStream {
    type Item = String;

    /// Delivers each updated transcript in recognition order until the session ends.
    fn collect<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(Self::Item),
    ) -> CollectFuture<'a> {
        Box::pin(async move {
            let Some(receiver) = self.receiver.as_mut() else {
                return;
            };
            while let Some(text) = receiver.recv().await {
                collector(text);
            }
        })
    }
}

/// Audio and recognition progress shared by the feeder, the worker and the finisher.
#[derive(Default)]
struct SttStreamState {
    segmenter: SttPhraseSegmenter,
    audio: Vec<u8>,
    phrases: VecDeque<Vec<u8>>,
    recognizing: bool,
    transcript: String,
    failure: Option<String>,
    finished: bool,
}

/// Owns one live microphone stream until it is finished or cancelled.
struct SttStreamSession {
    service: SttRecognitionService,
    config: SttConfig,
    language: Option<String>,
    /// Whether phrases are recognized while the stream is open. Remote providers
    /// bill per request, so their audio is recognized once when the stream ends.
    incremental: bool,
    events: mpsc::UnboundedSender<String>,
    eventReceiver: Mutex<Option<mpsc::UnboundedReceiver<String>>>,
    state: Mutex<SttStreamState>,
    idle: Notify,
}

struct FinishedSttSession(String);

impl Drop for FinishedSttSession {
    /// Releases a finishing session when its request returns or is cancelled.
    fn drop(&mut self) {
        if let Ok(mut sessions) = lockSttStreamSessions() {
            sessions.remove(&self.0);
        }
    }
}

impl SttStreamSession {
    /// Resolves one live session by id.
    fn resolve(sessionId: &str) -> Result<Arc<Self>, String> {
        lockSttStreamSessions()?
            .get(sessionId)
            .cloned()
            .ok_or_else(|| "STT stream session does not exist or has finished".to_string())
    }

    /// Locks the session state.
    fn lockState(&self) -> Result<MutexGuard<'_, SttStreamState>, String> {
        self.state
            .lock()
            .map_err(|_| "STT stream session mutex poisoned".to_string())
    }

    /// Buffers pushed audio and queues every phrase that ended at a pause.
    fn push(self: &Arc<Self>, audio: Vec<u8>) -> Result<(), String> {
        if audio.is_empty() {
            return Ok(());
        }
        {
            let mut state = self.lockState()?;
            if let Some(failure) = &state.failure {
                return Err(failure.clone());
            }
            if state.finished {
                return Err("STT stream session has already finished".to_string());
            }
            if self.incremental {
                let phrases = state.segmenter.push(&audio);
                state.phrases.extend(phrases);
            } else {
                state.audio.extend_from_slice(&audio);
            }
        }
        self.scheduleRecognition()
    }

    /// Keeps a single worker draining queued phrases in order.
    fn scheduleRecognition(self: &Arc<Self>) -> Result<(), String> {
        {
            let mut state = self.lockState()?;
            if state.recognizing || state.phrases.is_empty() {
                return Ok(());
            }
            state.recognizing = true;
        }
        let session = Arc::clone(self);
        let scheduled = defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "operit-stt-stream-phrase",
            Box::new(move || Box::pin(async move { session.recognizeQueuedPhrases().await })),
        );
        if let Err(error) = scheduled {
            let error = errorString(error);
            let mut state = self.lockState()?;
            state.recognizing = false;
            state.failure.get_or_insert_with(|| error.clone());
            state.phrases.clear();
            self.idle.notify_waiters();
            return Err(error);
        }
        Ok(())
    }

    /// Recognizes queued phrases in arrival order until the queue is empty.
    async fn recognizeQueuedPhrases(self: &Arc<Self>) {
        loop {
            let phrase = {
                let mut state = match self.lockState() {
                    Ok(state) => state,
                    Err(_) => break,
                };
                match state.phrases.pop_front() {
                    Some(phrase) => phrase,
                    None => {
                        state.recognizing = false;
                        self.idle.notify_waiters();
                        break;
                    }
                }
            };
            let skipped = match self.lockState() {
                Ok(state) => state.failure.is_some(),
                Err(_) => true,
            };
            let outcome = if skipped {
                Ok(())
            } else {
                self.recognizePhrase(&phrase).await
            };
            if let Err(error) = outcome {
                if let Ok(mut state) = self.lockState() {
                    state.failure.get_or_insert(error);
                    state.phrases.clear();
                }
            }
        }
    }

    /// Recognizes one phrase, extends the transcript and publishes it.
    async fn recognizePhrase(&self, phrase: &[u8]) -> Result<(), String> {
        let fileName = format!("operit-stt-stream-{}.wav", Uuid::new_v4());
        let response = self.service.transcribeWithConfig(
            self.config.clone(),
            buildStreamWave(phrase),
            fileName,
            "audio/wav".to_string(),
            self.language.clone(),
        ).await?;
        let transcript = {
            let mut state = self.lockState()?;
            appendPhraseText(&mut state.transcript, &response.text);
            state.transcript.clone()
        };
        // A dropped receiver means nobody is watching; finish still returns the transcript.
        let _ = self.events.send(transcript);
        Ok(())
    }

    /// Closes the input and queues the final phrase behind earlier audio.
    fn finishInput(&self) -> Result<(), String> {
        let mut state = self.lockState()?;
        if state.finished {
            return Err("STT stream session has already finished".to_string());
        }
        state.finished = true;
        let remainder = if self.incremental {
            state.segmenter.finish()
        } else {
            std::mem::take(&mut state.audio)
        };
        if !remainder.is_empty() {
            state.phrases.push_back(remainder);
        }
        Ok(())
    }

    /// Awaits the recognition worker and returns the complete transcript.
    async fn waitForTranscript(self: &Arc<Self>) -> Result<String, String> {
        self.scheduleRecognition()?;
        loop {
            let idle = self.idle.notified();
            tokio::pin!(idle);
            idle.as_mut().enable();
            {
                let state = self.lockState()?;
                if !state.recognizing {
                    return match &state.failure {
                        Some(failure) => Err(failure.clone()),
                        None => Ok(state.transcript.clone()),
                    };
                }
            }
            idle.await;
        }
    }

    /// Drops queued audio and stops recognizing without returning a transcript.
    fn cancel(&self) {
        if let Ok(mut state) = self.lockState() {
            state.finished = true;
            state.phrases.clear();
            state
                .failure
                .get_or_insert_with(|| "STT stream session was cancelled".to_string());
        }
    }
}

/// Stores live sessions because the proxy rebuilds service objects per request.
fn sttStreamSessionRegistry() -> &'static Mutex<BTreeMap<String, Arc<SttStreamSession>>> {
    static REGISTRY: OnceLock<Mutex<BTreeMap<String, Arc<SttStreamSession>>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Locks the stream session registry.
fn lockSttStreamSessions(
) -> Result<MutexGuard<'static, BTreeMap<String, Arc<SttStreamSession>>>, String> {
    sttStreamSessionRegistry()
        .lock()
        .map_err(|_| "STT stream session registry mutex poisoned".to_string())
}

/// Splits one PCM16 stream into phrases at pauses so that each phrase can be
/// recognized while the speaker is still talking.
#[derive(Default)]
struct SttPhraseSegmenter {
    leftover: Vec<u8>,
    history: VecDeque<(i64, Vec<u8>)>,
    phrase: Vec<u8>,
    energies: VecDeque<i64>,
    quiet: usize,
    open: bool,
}

impl SttPhraseSegmenter {
    /// Feeds PCM16 samples and returns every phrase that ended at a pause.
    fn push(&mut self, audio: &[u8]) -> Vec<Vec<u8>> {
        let mut phrases = Vec::new();
        let mut rest = audio;
        if !self.leftover.is_empty() {
            let take = (STT_STREAM_FRAME_BYTES - self.leftover.len()).min(rest.len());
            self.leftover.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.leftover.len() < STT_STREAM_FRAME_BYTES {
                return phrases;
            }
            let frame = std::mem::take(&mut self.leftover);
            if let Some(phrase) = self.pushFrame(frame) {
                phrases.push(phrase);
            }
        }
        let mut cursor = 0;
        while cursor + STT_STREAM_FRAME_BYTES <= rest.len() {
            let frame = rest[cursor..cursor + STT_STREAM_FRAME_BYTES].to_vec();
            if let Some(phrase) = self.pushFrame(frame) {
                phrases.push(phrase);
            }
            cursor += STT_STREAM_FRAME_BYTES;
        }
        self.leftover.extend_from_slice(&rest[cursor..]);
        phrases
    }

    /// Tracks one 20 ms frame and returns a phrase as soon as it ends.
    fn pushFrame(&mut self, frame: Vec<u8>) -> Option<Vec<u8>> {
        let meanSquare = frameMeanSquare(&frame);
        let audible = meanSquare > STT_STREAM_AUDIBLE_MEAN_SQUARE;
        if !self.open {
            self.history.push_back((meanSquare, frame));
            while self.history.len() > STT_STREAM_HISTORY_FRAMES {
                self.history.pop_front();
            }
            let (onset, _) = self.history.iter().enumerate().rev()
                .take(STT_STREAM_ONSET_WINDOW)
                .filter(|(_, (energy, _))| *energy > STT_STREAM_AUDIBLE_MEAN_SQUARE)
                .nth(STT_STREAM_SPEECH_FRAMES - 1)?;
            self.open = true;
            self.quiet = 0;
            let start = onset.saturating_sub(STT_STREAM_PRE_ROLL_FRAMES);
            for (energy, bytes) in std::mem::take(&mut self.history).into_iter().skip(start) {
                self.energies.push_back(energy);
                self.phrase.extend_from_slice(&bytes);
            }
            return None;
        }
        self.phrase.extend_from_slice(&frame);
        self.energies.push_back(meanSquare);
        if audible {
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        if self.quiet >= STT_STREAM_PHRASE_SILENCE_FRAMES {
            return Some(self.finish());
        }
        if self.energies.len() >= STT_STREAM_MAX_PHRASE_FRAMES {
            let searchStart = self.energies.len() - STT_STREAM_CUT_SEARCH_FRAMES;
            let cutFrame = (searchStart..self.energies.len())
                .min_by_key(|index| self.energies[*index])
                .unwrap_or(searchStart);
            let cutBytes = (cutFrame + 1) * STT_STREAM_FRAME_BYTES;
            let phrase = self.phrase[..cutBytes].to_vec();
            self.phrase.drain(..cutBytes);
            self.energies.drain(..=cutFrame);
            self.quiet = 0;
            return Some(Self::withDecoderTail(phrase, 0));
        }
        None
    }

    /// Supplies lookahead only to the local decoder, never to the pause detector.
    fn withDecoderTail(mut phrase: Vec<u8>, quiet: usize) -> Vec<u8> {
        if !phrase.is_empty() {
            let padding = STT_STREAM_PHRASE_TAIL_FRAMES.saturating_sub(quiet);
            phrase.resize(phrase.len() + padding * STT_STREAM_FRAME_BYTES, 0);
        }
        phrase
    }

    /// Preserves every complete PCM sample when capture stops between analysis frames.
    fn finish(&mut self) -> Vec<u8> {
        let mut last = std::mem::take(self);
        if last.open {
            last.phrase.extend_from_slice(&last.leftover[..last.leftover.len() / 2 * 2]);
        }
        Self::withDecoderTail(last.phrase, last.quiet)
    }
}

/// Returns the mean squared sample of one PCM16 frame.
fn frameMeanSquare(frame: &[u8]) -> i64 {
    let mut sum = 0i64;
    for sample in frame.chunks_exact(2) {
        let value = i16::from_le_bytes([sample[0], sample[1]]) as i64;
        sum += value * value;
    }
    sum / (frame.len() / 2).max(1) as i64
}

/// Builds one 16 kHz mono PCM16 WAV file around a stream phrase.
fn buildStreamWave(pcm: &[u8]) -> Vec<u8> {
    const HEADER_BYTES: usize = 44;
    const BLOCK_ALIGN: u16 = 2;
    const BYTE_RATE: u32 = STT_STREAM_SAMPLE_RATE * BLOCK_ALIGN as u32;
    let mut wave = Vec::with_capacity(HEADER_BYTES + pcm.len());
    wave.extend_from_slice(b"RIFF");
    wave.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    wave.extend_from_slice(b"WAVEfmt ");
    wave.extend_from_slice(&16u32.to_le_bytes());
    wave.extend_from_slice(&1u16.to_le_bytes());
    wave.extend_from_slice(&1u16.to_le_bytes());
    wave.extend_from_slice(&STT_STREAM_SAMPLE_RATE.to_le_bytes());
    wave.extend_from_slice(&BYTE_RATE.to_le_bytes());
    wave.extend_from_slice(&BLOCK_ALIGN.to_le_bytes());
    wave.extend_from_slice(&16u16.to_le_bytes());
    wave.extend_from_slice(b"data");
    wave.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wave.extend_from_slice(pcm);
    wave
}

/// Appends one recognized phrase, spacing only between Latin words so that
/// Chinese phrases join as continuous text.
fn appendPhraseText(transcript: &mut String, phrase: &str) {
    let phrase = phrase.trim();
    if phrase.is_empty() {
        return;
    }
    if let (Some(last), Some(first)) = (transcript.chars().last(), phrase.chars().next()) {
        if last.is_ascii_alphanumeric() && first.is_ascii_alphanumeric() {
            transcript.push(' ');
        }
    }
    transcript.push_str(phrase);
}

#[cfg(test)]
mod stream_session_tests {
    use super::*;

    /// Builds frames of one constant amplitude, 20 ms each.
    fn pcm(frames: usize, amplitude: i16) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(frames * STT_STREAM_FRAME_BYTES);
        for _ in 0..frames * (STT_STREAM_FRAME_BYTES / 2) {
            bytes.extend_from_slice(&amplitude.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn segmenter_closes_a_phrase_after_a_pause() {
        let mut segmenter = SttPhraseSegmenter::default();
        assert!(segmenter.push(&pcm(100, 0)).is_empty());
        assert!(segmenter.push(&pcm(40, 1200)).is_empty());
        let phrases = segmenter.push(&pcm(25, 0));
        assert_eq!(phrases.len(), 1);
        assert_eq!(phrases[0].len(), (12 + 40 + STT_STREAM_PHRASE_TAIL_FRAMES) * STT_STREAM_FRAME_BYTES);
        assert!(segmenter.push(&pcm(20, 0)).is_empty());
        assert!(segmenter.push(&pcm(30, 1200)).is_empty());
        assert_eq!(
            segmenter.finish().len(),
            (12 + 30 + STT_STREAM_PHRASE_TAIL_FRAMES) * STT_STREAM_FRAME_BYTES
        );
        assert!(segmenter.finish().is_empty());
    }

    /// Tests a short command whose first two syllables straddle a brief consonant.
    #[test]
    fn segmenter_preserves_gapped_onset_and_flushes_without_extra_delay() {
        let mut segmenter = SttPhraseSegmenter::default();
        let mut speech = pcm(4, 1300);
        speech.extend(pcm(1, 0));
        speech.extend(pcm(6, 1500));
        assert!(segmenter.push(&speech).is_empty());
        assert!(segmenter.push(&pcm(24, 0)).is_empty());
        let mut expected = speech;
        expected.extend(pcm(40, 0));
        assert_eq!(segmenter.push(&pcm(1, 0)), vec![expected]);
        assert!(segmenter.finish().is_empty());
    }

    /// Keeps the last short fragment on stop and ignores isolated noise spikes.
    #[test]
    fn segmenter_preserves_pcm_tail_but_rejects_sparse_noise() {
        let mut segmenter = SttPhraseSegmenter::default();
        for _ in 0..10 {
            assert!(segmenter.push(&pcm(1, 1100)).is_empty());
            assert!(segmenter.push(&pcm(3, 0)).is_empty());
        }
        assert!(segmenter.finish().is_empty());
        let mut speech = pcm(10, 1200);
        speech.extend_from_slice(&[8, 9, 10, 11]);
        segmenter.push(&speech);
        speech.extend(pcm(40, 0));
        assert_eq!(segmenter.finish(), speech);
    }

    #[test]
    fn segmenter_joins_frames_split_across_pushes() {
        let mut segmenter = SttPhraseSegmenter::default();
        let mut audio = pcm(3, 0);
        audio.extend(pcm(20, 1200));
        audio.extend(pcm(25, 0));
        let split = STT_STREAM_FRAME_BYTES * 10 + 7;
        assert!(segmenter.push(&audio[..split]).is_empty());
        let phrases = segmenter.push(&audio[split..]);
        assert_eq!(phrases.len(), 1);
        assert_eq!(
            phrases[0].len(),
            (3 + 20 + STT_STREAM_PHRASE_TAIL_FRAMES) * STT_STREAM_FRAME_BYTES
        );
    }

    #[test]
    fn segmenter_cuts_long_speech_at_its_quietest_frame() {
        let mut segmenter = SttPhraseSegmenter::default();
        let mut leading = pcm(12, 0);
        leading.extend(pcm(
            STT_STREAM_MAX_PHRASE_FRAMES - 12 - 1,
            1200,
        ));
        assert!(segmenter.push(&leading).is_empty());
        let mut trailing = pcm(1, 400);
        trailing.extend(pcm(12, 1200));
        let phrases = segmenter.push(&trailing);
        assert_eq!(phrases.len(), 1);
        assert_eq!(
            phrases[0].len(),
            (STT_STREAM_MAX_PHRASE_FRAMES + STT_STREAM_PHRASE_TAIL_FRAMES) * STT_STREAM_FRAME_BYTES
        );
        assert_eq!(
            segmenter.finish().len(),
            (12 + STT_STREAM_PHRASE_TAIL_FRAMES) * STT_STREAM_FRAME_BYTES
        );
    }

    #[test]
    fn phrases_join_without_breaking_chinese_or_gluing_latin_words() {
        let mut transcript = String::new();
        appendPhraseText(&mut transcript, "  remind me to ");
        appendPhraseText(&mut transcript, "water the ferns");
        assert_eq!(transcript, "remind me to water the ferns");
        let mut chinese = String::new();
        appendPhraseText(&mut chinese, "帮我打开");
        appendPhraseText(&mut chinese, "浏览器");
        appendPhraseText(&mut chinese, "，然后搜索");
        assert_eq!(chinese, "帮我打开浏览器，然后搜索");
    }

    #[test]
    fn stream_wave_declares_16khz_mono_pcm16() {
        let wave = buildStreamWave(&pcm(2, 1200));
        assert_eq!(&wave[0..4], b"RIFF");
        assert_eq!(&wave[8..12], b"WAVE");
        assert_eq!(
            u16::from_le_bytes(wave[22..24].try_into().unwrap()),
            1
        );
        assert_eq!(
            u32::from_le_bytes(wave[24..28].try_into().unwrap()),
            16_000
        );
        assert_eq!(
            u32::from_le_bytes(wave[40..44].try_into().unwrap()),
            2 * STT_STREAM_FRAME_BYTES as u32
        );
    }
}
