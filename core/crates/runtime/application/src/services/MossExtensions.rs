//! Per-identity MOSS capabilities. Device package activation and Space membership
//! stay with their existing owners. Only local settings can create a binding.
use super::{MossExtensionTools as tools, MossNodeSettings};
use operit_host_api::{RuntimeStorageHost, TimeUtils::currentTimeMillis};
use operit_store::{
    repository::ChatHistoryManager::{ChatHistoryManager, MOSS_CHAT_ID},
    CoreNodeIdentityStore::CoreNodeIdentityStore,
    NetworkControlStore::NetworkControlStore,
};
use operit_tools::{
    runtime_support::{RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus},
    tools::AIToolHandler::AIToolHandler,
    ToolExecutionManager::{ToolEffect, ToolExecutionManager},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc};

#[path = "MossExtensionCatalog.rs"]
pub(super) mod catalog;
#[path = "MossLibraries.rs"]
mod libraries;
#[path = "MossExtensionQueries.rs"]
mod queries;
#[path = "MossExtensionExplain.rs"]
mod explain;
#[path = "MossLearningPolicy.rs"]
mod learning;
pub(super) use learning::Session as LearningSession;
#[path = "MossTimeContext.rs"]
mod time;
use catalog::{Binding, Connector, CONNECTORS};
pub(super) use queries::{is_extension_request, query, receive};
pub(super) use time::enrich;

const PATH: &str = "runtime/moss/extensions.json";
const CHANGED: &str = "扩展或设备已变更，请刷新后重试。";
static EDIT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
type Storage = Arc<dyn RuntimeStorageHost>;

macro_rules! modules {
    ($(($id:ident,$active:literal,$zh:literal,$en:literal,$detail:literal,$description:literal)),+ $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub(crate) struct Modules {
            $(pub(crate) $id: bool,)+
            pub(crate) native_memory_since: i64,
            pub(crate) time_anchor_since: i64,
            learning: learning::Policy,
        }
        impl Default for Modules {
            fn default() -> Self { Self { $($id: $active,)+ native_memory_since: 0, time_anchor_since: 0, learning: learning::Policy::default() } }
        }
        impl Modules {
            fn set(&mut self, id: &str, enabled: bool, now: i64) -> Result<(),String> {
                let before = self.learning_session();
                if id == "time_anchor" && enabled && !self.time_anchor {
                    self.time_anchor_since = now;
                }
                if id == "native_memory" && enabled && !self.native_memory {
                    self.native_memory_since = now;
                }
                match id {
                    $(stringify!($id) => self.$id = enabled,)+
                    _ => return Err("未知的 MOSS 扩展。".into()),
                }
                self.update_boundaries(before, now)
            }
            fn list(&self) -> Vec<Value> {
                vec![$(json!({"id":stringify!($id), "enabled":self.$id, "title":$zh,
                    "titleEn":$en,"description":$detail,"descriptionEn":$description}),)+]
            }
        }
    };
}

modules!(
    (native_memory,true,"个人记忆","Personal memory",
        "使用个人笔记。关闭后暂停个人学习及跟随此开关的项目学习，保留身份、相处方式和已有记录。",
        "Use personal notes. Disabling pauses personal and linked project learning without deleting records."),
    (episodes,true,"情景回忆","Episodes",
        "从用户原话找回相关经历，明确回顾时可以跨越摘要检索。仅用于 MOSS 主对话。","Recall original user messages, including older history when requested, only in the foreground."),
    (projects,true,"项目与经验","Projects and practice",
        "查找已保存的项目、经验与技能。可与个人记忆分开使用。","Recall projects, lessons and skills independently of personal notes."),
    (interests,true,"长期关注","Long-term interests",
        "根据你的明确要求记住暂缓理由、复核条件和新证据。仅保存在本机，不自动监控或推送。",
        "Track explicit decisions and compare new evidence on this device. No automatic monitoring or messages."),
    (time_anchor,true,"时间感","Time awareness",
        "根据相邻发言的真实时间识别间隔与跨日。只读取时间，不定时唤醒模型。",
        "Notice real gaps between messages, without starting a timer or another model request."),
    (initiative,false,"重逢时的关心","On your return",
        "久别后在你开口时给出一次自然回顾的建议。不会在离线时发送消息。",
        "Offer a gentle catch-up when you return after a long break. No offline notifications."),
    (avatar,true,"形象与动作","Avatar and motion",
        "展示自定义形象。可将 Ghost Vessel 预设中的视频添加为待确认动作。",
        "Display custom artwork and preview video clips from Ghost Vessel presets."),
    (media,true,"对话创作","Media creation",
        "允许 MOSS 通过已配置的工具生成图片、视频和形象预览。手动编辑与普通聊天独立。",
        "Allow configured image, video and avatar preview tools in MOSS chat. Manual editing is separate."),
    (browser,true,"浏览器操作","Browser control",
        "允许本机 MOSS 发起网页操作。关闭后不再发起新操作，保留原有窗口。",
        "Let MOSS initiate browser actions here. Disabling this leaves existing windows open."),
    (codex,true,"设备 Agent","Device agents",
        "允许查询 Codex 历史和发起窗口连接。关闭后不再接受新请求，已连接窗口请单独断开。",
        "Allow new Codex history queries and window connections. Disconnect active windows separately."),
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    revision: String,
    modules: Modules,
    visual: String,
    bindings: BTreeMap<String, Binding>,
    #[serde(default)]
    libraries: libraries::Libraries,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            revision: "initial".into(),
            modules: Modules::default(),
            visual: "constellation".into(),
            bindings: BTreeMap::new(),
            libraries: libraries::Libraries::default(),
        }
    }
}

fn read(storage: &dyn RuntimeStorageHost) -> Result<Settings, String> {
    if !storage.exists(PATH).map_err(|e| e.to_string())? {
        return Ok(Settings::default());
    }
    let bytes = storage.readBytes(PATH).map_err(|e| e.to_string())?;
    let data: Settings = serde_json::from_slice(&bytes).map_err(|_| "MOSS 扩展设置格式无效。")?;
    if data.revision.is_empty() || !valid_visual(&data.visual) {
        return Err(CHANGED.into());
    }
    Ok(data)
}

pub(super) fn modules(storage: &dyn RuntimeStorageHost) -> Result<Modules, String> {
    Ok(read(storage)?.modules)
}

impl Modules {
    pub(super) fn disabled_tools(&self) -> Vec<&'static str> {
        let mut disabled = Vec::new();
        if !self.media {
            disabled.extend(operit_tools::tools::MediaGenerationTool::NAMES);
        }
        if !self.browser {
            disabled.push(operit_tools::tools::MossBrowserTool::MOSS_BROWSER_TOOL_NAME);
        }
        disabled
    }

    pub(super) fn check_codex(&self) -> Result<(), String> {
        if !self.codex {
            return Err("请在该设备的 MOSS 扩展中开启设备 Agent。".into());
        }
        Ok(())
    }
}

pub(super) fn visual(storage: &dyn RuntimeStorageHost) -> Result<String, String> {
    Ok(read(storage)?.visual)
}

pub(super) fn advertised(storage: &dyn RuntimeStorageHost) -> Result<Vec<String>, String> {
    let data = read(storage)?;
    Ok(CONNECTORS
        .iter()
        .filter(|s| data.bindings.get(s.id).is_some_and(|b| b.enabled))
        .map(Connector::hint)
        .chain(data.libraries.hints())
        .collect())
}

fn valid_visual(style: &str) -> bool {
    matches!(style, "constellation" | "golden_tree" | "plain")
        || style.strip_prefix("toolpkg:").is_some_and(|id| {
            id.len() <= 512
                && serde_json::from_str::<[String; 2]>(id).is_ok_and(|parts| {
                    parts
                        .iter()
                        .all(|part| !part.trim().is_empty() && !part.chars().any(char::is_control))
                })
        })
}

async fn update(
    storage: &dyn RuntimeStorageHost,
    expected: Option<&str>,
    edit: impl FnOnce(&mut Settings) -> Result<(), String>,
) -> Result<Settings, String> {
    let _guard = EDIT.lock().await;
    let previous = read(storage)?;
    if expected.is_some_and(|rev| rev != previous.revision) {
        return Err(CHANGED.into());
    }
    let mut data = previous.clone();
    edit(&mut data)?;
    if previous == data {
        return Ok(data);
    }
    data.revision = uuid::Uuid::new_v4().to_string();
    storage
        .writeBytesAtomically(PATH, &serde_json::to_vec(&data).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if read(storage)? != data {
        return Err(CHANGED.into());
    }
    Ok(data)
}

fn host(handler: &AIToolHandler) -> Result<Storage, String> {
    handler
        .getContext()
        .runtimeStorageHost
        .ok_or_else(|| "缺少本机扩展存储。".into())
}

fn routes(
    handler: &AIToolHandler,
    storage: &Storage,
    local: &str,
) -> Result<RuntimeCoreNodeRouteState, String> {
    let state = handler.runtimeSupport().moss_extension_routes()?;
    if state.currentNodeId != local
        || CoreNodeIdentityStore::new(storage.clone())
            .identity()?
            .nodeId
            != local
    {
        return Err(CHANGED.into());
    }
    Ok(state)
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Command {
    Inspect,
    Explain { id: String },
    SetLearning {
        source: String,
        mode: learning::Mode,
        expected_revision: String,
    },
    SetModule {
        id: String,
        enabled: bool,
        expected_revision: String,
    },
    SetLibraryGroup {
        id: String,
        libraries: Vec<String>,
        expected_revision: String,
    },
    SearchLibraries {
        libraries: Vec<String>,
        input: String,
        expected_revision: String,
    },
    SetConnector {
        id: String,
        enabled: bool,
        target: String,
        server: String,
        expected_revision: String,
    },
    SetVisual {
        visual: String,
        previous: String,
    },
    Probe {
        id: String,
        expected_revision: String,
    },
    Run {
        id: String,
        input: String,
        expected_revision: String,
    },
}

pub(super) async fn panel(
    handler: &AIToolHandler,
    local: &str,
    mut input: Value,
) -> Result<Value, String> {
    if input["nodeId"] != local || input.to_string().len() > 4096 {
        return Err(CHANGED.into());
    }
    let map = input.as_object_mut().ok_or(CHANGED)?;
    map.remove("kind");
    map.remove("nodeId");
    let command: Command = serde_json::from_value(input).map_err(|_| "请核对扩展选项。")?;
    let storage = host(handler)?;
    if CoreNodeIdentityStore::new(storage.clone())
        .identity()?
        .nodeId
        != local
    {
        return Err(CHANGED.into());
    }
    if let Command::SetVisual { visual, previous } = &command {
        if !valid_visual(visual) {
            return Err("无法识别这个记忆视图。".into());
        }
        update(storage.as_ref(), None, |data| {
            if &data.visual != previous {
                return Err(CHANGED.into());
            }
            data.visual.clone_from(visual);
            Ok(())
        })
        .await?;
        return Ok(json!({"visual":visual}));
    }
    let state = routes(handler, &storage, local)?;
    let servers = tools::servers(handler)?;
    let data = match command {
        Command::Inspect => read(storage.as_ref())?,
        Command::Explain { id } => return explain::explain(handler, &storage, &state, &id),
        Command::SetLearning { source, mode, expected_revision } => {
            update(storage.as_ref(), Some(&expected_revision), |data| {
                data.modules.set_learning(&source, mode, currentTimeMillis())
            }).await?
        }
        Command::SetModule {
            id,
            enabled,
            expected_revision,
        } => {
            update(storage.as_ref(), Some(&expected_revision), |data| {
                data.modules.set(&id, enabled, currentTimeMillis())
            })
            .await?
        }
        Command::SetLibraryGroup { id, libraries, expected_revision } => {
            update(storage.as_ref(), Some(&expected_revision), |data| {
                data.libraries.set_group(&id, &libraries)
            }).await?
        }
        Command::SearchLibraries { libraries, input, expected_revision } => {
            let data = read(storage.as_ref())?;
            if data.revision != expected_revision { return Err(CHANGED.into()); }
            return libraries::search(handler, local, &libraries, input, &data, None).await;
        }
        Command::SetConnector {
            id,
            enabled,
            target,
            server,
            expected_revision,
        } => {
            libraries::spec(&id)?;
            if enabled && target != "auto" {
                let node = state.nodes.iter().find(|n| n.nodeId == target)
                    .ok_or("目标设备已离开当前设备空间，请重新选择。")?;
                if node.nodeId != local && !node.canExecute {
                    return Err("目标设备在当前 Space 中没有执行能力。".into());
                }
            }
            if enabled && !server.is_empty() && !servers.contains(&server) {
                return Err("本机未配置这个 MCP 服务。".into());
            }
            update(storage.as_ref(), Some(&expected_revision), |data| {
                if let Some(alias) = id.strip_prefix("library:") {
                    return data.libraries.set(alias, server, target, enabled);
                }
                data.bindings.insert(
                    id,
                    Binding {
                        enabled,
                        target,
                        server,
                    },
                );
                Ok(())
            })
            .await?
        }
        Command::Probe {
            id,
            expected_revision,
        } => return queries::dispatch(handler, local, &id, None, &expected_revision).await,
        Command::Run {
            id,
            input,
            expected_revision,
        } => return queries::dispatch(handler, local, &id, Some(input), &expected_revision).await,
        Command::SetVisual { .. } => unreachable!(),
    };
    let devices: Vec<_> = state
        .nodes
        .iter()
        .filter(|node| node.nodeId == local || node.canExecute)
        .map(|node| {
            json!({
                "nodeId":node.nodeId,"name":node.displayName,"platform":node.platform,
                "online":node.reachable,"local":node.nodeId==local
            })
        })
        .collect();
    let connectors: Vec<_> = CONNECTORS
        .iter()
        .map(|spec| spec.view(data.bindings.get(spec.id)))
        .collect();
    let master = super::MossMemoryService::learning_enabled(storage.clone())?;
    Ok(
        json!({"nodeId":local,"revision":data.revision,"modules":data.modules.list(),
        "learning":data.modules.learning_summary(master),
        "libraries":data.libraries.view(),
        "connectors":connectors,"devices":devices,"servers":servers}),
    )
}

#[cfg(test)]
#[path = "MossExtensionsTests.rs"]
mod tests;
