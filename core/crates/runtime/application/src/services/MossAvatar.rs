//! Node-local avatar slots. A preview is inert until the editor confirms its exact asset id.
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_host_api::RuntimeStorageLayout::{RUNTIME_MOSS_DIR_PATH, RUNTIME_SYNC_DIR_PATH};
use operit_providers::chat::llmprovider::MediaGeneration::{self, Media, MediaKind};
use operit_store::repository::ChatHistoryManager::{ChatHistoryManager, MOSS_CHAT_ID};
use operit_store::ChatOutputStore::ChatOutputStore;
use operit_store::FileSyncPolicy::{readLimited, validateRelative, FileSyncPolicy};
use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore, Preferences};
use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
use operit_tools::tools::MediaGenerationTool::{valid_path, GenerationRequest, PREVIEW, VIDEO};
use operit_vfs::VfsPath;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use operit_tools::runtime_support::ToolRuntimeSupport;
use std::sync::Arc;

#[path = "MossAvatarMotion.rs"]
mod motion;
pub(crate) use motion::MotionJobs;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const SLOTS: [&str; 5] = ["portrait", "idle", "greeting", "thinking", "complete"];

fn preset(slot: &str) -> Result<&'static str, String> {
    match slot {
        "portrait" => {
            Ok("Clean square avatar portrait, centered head and shoulders, clear silhouette.")
        }
        "idle" => {
            Ok("Quiet breathing, one natural blink, slight hair movement, relaxed expression.")
        }
        "greeting" => Ok(
            "Meet the viewer's gaze, smile and give a small friendly wave, then lower the hand.",
        ),
        "thinking" => {
            Ok("Glance slightly upward and gently tilt the head as if considering an idea.")
        }
        "complete" => Ok("One short confident nod and a warm smile, then relax."),
        _ => Err("Unknown MOSS avatar action".into()),
    }
}

fn prompt(slot: &str, extra: &str) -> Result<String, String> {
    let motion = if slot == "portrait" {
        ""
    } else {
        " Locked camera, subtle motion, seamless loop. End in the starting pose."
    };
    Ok(format!(
        "Preserve the reference identity, colors, outfit, framing and background. \
        Keep the face inside the central circular crop. No text or overlays. {}{motion} {}",
        preset(slot)?,
        extra.trim()
    ))
}

fn store(models: &ModelConfigManager) -> CoreNodeStateStore {
    CoreNodeStateStore::newWithStorage(
        models.storageHost(),
        format!("{RUNTIME_MOSS_DIR_PATH}/avatar/state.json"),
    )
}

fn path(asset: &str) -> Result<String, String> {
    if !valid_path(&format!("/operitapp/outputs/avatar/{asset}")) {
        return Err("Invalid avatar media id".into());
    }
    Ok(format!("{RUNTIME_MOSS_DIR_PATH}/avatar/{asset}"))
}

fn status(models: &ModelConfigManager) -> Result<Value, String> {
    let state = store(models).data().map_err(|e| e.to_string())?;
    let enabled = super::MossExtensions::modules(models.storage.as_ref())?.avatar;
    let mut result = json!({"active":{},"pending":{},"enabled":enabled});
    for slot in SLOTS {
        for group in ["active", "pending"] {
            if let Some(asset) = state.get(&stringPreferencesKey(&format!("{group}.{slot}"))) {
                result[group][slot] = asset.clone();
            }
        }
    }
    Ok(result)
}

pub(crate) fn read(models: &ModelConfigManager, asset: &str) -> Result<Media, String> {
    let state = status(models)?;
    if !SLOTS
        .iter()
        .any(|slot| state["active"][*slot] == asset || state["pending"][*slot] == asset)
    {
        return Err("This avatar preview has expired".into());
    }
    Media::parse(readLimited(
        models.storage.as_ref(),
        &path(asset)?,
        MAX_BYTES,
    )?)
}

fn filename(media: &Media) -> String {
    format!("generated-{}.{}", Uuid::new_v4().simple(), media.extension)
}

/// The pack picker can stay open while another window prepares a preview.
/// Check the slot in the same store edit that installs the new pending ID.
fn set_pending(
    prefs: &mut Preferences,
    slot: &str,
    asset: &str,
    only_empty: bool,
) -> Result<Option<Value>, String> {
    let key = stringPreferencesKey(&format!("pending.{slot}"));
    let previous = prefs.get(&key).cloned();
    if only_empty && previous.is_some() {
        return Err(format!("A preview is already pending for {slot}. Review it first."));
    }
    prefs.set(&key, asset);
    Ok(previous)
}

fn stage(
    models: &ModelConfigManager,
    slot: &str,
    asset: &str,
    media: &Media,
    only_empty: bool,
    expected: Option<&motion::Snapshot>,
) -> Result<(), String> {
    preset(slot)?;
    let file = path(asset)?;
    models
        .storage
        .writeBytes(&file, &media.bytes)
        .map_err(|e| e.to_string())?;
    let old = store(models)
        .edit_result(|prefs| {
            if let Some(snapshot) = expected {
                snapshot.verify(prefs, slot)?;
            }
            set_pending(prefs, slot, asset, only_empty)
        })
        .map_err(|e| e.to_string())
        .and_then(|result| result);
    match old {
        Ok(previous) => discard_asset(models, previous),
        Err(error) => {
            let _ = models.storage.delete(&file, false);
            return Err(error);
        }
    }
    Ok(())
}

fn discard_asset(models: &ModelConfigManager, asset: Option<Value>) {
    if let Some(Value::String(id)) = asset {
        if let Ok(file) = path(&id) {
            if let Err(e) = models.storage.delete(&file, false) {
                operit_util::AppLogger::AppLogger::w("MossAvatar", &e.to_string());
            }
        }
    }
}

pub(crate) fn import(
    models: &ModelConfigManager,
    slot: &str,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    let media = Media::parse(bytes)?;
    let (slot, only_empty) = match slot.strip_prefix("pack/") {
        Some(name) => (name, true),
        None => (slot, false),
    };
    stage(models, slot, &filename(&media), &media, only_empty, None)?;
    status(models)
}

fn confirm(
    models: &ModelConfigManager,
    slot: &str,
    asset: &str,
    action: &str,
) -> Result<(), String> {
    let active = stringPreferencesKey(&format!("active.{slot}"));
    let pending = stringPreferencesKey(&format!("pending.{slot}"));
    let key = if action == "remove" {
        &active
    } else {
        &pending
    };
    let file = path(asset)?;
    if action == "apply" && !models.storage.exists(&file).map_err(|e| e.to_string())? {
        return Err("The preview is no longer available".into());
    }
    let old = store(models)
        .edit_result(|prefs| {
            if prefs.get(key).and_then(Value::as_str) != Some(asset) {
                return None;
            }
            let replaced = if action == "apply" {
                let old = prefs.get(&active).cloned();
                prefs.set(&active, asset);
                old
            } else {
                prefs.get(key).cloned()
            };
            prefs.remove(key);
            Some(replaced)
        })
        .map_err(|e| e.to_string())?
        .ok_or("Preview changed. Open the latest preview before applying.")?;
    discard_asset(models, old);
    Ok(())
}

async fn generate(
    models: &ModelConfigManager,
    kind: MediaKind,
    prompt: &str,
    reference: Option<Media>,
) -> Result<Media, String> {
    let (provider, model, key) = models.reserve_generation(kind).map_err(|e| e.to_string())?;
    MediaGeneration::generate(&provider, key, &model, prompt, reference).await
}

pub(crate) async fn edit(
    models: ModelConfigManager,
    command: Value,
    runtime: Arc<dyn ToolRuntimeSupport>,
    jobs: MotionJobs,
) -> Result<Value, String> {
    let action = command["kind"].as_str().ok_or("Missing avatar operation")?;
    if action == "status" {
        return jobs.status(&models).await;
    }
    if action == "cancelMotion" {
        jobs.cancel(command["job"].as_str().ok_or("Missing motion job")?).await?;
        return jobs.status(&models).await;
    }
    let slot = command["slot"].as_str().ok_or("Missing avatar slot")?;
    if action == "animate" {
        let id = command["reference"].as_str().ok_or("请选择参考图")?;
        let source = read(&models, id)?;
        let plan = motion::Request::new(
            slot, command["format"].as_str().ok_or("请选择 GIF 或视频")?,
            command["prompt"].as_str().unwrap_or_default(), source, Some(id),
        )?;
        jobs.begin(models.clone(), runtime, plan, false).await?;
        return jobs.status(&models).await;
    }
    preset(slot)?;
    match action {
        "apply" | "discard" | "remove" => {
            let asset = command["asset"].as_str().ok_or("Missing preview id")?;
            confirm(&models, slot, asset, action)?;
        }
        "generate" => {
            let reference = command["reference"]
                .as_str()
                .map(|id| read(&models, id))
                .transpose()?;
            if slot != "portrait" && reference.is_none() {
                return Err("Select a reference portrait before generating motion".into());
            }
            let kind = if slot == "portrait" {
                MediaKind::Image
            } else {
                MediaKind::Video
            };
            let text = prompt(slot, command["prompt"].as_str().unwrap_or_default())?;
            let media = generate(&models, kind, &text, reference).await?;
            stage(&models, slot, &filename(&media), &media, false, None)?;
        }
        _ => return Err("Unknown avatar operation".into()),
    }
    status(&models)
}

/// Accept only an attachment owned by this conversation or a prior generated output.
fn reference_media(
    models: &ModelConfigManager,
    history: &ChatHistoryManager,
    chat: &str,
    directory: &str,
    raw: &str,
) -> Result<Media, String> {
    if chat == MOSS_CHAT_ID && raw == "avatar" {
        let state = status(models)?;
        let id = state["active"]["portrait"]
            .as_str()
            .ok_or("No confirmed reference portrait")?;
        return read(models, id);
    }
    let node =
        operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(models.storageHost())
            .identity()?
            .nodeId;
    let raw = VfsPath::localPath(raw, Some(&node)).ok_or("Reference belongs to another device")?;
    let base = history
        .fileDirectoryForChat(chat)
        .map_err(|e| e.to_string())?;
    let path = if raw.starts_with('/') {
        raw.to_owned()
    } else {
        let relative = raw.strip_prefix("./").unwrap_or(raw);
        validateRelative(relative)?;
        VfsPath::joinVfsPath(
            if relative.starts_with("generated-") {
                directory
            } else {
                &base
            },
            relative,
        )?
    };
    let output = path
        .strip_prefix(directory)
        .and_then(|s| s.strip_prefix('/'))
        .is_some()
        && valid_path(&path);
    if !output {
        let (parent, name) = path.rsplit_once('/').ok_or("Missing attachment filename")?;
        let (root, id) = parent.rsplit_once('/').ok_or("Missing attachment id")?;
        if !(root == format!("{base}/.operit/attachments")
            || root == format!("{directory}/.operit/attachments"))
            || !Uuid::parse_str(id).is_ok_and(|uuid| uuid.simple().to_string() == id)
            || !operit_host_api::PortableFilePath::isPortableFileName(name)
            || name.ends_with(".operit-ref.json")
        {
            return Err("Use an image or video uploaded in this conversation".into());
        }
    }
    let storage =
        VfsPath::managedStoragePath(&path).ok_or("Reference must be a local chat file")?;
    Media::parse(readLimited(models.storage.as_ref(), &storage, MAX_BYTES)?)
}

pub(super) async fn chat_media(
    models: ModelConfigManager,
    history: &ChatHistoryManager,
    request: GenerationRequest,
    runtime: Arc<dyn ToolRuntimeSupport>,
    jobs: &MotionJobs,
) -> Result<Value, String> {
    let directory = history
        .ensureOutputDirectory(&request.chat)
        .map_err(|e| e.to_string())?;
    let root = ChatOutputStore::storagePath(&directory)?;
    if let Some(format) = request.animation.as_deref() {
        if request.chat != MOSS_CHAT_ID || request.tool != PREVIEW {
            return Err("请在 MOSS 对话中生成形象动作。".into());
        }
        let raw = request.reference.as_deref().ok_or("请提供参考图。")?;
        let portrait = if raw == "avatar" {
            Some(status(&models)?["active"]["portrait"].as_str().ok_or("请先确认形象。")?.to_owned())
        } else {
            None
        };
        let source = match &portrait {
            Some(id) => read(&models, id)?,
            None => reference_media(&models, history, &request.chat, &directory, raw)?,
        };
        let plan = motion::Request::new(
            request.slot.as_deref().ok_or("请选择动作。")?, format, &request.prompt, source, portrait.as_deref(),
        )?;
        let id = jobs.begin(models, runtime, plan, true).await?;
        return Ok(json!({"job":id, "status":"accepted", "format":format,
            "message":"形象动作已开始制作。点 MOSS 头像查看进度和预览，确认后应用。请勿重复提交。"}));
    }
    if let Some(slot) = request.slot.as_deref() {
        preset(slot)?;
    }
    let reference = request
        .reference
        .as_deref()
        .map(|raw| reference_media(&models, history, &request.chat, &directory, raw))
        .transpose()?;
    let media = if request.tool == PREVIEW {
        reference.ok_or("Choose an attachment to preview")?
    } else {
        let kind = if request.tool == VIDEO {
            MediaKind::Video
        } else {
            MediaKind::Image
        };
        let text = match request.slot.as_deref() {
            Some(slot) => {
                if slot != "portrait" && reference.is_none() {
                    return Err("A motion preview needs a reference image".into());
                }
                prompt(slot, &request.prompt)?
            }
            None => request.prompt,
        };
        generate(&models, kind, &text, reference).await?
    };
    let name = filename(&media);
    let output = format!("{directory}/{name}");
    if !valid_path(&output) {
        return Err("Invalid chat media output".into());
    }
    ChatOutputStore::new(models.storageHost()).prepareDirectory(&directory)?;
    let target = format!("{root}/{name}");
    let sync = FileSyncPolicy::load(models.storage.as_ref(), &root)?;
    let local_only = media.bytes.len() as u64 > sync.maxFileBytes.min(sync.maxTotalBytes)
        || !sync.includes(models.storage.as_ref(), &root, &target, false)?;
    RuntimeFileSyncStore::new(models.storageHost(), RUNTIME_SYNC_DIR_PATH)
        .writeBytes(&target, &media.bytes).await?;
    if let Some(slot) = &request.slot {
        stage(&models, slot, &name, &media, false, None)?;
    }
    let mut result =
        json!({"media":output, "avatarPreview":request.slot, "publishedWithAnswer":true});
    if local_only && request.chat == MOSS_CHAT_ID {
        // Preserve a verified local display reference without increasing the sync budget.
        result["localVersion"] = json!(format!("{:x}", Sha256::digest(&media.bytes)));
        result["localBytes"] = json!(media.bytes.len());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_import_keeps_concurrent_previews_and_active_media() {
        let mut state = Preferences::default();
        let active = stringPreferencesKey("active.idle");
        let pending = stringPreferencesKey("pending.idle");
        state.set(&active, "displayed");
        assert_eq!(set_pending(&mut state, "idle", "first", true).unwrap(), None);
        assert!(set_pending(&mut state, "idle", "second", true).is_err());
        assert_eq!(state.get(&pending), Some(&json!("first")));
        assert_eq!(state.get(&active), Some(&json!("displayed")));
        assert_eq!(set_pending(&mut state, "idle", "editor", false).unwrap(), Some(json!("first")));
        assert_eq!(state.get(&pending), Some(&json!("editor")));
    }

    #[test]
    fn actions_have_distinct_prompts_and_never_accept_paths() {
        let prompts: std::collections::HashSet<_> =
            SLOTS.iter().map(|s| prompt(s, "").unwrap()).collect();
        assert_eq!(prompts.len(), SLOTS.len());
        assert!(preset("../idle").is_err());
        assert!(path("../generated-fake.mp4").is_err());
        assert!(path("generated-12.mp4").is_err());
    }
}
