//! Output modalities are separate from the media a chat model can read.
use base64::{engine::general_purpose::STANDARD, Engine};
use operit_host_api::HostManager::{defaultHostRuntimeTaskSchedulerHost, defaultHttpHost};
use operit_host_api::{HttpFilePart, HttpRequestData, HttpResponseData};
use operit_model::ModelConfigData::{ApiProviderType, ProviderProfile};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use super::ModelListFetcher::model_list::endpoint::models_path;
use super::ApiKeyProvider::ApiKeyOutcome;
use super::ProviderHttp::{apply_key, key_outcome, KeyAuthentication};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Image,
    Video,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaModel {
    pub id: String,
    pub kind: MediaKind,
}

pub fn native_minimax(provider: &ProviderProfile) -> bool {
    Url::parse(&provider.endpoint).is_ok_and(|url| {
        matches!(
            url.host_str(),
            Some("api.minimax.io" | "api.minimaxi.com" | "api.minimax.cn" | "api.minimax.chat")
        )
    })
}

pub fn minimax_models() -> impl Iterator<Item = MediaModel> {
    [
        "image-01",
        "image-01-live",
        "MiniMax-H3-Image",
        "MiniMax-H3-Image-Highspeed",
    ]
    .into_iter()
    .map(|id| MediaModel {
        id: id.into(),
        kind: MediaKind::Image,
    })
    .chain(
        [
            "MiniMax-H3",
            "MiniMax-H3-Highspeed",
            "MiniMax-H3-Lite",
            "MiniMax-H3-Max",
        ]
        .into_iter()
        .map(|id| MediaModel {
            id: id.into(),
            kind: MediaKind::Video,
        }),
    )
}

pub fn supported(provider: &ProviderProfile) -> bool {
    !ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId)
        && (native_minimax(provider)
            || matches!(
                provider.providerType,
                ApiProviderType::OPENAI
                    | ApiProviderType::OPENAI_GENERIC
                    | ApiProviderType::OPENAI_RESPONSES
                    | ApiProviderType::OPENAI_RESPONSES_GENERIC
                    | ApiProviderType::OPENAI_LOCAL
                    | ApiProviderType::MINIMAX
                    | ApiProviderType::OTHER
            ))
}

fn includes(value: &Value, kind: &str) -> bool {
    match value {
        Value::Array(values) => values.iter().any(|v| includes(v, kind)),
        Value::String(value) => value.split([',', ' ']).any(|item| {
            item.split('/')
                .next()
                .is_some_and(|part| part.eq_ignore_ascii_case(kind))
        }),
        _ => false,
    }
}

/// Match the image-edit models that accept native animated GIF parameters,
/// including provider-qualified names in a shared model catalogue.
pub fn supports_animated_gif(id: &str) -> bool {
    let leaf = id.rsplit('/').next().unwrap_or_default().to_ascii_lowercase().replace('_', "-");
    let name = leaf.strip_prefix("gpt-").unwrap_or(&leaf);
    matches!(name, "image-2.6" | "image-2.6-sunburst" | "image-2.6-flare")
}

pub fn media_family(id: &str, row: &Value) -> Option<MediaKind> {
    use MediaKind::*;
    for tag in [&row["kind"], &row["type"], &row["model_type"]] {
        match tag.as_str() {
            Some("video" | "video-generation" | "video_generation") => return Some(Video),
            Some("image" | "image-generation" | "image_generation") => return Some(Image),
            _ => {}
        }
    }
    let outputs = [
        &row["output_modalities"],
        &row["modalities"]["output"],
        &row["modalities"]["output_modalities"],
        &row["architecture"]["output_modalities"],
    ];
    let has = |kind: &str| outputs.iter().any(|value| includes(value, kind));
    if !has("text") {
        if has("video") {
            return Some(Video);
        }
        if has("image") {
            return Some(Image);
        }
    }
    let endpoints = &row["supported_endpoint_types"];
    if includes(endpoints, "openai-video") {
        return Some(Video);
    }
    if includes(endpoints, "image-generation") && !has("text") {
        return Some(Image);
    }
    let leaf = id
        .rsplit('/')
        .next()?
        .to_ascii_lowercase()
        .replace('_', "-");
    let family = |name: &str| {
        leaf == name
            || leaf
                .strip_prefix(name)
                .is_some_and(|suffix| suffix.starts_with(['-', '.', ':']))
    };
    if supports_animated_gif(id) {
        return Some(Image);
    }
    if [
        "minimax-h3-image",
        "image-01",
        "minimax-image-01",
        "gpt-image",
        "chatgpt-image",
        "dall-e",
        "qwen-image",
        "imagen",
        "seedream",
        "flux",
        "stable-diffusion",
        "sdxl",
        "cogview",
        "grok-imagine-image",
        "doubao-seedream",
        "nano-banana",
    ]
    .into_iter()
    .any(family)
    {
        return Some(Image);
    }
    if [
        "minimax-h3",
        "minimax-hailuo",
        "hailuo",
        "sora",
        "seedance",
        "doubao-seedance",
        "veo",
        "kling",
        "grok-imagine-video",
        "cogvideox",
        "wan2.1-t2v",
        "wan2.2-i2v",
    ]
    .into_iter()
    .any(family)
    {
        return Some(Video);
    }
    None
}

pub struct Media {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
    pub mime: &'static str,
}

impl Media {
    pub fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        let (extension, mime) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            ("png", "image/png")
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            ("jpg", "image/jpeg")
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            ("webp", "image/webp")
        } else if bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a") {
            ("gif", "image/gif")
        } else if bytes.get(4..8) == Some(b"ftyp") && bytes.len() > 16 {
            ("mp4", "video/mp4")
        } else if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
            ("webm", "video/webm")
        } else {
            return Err("Expected PNG, JPEG, WebP, GIF, MP4 or WebM content".into());
        };
        let limit = if mime.starts_with("video/") { 64 } else { 16 };
        if bytes.len() > limit * 1024 * 1024 {
            return Err(format!("Media exceeds {limit} MiB"));
        }
        Ok(Self {
            bytes,
            extension,
            mime,
        })
    }

    fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, STANDARD.encode(&self.bytes))
    }
}

struct Session {
    base: Url,
    headers: Vec<(String, String)>,
    key: String,
    minimax: bool,
}

impl Session {
    fn new(provider: &ProviderProfile, key: String) -> Result<Self, String> {
        let mut base = Url::parse(provider.endpoint.trim().trim_end_matches('#'))
            .map_err(|e| e.to_string())?;
        if !matches!(base.scheme(), "http" | "https") || !supported(provider) {
            return Err("Choose a compatible generation provider in Models & AI".into());
        }
        let minimax = native_minimax(provider);
        let path = if minimax {
            "/v1/".to_string()
        } else {
            let path = models_path(&base, "/v1/models")?;
            path.trim_end_matches("models").to_owned()
        };
        base.set_path(&path);
        base.set_fragment(None);
        base.set_query(None);
        let custom: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&provider.customHeaders).map_err(|e| e.to_string())?;
        let headers = custom
            .into_iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case("content-type"))
            .collect();
        Ok(Self {
            base,
            key,
            headers,
            minimax,
        })
    }

    fn request(&self, path: &str, method: &str) -> Result<HttpRequestData, String> {
        let url = self.base.join(path).map_err(|e| e.to_string())?;
        if url.origin() != self.base.origin() {
            return Err("Invalid generation endpoint origin".into());
        }
        let mut request = request(url, method);
        request.headers = self.headers.clone();
        apply_key(&mut request, &KeyAuthentication::Bearer, &self.key)
            .map_err(|e| e.to_string())?;
        Ok(request)
    }

    fn submission(
        &self,
        model: &MediaModel,
        prompt: &str,
        reference: Option<Media>,
        animated_gif: bool,
    ) -> Result<HttpRequestData, String> {
        if animated_gif {
            if self.minimax || model.kind != MediaKind::Image || !supports_animated_gif(&model.id) {
                return Err("请在「模型与 AI」选择支持 GIF 编辑的 GPT Image 2.6 生图模型。".into());
            }
            if !reference.as_ref().is_some_and(|m| matches!(m.extension, "png" | "jpg" | "webp")) {
                return Err("生成 GIF 需要 PNG、JPEG 或 WebP 参考图。".into());
            }
        }
        let video = model.kind == MediaKind::Video;
        let legacy = self.minimax && model.id.starts_with("image-01");
        let path = match (self.minimax, video, reference.is_some()) {
            (true, true, _) => "/v2/video_generation",
            (_, true, _) => "videos",
            (_, false, _) if legacy => "image_generation",
            (_, false, true) => "images/edits",
            (_, false, false) => "images/generations",
        };
        let mut req = self.request(path, "POST")?;
        let mut body = json!({"model":model.id, "prompt":prompt});
        if self.minimax && video {
            let mut content = vec![json!({"type":"text","text":prompt})];
            if let Some(image) = reference {
                content.push(json!({"type":"image_url","image_url":{"url":image.data_url()},"role":"first_frame"}));
            }
            body = json!({"model":model.id,"content":content,"duration":5,"resolution":"768P"});
        } else if legacy {
            body["response_format"] = json!("base64");
            if let Some(image) = reference {
                body["subject_reference"] =
                    json!([{"type":"character","image_file":image.data_url()}]);
            }
        } else if self.minimax {
            if let Some(image) = reference {
                body["images"] = json!([{"image_url":image.data_url()}]);
            }
        } else if let Some(image) = reference {
            req.formFields = vec![
                ("model".into(), model.id.clone()),
                ("prompt".into(), prompt.into()),
            ];
            if animated_gif {
                req.formFields.extend([
                    ("output_format".into(), "gif".into()),
                    ("size".into(), "512x512".into()),
                    ("frame_count".into(), "9".into()),
                    ("frame_duration_ms".into(), "200".into()),
                ]);
            }
            req.fileParts.push(HttpFilePart {
                fieldName: (if video { "input_reference" } else { "image" }).into(),
                fileName: format!("reference.{}", image.extension),
                contentType: image.mime.into(),
                content: image.bytes,
            });
        }
        if req.fileParts.is_empty() {
            req.headers
                .push(("Content-Type".into(), "application/json".into()));
            req.body = body.to_string().into_bytes();
        }
        Ok(req)
    }

    async fn video(&self, mut result: Value) -> Result<Vec<u8>, String> {
        let field = if self.minimax { "task_id" } else { "id" };
        let id = result[field]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 1024 && !matches!(*id, "." | ".."))
            .ok_or("Missing video task id")?;
        let mut url = self
            .base
            .join(if self.minimax {
                "/v2/query/video_generation/"
            } else {
                "videos/"
            })
            .map_err(|e| e.to_string())?;
        url.path_segments_mut()
            .map_err(|_| "Invalid video endpoint")?
            .pop_if_empty()
            .push(id);
        let mut delay_budget = 720_000;
        for poll in 0..=180 {
            let task = if self.minimax {
                &result["task"]
            } else {
                &result
            };
            match task["status"].as_str() {
                Some("completed" | "succeeded" | "success" | "done") => {
                    if let Some(location) = task["content"]["url"].as_str().or(task["url"].as_str())
                    {
                        return download(location).await;
                    }
                    if self.minimax {
                        return Err("Video task completed without a URL".into());
                    }
                    let content = format!("{}/content", url.path());
                    return self.read_video(&content, "下载视频", &mut delay_budget).await;
                }
                Some("failed" | "cancelled" | "canceled" | "expired") => {
                    return Err(provider_error(task))
                }
                Some(
                    "in_progress" | "pending" | "running" | "queued" | "processing" | "submitted",
                ) => {}
                None if poll == 0 => {}
                _ => return Err("Unrecognized video task status".into()),
            }
            if poll == 180 {
                break;
            }
            wait_for_video(&mut delay_budget, 4_000).await?;
            let body = self.read_video(url.path(), "查询视频进度", &mut delay_budget).await?;
            result = parse_response(&body)?;
        }
        Err(VIDEO_WAIT_EXPIRED.into())
    }

    // Only GETs for an accepted job can wait on a rate limit. Replaying the
    // generation POST could start a second billable job.
    async fn read_video(
        &self,
        path: &str,
        stage: &str,
        budget: &mut u64,
    ) -> Result<Vec<u8>, String> {
        let mut backoff = 5_000;
        loop {
            let response = defaultHttpHost()
                .executeHttpRequest(self.request(path, "GET")?)
                .await
                .map_err(|e| format!("{stage}失败，{e}"))?;
            let now = operit_host_api::TimeUtils::currentTimeMillis();
            match key_outcome(response.statusCode, &response.headers, now) {
                Some(ApiKeyOutcome::RateLimited { retry_after_ms }) => {
                    let delay = retry_after_ms.unwrap_or(0).max(backoff) as u64;
                    wait_for_video(budget, delay).await?;
                    backoff = (backoff * 2).min(60_000);
                }
                _ => return checked_response(response, stage).map(|r| r.body),
            }
        }
    }
}

const VIDEO_WAIT_EXPIRED: &str = "服务商已受理视频，等待进度超过时限。请先核对原任务，避免重复提交。";

async fn wait_for_video(budget: &mut u64, millis: u64) -> Result<(), String> {
    *budget = budget.checked_sub(millis).ok_or(VIDEO_WAIT_EXPIRED)?;
    defaultHostRuntimeTaskSchedulerHost()
        .waitForHostRuntimeDelay(millis)
        .await
        .map_err(|error| error.to_string())
}

fn request(url: Url, method: &str) -> HttpRequestData {
    HttpRequestData {
        url: url.into(),
        method: method.into(),
        headers: Vec::new(),
        body: Vec::new(),
        formFields: Vec::new(),
        fileParts: Vec::new(),
        connectTimeoutSeconds: 20,
        readTimeoutSeconds: 240,
        followRedirects: true,
        ignoreSsl: false,
        proxyHost: String::new(),
        proxyPort: 0,
        tlsProfile: None,
    }
}

fn provider_error(value: &Value) -> String {
    let reason = value["error"]["message"]
        .as_str()
        .or(value["base_resp"]["status_msg"].as_str())
        .unwrap_or("The provider did not produce media");
    reason.chars().take(280).collect()
}

fn checked_response(response: HttpResponseData, stage: &str) -> Result<HttpResponseData, String> {
    match response.statusCode {
        200..=299 => Ok(response),
        code @ (401 | 403) => Err(format!(
            "{stage}失败（HTTP {code}），请检查所选服务商或上游模型的凭据与访问权限。"
        )),
        429 => Err(format!("{stage}被限流（HTTP 429），请稍后再试。")),
        code => Err(format!("{stage}失败（HTTP {code}）。")),
    }
}

async fn send(req: HttpRequestData) -> Result<HttpResponseData, String> {
    let stage = if req.method == "POST" { "提交生成请求" } else { "下载生成结果" };
    let response = defaultHttpHost()
        .executeHttpRequest(req)
        .await
        .map_err(|e| format!("{stage}失败，{e}"))?;
    checked_response(response, stage)
}

async fn fetch_json(req: HttpRequestData) -> Result<Value, String> {
    parse_response(&send(req).await?.body)
}

fn parse_response(body: &[u8]) -> Result<Value, String> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| "Expected a generation JSON response")?;
    if value["base_resp"]["status_code"]
        .as_i64()
        .is_some_and(|code| code != 0)
        || value["error"].is_object()
    {
        return Err(provider_error(&value));
    }
    Ok(value)
}

async fn download(location: &str) -> Result<Vec<u8>, String> {
    // Signed media links are separate origins. Never forward the provider credentials.
    let url = Url::parse(location).map_err(|_| "Invalid generated media URL")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Invalid generated media URL".into());
    }
    Ok(send(request(url, "GET")).await?.body)
}

pub async fn generate(
    provider: &ProviderProfile,
    key: String,
    model: &MediaModel,
    prompt: &str,
    reference: Option<Media>,
) -> Result<Media, String> {
    generate_output(provider, key, model, prompt, reference, false).await
}

pub async fn generate_avatar_gif(
    provider: &ProviderProfile,
    key: String,
    model: &MediaModel,
    prompt: &str,
    reference: Media,
) -> Result<Media, String> {
    generate_output(provider, key, model, prompt, Some(reference), true).await
}

async fn generate_output(
    provider: &ProviderProfile,
    key: String,
    model: &MediaModel,
    prompt: &str,
    reference: Option<Media>,
    animated_gif: bool,
) -> Result<Media, String> {
    let prompt = prompt.trim();
    if prompt.is_empty() || prompt.len() > 32 * 1024 {
        return Err("Invalid media prompt".into());
    }
    if reference
        .as_ref()
        .is_some_and(|file| !file.mime.starts_with("image/"))
    {
        return Err("Choose an image as the reference frame".into());
    }
    let session = Session::new(provider, key)?;
    let request = session.submission(model, prompt, reference, animated_gif)?;
    let result = fetch_json(request).await?;
    let bytes = match model.kind {
        MediaKind::Video => session.video(result).await?,
        MediaKind::Image => {
            let data = &result["data"];
            if let Some(encoded) = data[0]["b64_json"]
                .as_str()
                .or(data["image_base64"][0].as_str())
            {
                STANDARD
                    .decode(encoded)
                    .map_err(|_| "Invalid base64 image")?
            } else if let Some(url) = data[0]["url"].as_str().or(data["image_urls"][0].as_str()) {
                download(url).await?
            } else {
                return Err(provider_error(&result));
            }
        }
    };
    let media = Media::parse(bytes)?;
    if animated_gif && media.extension != "gif" {
        return Err("服务商没有返回 GIF 动图，请检查图像编辑接口是否支持 GIF 输出。".into());
    }
    if (model.kind == MediaKind::Video) != media.mime.starts_with("video/") {
        return Err("Generated media type does not match the requested kind".into());
    }
    Ok(media)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_gif_is_one_reference_edit_and_never_changes_plain_image_requests() {
        let session = Session {
            base: Url::parse("https://example.invalid/v1/").unwrap(),
            headers: vec![],
            key: "fixture".into(),
            minimax: false,
        };
        let mut model = MediaModel { id: "relay/gpt-image-2.6-sunburst".into(), kind: MediaKind::Image };
        let picture = || Media::parse(b"\x89PNG\r\n\x1a\nreference".to_vec()).unwrap();
        let req = session.submission(&model, "tilt", Some(picture()), true).unwrap();
        assert_eq!(req.url, "https://example.invalid/v1/images/edits");
        assert_eq!(req.fileParts[0].content, picture().bytes);
        assert_eq!(req.fileParts[0].fieldName, "image");
        for (key, value) in [("output_format","gif"),("frame_count","9"),("frame_duration_ms","200"),("size","512x512")] {
            assert!(req.formFields.contains(&(key.into(), value.into())));
        }
        let still = session.submission(&model, "tilt", Some(picture()), false).unwrap();
        assert_eq!(still.formFields.len(), 2);
        assert!(session.submission(&model, "tilt", None, true).is_err());
        model.id = "gpt-image-2".into();
        assert!(session.submission(&model, "tilt", Some(picture()), true).is_err());
        assert_eq!(media_family("proxy/image-2.6", &Value::Null), Some(MediaKind::Image));
        assert!(supports_animated_gif("gpt-image-2.6-flare"));
        assert!(!supports_animated_gif("gpt-image-2.60"));
    }

    #[test]
    fn split_output_only_models_without_hiding_vision_chat() {
        assert_eq!(
            media_family("relay/MiniMax-H3-Image-Highspeed", &Value::Null),
            Some(MediaKind::Image)
        );
        assert_eq!(
            media_family("relay/MiniMax-H3-Lite", &Value::Null),
            Some(MediaKind::Video)
        );
        assert_eq!(
            media_family("opaque", &json!({"kind":"video"})),
            Some(MediaKind::Video)
        );
        assert_eq!(
            media_family(
                "alias",
                &json!({"architecture":{"output_modalities":["image"]}})
            ),
            Some(MediaKind::Image)
        );
        assert_eq!(
            media_family(
                "vision",
                &json!({"modalities":{"input":["video","image"],"output":["text"]}})
            ),
            None
        );
        assert_eq!(
            media_family("mix", &json!({"output_modalities":["text","image"]})),
            None
        );
    }
}
