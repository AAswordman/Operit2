//! Each execution device controls its own model, concurrency and restrictions.
//! These settings never grant access to a tool or change ambient permissions.
use super::*;
use operit_tools::runtime_support::MOSS_CHECKPOINT_TOOL_NAME;
use std::collections::BTreeSet;

pub(super) const MAX_WORKERS: usize = 10;
const POLICY_FILE: &str = "runtime/moss/execution-policy.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Model {
    pub(crate) provider_id: String,
    pub(crate) model_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Policy {
    revision: String,
    pub(super) max_concurrent: usize,
    max_steps: usize,
    model: Option<Model>,
    allowed_tools: Option<BTreeSet<String>>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            revision: "initial".into(), max_concurrent: 3, max_steps: 40,
            model: None, allowed_tools: None,
        }
    }
}

impl Policy {
    fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_WORKERS).contains(&self.max_concurrent) || !(1..=128).contains(&self.max_steps) {
            return Err("每台设备可并行 1 至 10 个任务，每次执行可调用工具 1 至 128 次。".into());
        }
        if self.revision.is_empty() || self.revision.len() > 100 { return Err("缺少有效的策略版本。".into()); }
        if let Some(model) = &self.model { model.validate()?; }
        if let Some(tools) = &self.allowed_tools {
            if tools.len() > 1024 || tools.iter().any(|s| s.is_empty() || s.len() > 256 || s.trim() != s) {
                return Err("工具列表无效，请重新选择。".into());
            }
        }
        Ok(())
    }

    pub(super) fn read(storage: &dyn RuntimeStorageHost) -> Result<Self, String> {
        if !storage.exists(POLICY_FILE).map_err(|e| e.to_string())? {
            return Ok(Self::default());
        }
        let bytes = storage.readBytes(POLICY_FILE).map_err(|e| e.to_string())?;
        let policy: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        policy.validate()?;
        Ok(policy)
    }

    pub(super) fn configure(&self, route: &TaskRoute, options: &mut SendMessageOptions) -> Result<(), String> {
        route.validate()?;
        if let Some(model) = route.model.as_ref().or(self.model.as_ref()) {
            options.chatProviderIdOverride = Some(model.provider_id.clone());
            options.chatModelIdOverride = Some(model.model_id.clone());
        }
        Ok(())
    }

    pub(super) fn limit(&self, route: &TaskRoute) -> usize {
        route.max_steps.map_or(self.max_steps, |requested| requested.min(self.max_steps))
    }

    pub(super) fn permits(&self, name: &str) -> bool {
        name == MOSS_CHECKPOINT_TOOL_NAME ||
            self.allowed_tools.as_ref().is_none_or(|allowed| allowed.contains(name))
    }
}

impl Model {
    pub(crate) fn validate(&self) -> Result<(), String> {
        for id in [&self.provider_id, &self.model_id] {
            if id.trim().is_empty() || id.trim() != id || id.len() > 512 || id.chars().any(char::is_control) {
                return Err("模型必须同时提供目标设备上的服务商和模型标识。".into());
            }
        }
        Ok(())
    }
}

impl TaskRoute {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if !(-1..=1).contains(&self.priority) || self.max_steps.is_some_and(|n| !(1..=128).contains(&n)) {
            return Err("任务优先级应为 -1、0 或 1，工具步数应为 1 至 128。".into());
        }
        if let Some(model) = &self.model { model.validate()?; }
        if let Some(needs) = &self.terminal {
            if self.capability.as_deref() != Some("terminal") {
                return Err("终端依赖只能用于 terminal 类型的任务。".into());
            }
            needs.validate()?;
        }
        if let Some(agent) = &self.external_agent {
            agent.validate()?;
            if self.model.is_some() || self.capability.is_some() || self.node_id.as_deref().is_none_or(str::is_empty) {
                return Err("外部任务需要单独选择已配置连接的执行设备。".into());
            }
        }
        Ok(())
    }
}

impl Workers {
    pub(crate) fn execution_policy_summary(&self, storage: &dyn RuntimeStorageHost) -> Result<Value, String> {
        let live = self.live.lock().map_err(|e| e.to_string())?;
        let policy = Policy::read(storage)?;
        Ok(json!({
            "readOnly": true,
            "maxConcurrent": policy.max_concurrent, "maxSteps": policy.max_steps,
            "running": live.values().filter(|entry| entry.occupies_slot()).count(),
            "restricted": policy.allowed_tools.is_some(),
            "allowedCount": policy.allowed_tools.as_ref().map(BTreeSet::len),
            "model": policy.model,
        }))
    }

    pub(crate) fn execution_policy(
        &self, storage: &dyn RuntimeStorageHost, command: &Value, models: Vec<Value>, tools: Vec<String>,
    ) -> Result<Value, String> {
        let live = self.live.lock().map_err(|e| e.to_string())?;
        let mut policy = Policy::read(storage)?;
        if command["kind"] == "set_execution_policy" {
            let mut next: Policy = serde_json::from_value(command["policy"].clone()).map_err(|e| e.to_string())?;
            next.validate()?;
            if next.revision != policy.revision { return Err("该节点的策略已修改，请重新打开设置。".into()); }
            if let Some(binding) = &next.model {
                if !models.iter().any(|model| model["providerId"] == binding.provider_id && model["modelId"] == binding.model_id) {
                    return Err("该执行设备上没有所选模型。".into());
                }
            }
            if next.allowed_tools.iter().flatten().any(|name| !tools.contains(name)) {
                return Err("选择了该设备上不可用的工具，请刷新。".into());
            }
            if policy != next {
                next.revision = uuid::Uuid::new_v4().to_string();
                storage.writeBytesAtomically(POLICY_FILE, &serde_json::to_vec(&next).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                policy = Policy::read(storage)?;
                if policy != next { return Err("后台执行策略回读与写入内容不一致。".into()); }
                self.immediate.notify_one();
            }
        }
        let mut view = json!(policy);
        view["models"] = json!(models);
        view["tools"] = json!(tools);
        view["running"] = json!(live.values().filter(|entry| entry.occupies_slot()).count());
        Ok(view)
    }
}
