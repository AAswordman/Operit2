//! Native routing for the task tool, the task panel and coordinator dispatch.
use super::*;
use super::super::MossScheduleService::{self as tasks, TaskRoute};
use operit_host_api::RuntimeStorageHost;
use operit_store::{
    CoreNodeBindingStore::CoreNodeBindingStore, CoreNodeIdentityStore::CoreNodeIdentityStore,
    NetworkControlStore::NetworkControlStore, repository::ChatHistoryManager::MOSS_CHAT_ID,
};

struct Directory {
    routes: RuntimeCoreNodeRouteState,
    scheduled: String,
    capabilities: Value,
}

/// A browser URL must be routed before recording the occurrence's owner.
/// A platform or node constraint supplied by the caller remains authoritative.
fn bind_browser_capture(command: &mut Value) -> Result<(), String> {
    if !command["browserUrl"].is_string() {
        return Ok(());
    }
    if command.get("route").is_none() {
        command["route"] = json!({});
    }
    let route = command["route"].as_object_mut().ok_or("Invalid browser route.")?;
    if route.get("capability").is_some_and(|value| !value.is_null() && value != "browser") {
        return Err("A Chrome capture requires a browser-capable device.".into());
    }
    route.insert("capability".into(), json!("browser"));
    Ok(())
}

#[cfg(test)]
#[test]
fn browser_capture_binds_before_worker_selection() {
    let mut capture = json!({"browserUrl":"current","route":{"platform":"linux"}});
    bind_browser_capture(&mut capture).unwrap();
    assert_eq!(capture["route"], json!({"platform":"linux","capability":"browser"}));
    let mut ordinary = json!({"kind":"run_now","instruction":"Write a report"});
    bind_browser_capture(&mut ordinary).unwrap();
    assert!(ordinary.get("route").is_none());
    capture["route"]["capability"] = json!("terminal");
    assert!(bind_browser_capture(&mut capture).is_err());
}

// Older summaries contain only the task ID and occurrence. An ambiguous or
// stale record must never replace a version supplied by the caller.
fn resolve_revision(command: &mut Value, worker: Option<&str>, cards: &Value) -> Result<String, String> {
    let id = command["id"].as_str().ok_or("Missing task ID.")?;
    let due = command["dueAt"].as_i64().ok_or("Missing task occurrence.")?;
    let mut matching = cards["tasks"].as_array().ok_or("Invalid Moss task list.")?.iter()
        .filter(|row| row["id"] == id && row["dueAt"] == due
            && worker.is_none_or(|node| row["worker"] == node));
    let task = matching.next().ok_or("未找到这次任务，等待原设备同步后再试。")?;
    if matching.next().is_some() || task["status"] != "completed"
        || command.get("revision").is_some_and(|revision| revision != &task["revision"]) {
        return Err("任务状态已变化，请在后台任务里确认要修订的结果。".into());
    }
    let node = task["worker"].as_str().ok_or("Missing task worker.")?;
    command["revision"] = json!(task["revision"].as_str().ok_or("Missing task version.")?);
    Ok(node.to_owned())
}

#[cfg(test)]
#[test]
fn resolve_only_one_matching_completed_occurrence() {
    let row = json!({"id":"report","worker":"desk","dueAt":9,"revision":"v1","status":"completed"});
    let cards = json!({"tasks":[row]});
    let mut command = json!({"id":"report","dueAt":9});
    assert_eq!(resolve_revision(&mut command, None, &cards).unwrap(), "desk");
    assert_eq!(command["revision"], "v1");
    assert!(resolve_revision(&mut command, Some("phone"), &cards).is_err());
    assert!(resolve_revision(&mut command, None, &json!({"tasks":[row,row]})).is_err());
    command["revision"] = json!("stale");
    assert!(resolve_revision(&mut command, None, &cards).is_err());
    assert_eq!(command["revision"], "stale");
}

impl Directory {
    fn select(&self, runtime: &RuntimeToolSupport, route: &TaskRoute) -> Result<String, String> {
        route.select(&self.routes, &self.scheduled, &self.capabilities, || {
            let mut eligible = self.routes.clone();
            eligible.nodes.retain(|node| self.capabilities[node.nodeId.as_str()]["browser"] == true);
            runtime.moss_browser_node(&eligible)
        })
    }

    fn devices(&self) -> Value {
        Value::Array(self.routes.nodes.iter().map(|node| {
            let mut capabilities = self.capabilities[node.nodeId.as_str()].clone();
            if !operit_tools::tools::MossBrowserTool::supports_browser(&node.platform) {
                if let Some(features) = capabilities.as_object_mut() {
                    features.insert("browser".into(), json!(false));
                }
            }
            json!({
                "nodeId":node.nodeId, "name":node.displayName, "platform":node.platform,
                "local":node.nodeId == self.routes.currentNodeId, "scheduled":node.nodeId == self.scheduled,
                "online":node.reachable, "canExecute":node.canExecute, "capabilities":capabilities,
            })
        }).collect())
    }
}

impl RuntimeToolSupport {
    fn moss_storage(&self) -> Result<Arc<dyn RuntimeStorageHost>, String> {
        self.hostManager.runtimeStorageHost.clone().ok_or_else(|| "Moss task storage is unavailable.".into())
    }

    fn directory(&self, storage: Arc<dyn RuntimeStorageHost>) -> Result<Directory, String> {
        let routes = self.moss_routes()?;
        let scheduled = CoreNodeBindingStore::new(storage.clone())?.binding(MOSS_CHAT_ID)?.nodeId;
        let mut capabilities = tasks::catalog(storage)?;
        capabilities[routes.currentNodeId.as_str()] = tasks::capabilities(&self.hostManager);
        Ok(Directory { routes, scheduled, capabilities })
    }

    fn overview(&self, storage: Arc<dyn RuntimeStorageHost>, directory: &Directory, include_history: bool) -> Result<Value, String> {
        let mut cards = self.mossWorkers.manage(storage.as_ref(), json!({"kind":"list"}))?;
        let rows = cards.as_array_mut().ok_or("Invalid Moss task list.")?;
        for row in rows.iter_mut() { row["worker"] = json!(directory.routes.currentNodeId); }
        let Value::Array(replicas) = tasks::snapshot(storage)? else { return Err("Invalid Moss snapshot.".into()) };
        for mut row in replicas {
            if row["worker"] == directory.routes.currentNodeId { continue; }
            let selected = directory.routes.nodes.iter().find(|node| row["worker"] == node.nodeId);
            // Existing synced history stays visible to the person who chose local-only.
            // It must not trigger automatic reads on an unselected worker.
            if !include_history && selected.is_none() { continue; }
            row["online"] = json!(selected.is_some_and(|node| node.canExecute && node.reachable));
            rows.push(row);
        }
        Ok(json!({"devices":directory.devices(), "tasks":cards}))
    }

    fn initiating_model(&self) -> Result<tasks::Model, String> {
        let model = match operit_providers::chat::EnhancedAIService::current_moss_model() {
            Some(active) => tasks::Model { provider_id: active.providerId, model_id: active.modelId },
            None => {
                let selected = crate::services::ChatModelBindingService::ChatModelBindingService::resolve(
                    self.runtimeChatHistoryManager()?, MOSS_CHAT_ID)?;
                tasks::Model { provider_id: selected.providerId, model_id: selected.modelId }
            }
        };
        model.validate()?;
        Ok(model)
    }

    /// The proxy already enforces target:runtime.execute. Recheck the exact
    /// destination, role and Host capability on receipt, including local calls.
    pub(super) async fn receive_moss_command(&self, mut command: Value) -> Result<Value, String> {
        let storage = self.moss_storage()?;
        if !self.runtimeChatHistoryManager()?.chatExists(MOSS_CHAT_ID.into()).map_err(|e| e.to_string())? {
            return Err("Open Moss on the destination before starting tasks.".into());
        }
        let local = CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId;
        let kind = command["kind"].as_str().ok_or("Missing Moss command.")?.to_owned();
        if matches!(kind.as_str(), "run_now" | "create" | "ask" | "resume" | "revise")
            && command.get("chatModel").is_none() && command["route"]["model"].is_null()
            && command["route"]["externalAgent"].is_null() {
            command["chatModel"] = json!(self.initiating_model()?);
        }
        if kind == "create" {
            let model: tasks::Model = serde_json::from_value(command["chatModel"].clone())
                .map_err(|_| "定时任务缺少有效的对话模型。")?;
            model.validate()?;
            self.modelConfigManager().getModelProfile(&model.provider_id, &model.model_id)
                .map_err(|_| "定时设备没有当前对话使用的模型，请先在该设备配置同一服务商和模型。")?;
        }
        match kind.as_str() {
            "usage_diagnostics" => return self.moss_usage_diagnostics(storage, &local, command).await,
            "external_agents" => return tasks::external::available(&self.hostManager),
            "execution_policy_summary" => return self.mossWorkers.execution_policy_summary(storage.as_ref()),
            "execution_policy" | "set_execution_policy" => {
                let models = self.modelConfigManager().getAllModelSummaries().map_err(|e| e.to_string())?
                    .into_iter().map(|model| json!({
                        "providerId":model.providerId, "modelId":model.modelId,
                        "name":model.listedName.as_deref().unwrap_or(&model.modelId)
                    })).collect();
                let handler = &self.runtimeBindings()?.toolHandler;
                let mut tools = handler.getPublicToolNames();
                tools.sort();
                return self.mossWorkers.execution_policy(storage.as_ref(), &command, models, tools);
            }
            "snapshot" => return tasks::snapshot(storage),
            "overview" => return self.overview(storage.clone(), &self.directory(storage)?, true),
            "plan" => {
                let directory = self.directory(storage.clone())?;
                let mut result = self.mossWorkers.plan(storage.as_ref(), command, &local, Some(self.initiating_model()?),
                    |route| directory.select(self, route))?;
                result[0]["worker"] = json!(local);
                return Ok(result);
            }
            "create" | "set_enabled" if !tasks::ownsMoss(storage.clone())? => {
                return Err("Send scheduled work to the selected schedule device.".into());
            }
            "revise" => {
                if !NetworkControlStore::new(storage.clone())?.nodeHasCapability(&local, "runtime.execute", None)? {
                    return Err("This device has no execution access.".into());
                }
                if !tasks::ownsMoss(storage.clone())? {
                    self.mossWorkers.require_immediate(storage.as_ref(), &command)?;
                }
            }
            "ask" | "run_now" | "dispatch_step" => {
                if !NetworkControlStore::new(storage.clone())?.nodeHasCapability(&local, "runtime.execute", None)? {
                    return Err("This device has no execution access.".into());
                }
                let cancelling = kind == "dispatch_step" && command["step"]["cancel"] == true;
                if let Some(raw) = command.get("route") {
                    let route: TaskRoute = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
                    if let Some(agent) = &route.external_agent {
                        agent.resolve(&self.hostManager)?;
                    }
                    let routes = self.moss_routes()?;
                    let owner = routes.nodes.iter().find(|node| node.nodeId == local)
                        .ok_or("The executor has left the Space.")?;
                    let target = route.tool_node.as_ref().unwrap_or(&local);
                    let allowed = routes.nodes.iter().any(|node| &node.nodeId == target && node.canExecute
                        && node.reachable && route.matches(node));
                    let terminal_placement = route.capability.as_deref() == Some("terminal")
                        && route.tool_node.is_none() && route.platform.is_none();
                    if !owner.canExecute || (!cancelling && !allowed)
                        || route.node_id.as_ref().is_some_and(|id| id != &local)
                        || (!cancelling && !terminal_placement && target == &local && route.capability.as_ref().is_some_and(|need|
                            tasks::capabilities(&self.hostManager)[need.as_str()] != true))
                    {
                        return Err("The addressed device no longer meets this task's requirements.".into());
                    }
                }
            }
            _ => {}
        }
        let mut result = self.mossWorkers.manage(storage.as_ref(), command)?;
        if let Some(rows) = result.as_array_mut() {
            for row in rows { row["worker"] = json!(local); }
        }
        Ok(result)
    }

    async fn send_moss_command(&self, local: &str, target: &str, command: Value) -> Result<Value, String> {
        if target == local { return self.receive_moss_command(command).await; }
        let router = operit_link::coreRouteRuntime().ok_or("Moss background routing is unavailable")?;
        let scheduler = self.hostManager.hostRuntimeTaskSchedulerHost.as_deref()
            .ok_or("Moss background task scheduler is unavailable")?;
        route_remote_moss_schedule(scheduler, router, target, command).await
    }

    pub(super) async fn route_moss_tool(&self, mut command: Value) -> Result<Value, String> {
        let kind = command["kind"].as_str().ok_or("Missing task command.")?.to_owned();
        if kind == "node_settings" {
            return super::super::MossNodeSettings::tool(&self.runtimeBindings()?.toolHandler, command).await;
        }
        if command.get("chatModel").is_some() || command.pointer("/route/toolNode").is_some() {
            return Err("MOSS binds the chat model and tool destination internally.".into());
        }
        if matches!(kind.as_str(), "create" | "revise" | "resume") {
            command["chatModel"] = json!(self.initiating_model()?);
        }
        if !matches!(kind.as_str(), "list" | "snapshot" | "devices" | "ask" | "run_now" | "plan" | "create"
            | "pause" | "resume" | "revise" | "append" | "cancel" | "set_enabled" | "remove") {
            return Err("This operation requires the Moss task panel.".into());
        }
        let storage = self.moss_storage()?;
        let worker = command.as_object_mut().and_then(|fields| fields.remove("worker"))
            .map(|value| value.as_str().map(str::to_owned).ok_or("Supply the exact worker ID.")).transpose()?;
        if matches!(kind.as_str(), "snapshot" | "ask" | "plan") {
            if worker.is_some() { return Err("Submit this request to the current device.".into()); }
            return self.receive_moss_command(command).await;
        }
        if kind == "run_now" {
            if command.pointer("/route/externalAgent").is_some_and(|value| !value.is_null()) {
                return Err("请由用户在 MOSS 任务面板选择外部 Agent，并核对将要发送的文本。".into());
            }
            if worker.is_some() { return Err("Use route.nodeId to start a task on a specific device.".into()); }
            bind_browser_capture(&mut command)?;
            let local = CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId;
            let route = self.mossWorkers.pin_immediate(storage.as_ref(), &command, &local, |route| {
                if !route.pin_tools() { return Ok(local.clone()); }
                self.directory(storage.clone())?.select(self, route)
            })?;
            let task_id = command["id"].as_str().ok_or("Missing task ID.")?.to_owned();
            let requested = command.pointer("/route/nodeId").and_then(Value::as_str).map(str::to_owned);
            command["route"] = json!(route);
            let mut result = self.receive_moss_command(command).await?;
            let rows = result.as_array_mut().ok_or("后台任务回执格式错误。")?;
            let row = rows.iter_mut().find(|row| row["id"] == task_id && row["worker"] == local
                && row["snapshot"] != true && row["dueAt"].is_i64()).ok_or("未收到目标设备的任务回执。")?;
            if let Some(node) = requested { row["requestedNodeId"] = json!(node); }
            return Ok(result);
        }
        // A pinned query or occurrence needs the live executor only. The
        // capability catalog and schedule owner are irrelevant to this route.
        if kind == "list" || matches!(kind.as_str(), "append" | "revise") && command["revision"].is_string()
            || kind == "cancel" && command["dueAt"].is_i64() {
            if let Some(node) = worker.as_deref() {
                let local = CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId;
                if !self.moss_routes()?.nodes.iter()
                    .any(|entry| entry.nodeId == node && entry.reachable && entry.canExecute) {
                    return Err("The task device is offline or cannot execute. No command was sent.".into());
                }
                return self.send_moss_command(&local, node, command).await;
            }
        }
        let directory = self.directory(storage.clone())?;
        let local = &directory.routes.currentNodeId;
        let target = match kind.as_str() {
            "devices" => return Ok(directory.devices()),
            "list" if worker.is_none() => return Ok(self.overview(storage, &directory, false)?["tasks"].take()),
            "revise" => resolve_revision(&mut command, worker.as_deref(), &self.overview(storage, &directory, false)?)?,
            "create" | "set_enabled" if worker.is_none() => directory.scheduled.clone(),
            _ => {
                if let Some(worker) = worker { worker }
                else {
                    let cards = self.overview(storage, &directory, false)?;
                    let mut matching = cards["tasks"].as_array().unwrap().iter()
                        .filter(|item| item["id"] == command["id"]);
                    let task = matching.next().ok_or("List tasks and supply the worker ID.")?;
                    if matching.next().is_some() { return Err("Several tasks share this ID. Supply worker.".into()); }
                    task["worker"].as_str().ok_or("Missing task device.")?.to_owned()
                }
            }
        };
        if !directory.routes.nodes.iter().any(|node| node.nodeId == target && node.reachable && node.canExecute) {
            return Err(format!("Task device {target} is offline or cannot execute. No command was sent."));
        }
        self.send_moss_command(local, &target, command).await
    }

    pub(super) fn start_moss_plans(self: &Arc<Self>) -> Result<(), String> {
        let scheduler = self.hostManager.hostRuntimeTaskSchedulerHost.clone().ok_or("Missing Moss scheduler.")?;
        let clock = scheduler.clone();
        let signal = self.mossWorkers.plans.clone();
        let weak = Arc::downgrade(self);
        scheduler.scheduleHostRuntimeAsyncTask("moss-plans", Box::new(move || Box::pin(async move {
            loop {
                let Some(runtime) = weak.upgrade() else { break; };
                let delay = match runtime.advance_moss_plans().await {
                    Ok(true) => 3_000,
                    Ok(false) => 60_000,
                    Err(error) => {
                        operit_util::AppLogger::AppLogger::w("MossPlan", &error);
                        10_000
                    }
                };
                drop(runtime);
                tokio::select! {
                    _ = signal.notified() => {},
                    elapsed = clock.waitForHostRuntimeDelay(delay) => {
                        if elapsed.is_err() { break; }
                    }
                }
            }
        }))).map_err(|e| e.to_string())
    }

    async fn advance_moss_plans(&self) -> Result<bool, String> {
        use futures_util::{stream, StreamExt};
        let storage = self.moss_storage()?;
        if !self.mossWorkers.needs_dispatch(storage.as_ref())? { return Ok(false); }
        let routes = self.coreNodeRouteState()?;
        let work = self.mossWorkers.operations(storage.as_ref(), &routes)?;
        let local = routes.currentNodeId.as_str();
        let registry = storage.as_ref();
        // Only read-only inspections can be coalesced. Reserve, cancel and
        // retire each step independently with its durable assignment ID.
        let features = tasks::catalog(storage.clone())?;
        let mut groups: Vec<Vec<tasks::Operation>> = Vec::new();
        for operation in work {
            if operation.command["kind"] == "inspect" && (operation.worker == local
                || features[operation.worker.as_str()]["inspectSteps"] == true) {
                if let Some(group) = groups.iter_mut().find(|group|
                    group.len() < 32 && group[0].command["kind"] == "inspect"
                        && group[0].worker == operation.worker) {
                    group.push(operation);
                    continue;
                }
            }
            groups.push(vec![operation]);
        }
        let mut requests = stream::iter(groups).map(|mut group| async move {
            if group.len() == 1 {
                let operation = group.pop().expect("one operation");
                let result = match self.mossWorkers.can_send(registry, &operation) {
                    Ok(false) => return Vec::new(),
                    Ok(true) => self.send_moss_command(local, &operation.worker, operation.command.clone()).await,
                    Err(error) => Err(error),
                };
                return vec![(operation, result)];
            }
            let command = json!({"kind":"inspect_steps","ids":group.iter().map(|op| &op.id).collect::<Vec<_>>()});
            let reply = self.send_moss_command(local, &group[0].worker, command).await;
            group.into_iter().map(|op| {
                let result = match &reply {
                    Ok(rows) => rows.get(op.id.as_str()).cloned().ok_or_else(|| "Missing step receipt.".to_owned()),
                    Err(error) => Err(error.clone()),
                };
                (op, result)
            }).collect()
        }).buffer_unordered(10);
        while let Some(receipt) = requests.next().await {
            for (operation, result) in receipt {
                if let Err(error) = self.mossWorkers.receipt(storage.as_ref(), &operation, result) {
                    operit_util::AppLogger::AppLogger::w("MossPlan", &error);
                }
            }
        }
        Ok(true)
    }
}
