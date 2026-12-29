//! Real application, host scheduler and local storage. Only provider HTTP is simulated.
use base64::{engine::general_purpose::STANDARD, Engine};
use operit_host_api::HostManager::HostManager;
use operit_host_api::*;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_scheduler::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::{ApiProviderType, ModelCapabilities, ProviderProfile};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::data::preferences::FunctionalConfigManager::FunctionalConfigManager;
use operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager;
use serde_json::{json, Value};
use std::io::Cursor;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Studio(Mutex<Vec<HttpRequestData>>);

impl Studio {
    fn reply(&self, request: HttpRequestData) -> HttpResponseData {
        let url = request.url.clone();
        if url.ends_with("/chat/completions") {
            let payload: Value = serde_json::from_slice(&request.body).unwrap();
            assert_eq!(payload["stream"], true);
        }
        let attempt = {
            let mut calls = self.0.lock().unwrap();
            calls.push(request);
            calls.iter().filter(|call| call.url == url).count()
        };
        let body = if url.ends_with("/models") {
            json!({"data":[{"id":"gpt-4o"},{"id":"gpt-image-2.6-flare"},{"id":"sora-2"}]})
        } else if url.ends_with("/chat/completions") {
            let text = json!({"identity":"Blue paper fish","idle":"drift","greeting":"turn","thinking":"hover","complete":"dip"});
            let delta = json!({"id":"motion","model":"gpt-4o","object":"chat.completion.chunk","created":1,
                "choices":[{"index":0,"delta":{"role":"assistant","content":text.to_string()},"finish_reason":null}]});
            let finish = json!({"id":"motion","model":"gpt-4o","object":"chat.completion.chunk","created":1,
                "choices":[{"index":0,"delta":{},"finish_reason":"stop"}]});
            let events = format!("data: {delta}\n\ndata: {finish}\n\ndata: [DONE]\n\n");
            let mut reply = response(url, events.into_bytes());
            reply.headers = vec![("Content-Type".into(), "text/event-stream".into())];
            return reply;
        } else if url.ends_with("/images/edits") {
            let mut gif = Vec::new();
            {
                let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
                for c in [0, 255] {
                    let frame = image::RgbaImage::from_pixel(2, 2, image::Rgba([c, 0, 0, 255]));
                    encoder.encode_frame(image::Frame::new(frame)).unwrap();
                }
            }
            json!({"data":[{"b64_json":STANDARD.encode(gif)}]})
        } else if url.ends_with("/videos") {
            assert_eq!(attempt, 1, "only one video may be submitted");
            json!({"id":"film","status":"queued"})
        } else if (url.ends_with("/videos/film") || url.ends_with("/videos/film/content"))
            && attempt == 1
        {
            let mut busy = response(url, Vec::new());
            busy.statusCode = 429;
            busy.headers.push(("Retry-After".into(), "6".into()));
            return busy;
        } else if url.ends_with("/videos/film") {
            json!({"id":"film","status":"completed"})
        } else if url.ends_with("/videos/film/content") {
            return response(url, b"\0\0\0\x18ftypisom12345678".to_vec());
        } else {
            panic!("Unexpected request to {url}");
        };
        response(url, body.to_string().into_bytes())
    }
}

fn response(url: String, body: Vec<u8>) -> HttpResponseData {
    HttpResponseData {
        finalUrl: url,
        statusCode: 200,
        statusMessage: "OK".into(),
        headers: vec![("Content-Type".into(), "application/json".into())],
        body,
    }
}

impl HttpStreamHost for Studio {
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("Expected response metadata")
    }
    fn openHttpResponseStream(
        &self,
        _: String,
        request: HttpRequestData,
        head: HttpStreamResponseCallback,
        chunk: HttpStreamChunkCallback,
        closed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        let reply = self.reply(request);
        head(HttpResponseHead {
            finalUrl: reply.finalUrl,
            statusCode: 200,
            statusMessage: "OK".into(),
            headers: reply.headers,
        });
        chunk(reply.body);
        closed(Ok(()));
        Ok(())
    }
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl HttpHost for Studio {
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        Ok(self.reply(request))
    }
    fn downloadFiles(
        &self,
        _: HttpDownloadRequest,
        _: HttpDownloadControl,
        _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        panic!("Unexpected external download")
    }
}

async fn wait_for_result(app: &OperitApplication) -> Value {
    tokio::time::timeout(std::time::Duration::from_secs(45), async {
        loop {
            let state = app.mossAvatar(json!({"kind":"status"})).await.unwrap();
            match state["motionJob"]["phase"].as_str() {
                Some("planning" | "rendering") => {
                    tokio::time::sleep(std::time::Duration::from_millis(40)).await
                }
                Some("ready") => return state,
                _ => panic!("Unexpected job state {state}"),
            }
        }
    })
    .await
    .expect("motion worker stalled")
}

#[tokio::test]
async fn reference_to_four_gifs_and_a_video_preserves_the_original() {
    let root = std::env::temp_dir().join(format!("operit-motion-{}", uuid::Uuid::new_v4()));
    let storage = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let studio = Arc::new(Studio::default());
    let mut context = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
        .withRuntimeStorageHost(storage.clone())
        .withHttpHost(studio.clone())
        .withHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()))
        .withHostJavaScriptRuntimeHost(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    context.runtimeSqliteHost = Some(storage.clone());
    let app = OperitApplication::newWithContext(context);
    let models = ModelConfigManager::withStorage(storage.clone());
    let mut provider = ProviderProfile::new(
        String::new(),
        "Studio".into(),
        ApiProviderType::OPENAI_GENERIC,
        "https://motion.invalid/v1/chat/completions".into(),
    );
    provider.apiKey = "test".into();
    let id = models.createProviderProfile(provider).unwrap().id;
    app.getAvailableProviderModels(id.clone()).await.unwrap();
    models.createProviderModel(&id, "gpt-4o".into()).unwrap();
    models
        .updateCapabilitiesForModel(
            &id,
            "gpt-4o",
            ModelCapabilities {
                directImage: true,
                ..Default::default()
            },
        )
        .unwrap();
    FunctionalConfigManager::withStorage(storage)
        .setModelForFunction(FunctionType::CHAT, id.clone(), "gpt-4o".into())
        .unwrap();
    app.selectGenerationModel("image".into(), id.clone(), "gpt-image-2.6-flare".into())
        .unwrap();
    app.selectGenerationModel("video".into(), id, "sora-2".into())
        .unwrap();
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(64, 64, image::Rgba([0, 140, 255, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let reference = png.into_inner();
    let imported = app
        .importMossAvatar("portrait".into(), reference.clone())
        .unwrap();
    let source = imported["pending"]["portrait"].clone();
    app.mossAvatar(json!({"kind":"animate","slot":"set","reference":source,"format":"gif"}))
        .await
        .unwrap();
    let ready = wait_for_result(&app).await;
    assert_eq!(ready["motionJob"]["finished"], 4);
    assert_eq!(ready["active"], json!({}));
    for slot in ["idle", "greeting", "thinking", "complete"] {
        let clip = ready["pending"][slot].as_str().unwrap();
        assert!(clip.ends_with(".gif"));
        assert!(app
            .mossAvatarBytes(clip.to_string())
            .unwrap()
            .starts_with(b"GIF"));
    }
    let started = std::time::Instant::now();
    app.mossAvatar(json!({"kind":"animate","slot":"thinking","reference":source,"format":"video"}))
        .await
        .unwrap();
    let retake = wait_for_result(&app).await;
    // Four seconds to first status, then a six-second hold for each GET.
    assert!(started.elapsed() >= std::time::Duration::from_secs(16));
    assert_eq!(retake["pending"]["portrait"], source);
    assert_eq!(retake["pending"]["idle"], ready["pending"]["idle"]);
    assert!(retake["pending"]["thinking"]
        .as_str()
        .unwrap()
        .ends_with(".mp4"));
    // The chat path resolves "avatar" to this exact confirmed portrait and
    // shares the same job, storage and preview-only semantics as the dashboard.
    use operit_store::repository::ChatHistoryManager::{ChatHistoryManager, MOSS_CHAT_ID};
    use operit_store::RuntimeStorageHost::{defaultRuntimeSqliteHost, defaultRuntimeStorageHost};
    use operit_tools::tools::MediaGenerationTool::{GenerationRequest, PREVIEW};
    let history = ChatHistoryManager::getInstanceWithStorage(
        defaultRuntimeStorageHost(),
        defaultRuntimeSqliteHost(),
        operit_store::RuntimeStorePaths::RuntimeStorePaths::default(),
    )
    .unwrap();
    history.ensureMossChat("motion-test").unwrap();
    app.mossAvatar(json!({"kind":"apply","slot":"portrait","asset":source}))
        .await
        .unwrap();
    let job = app
        .toolHandler
        .runtimeSupport()
        .generate_chat_media(GenerationRequest {
            chat: MOSS_CHAT_ID.into(),
            tool: PREVIEW.into(),
            reference: Some("avatar".into()),
            prompt: String::new(),
            slot: Some("greeting".into()),
            animation: Some("gif".into()),
        })
        .await
        .unwrap();
    assert_eq!(job["status"], "accepted");
    let result = wait_for_result(&app).await;
    assert_eq!(result["motionJob"]["id"], job["job"]);
    assert_eq!(result["active"]["portrait"], source);
    assert!(result["active"]["greeting"].is_null());
    assert_ne!(result["pending"]["greeting"], ready["pending"]["greeting"]);
    let calls = studio.0.lock().unwrap();
    let video_calls: Vec<_> = calls
        .iter()
        .filter(|call| call.url.contains("/videos"))
        .collect();
    assert_eq!(video_calls.len(), 5);
    assert_eq!(video_calls[0].method, "POST");
    assert!(video_calls[1..]
        .iter()
        .all(|c| c.method == "GET" && c.url.contains("/videos/film")));
    let plans: Vec<_> = calls
        .iter()
        .filter(|c| c.url.ends_with("/chat/completions"))
        .collect();
    assert_eq!(plans.len(), 3);
    assert!(plans
        .iter()
        .all(|c| String::from_utf8_lossy(&c.body).contains("image_url")));
    let renders: Vec<_> = calls.iter().filter(|c| !c.fileParts.is_empty()).collect();
    assert_eq!(renders.len(), 6);
    for (request, gesture) in renders
        .iter()
        .zip(["drift", "turn", "hover", "dip", "hover", "turn"])
    {
        assert_eq!(request.fileParts[0].content, reference);
        assert!(request
            .formFields
            .iter()
            .any(|(name, value)| name == "prompt"
                && value.contains("Blue paper fish")
                && value.contains(gesture)));
    }
}
