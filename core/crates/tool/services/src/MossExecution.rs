//! MOSS tool placement. A turn owns its bindings. Directory observations have
//! bounded lifetimes and never grant permission or contain command output.
use crate::runtime_support::{CoreNodeReferenceMatch, RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus};
use crate::tools::AIToolHandler::AIToolHandler;
use crate::ToolExecutionManager::ToolCall;
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, Weak};

#[path = "MossTerminalEvidence.rs"]
mod evidence;
#[path = "MossProgramProbe.rs"]
mod probe;
#[path = "MossExecutionState.rs"]
mod state;

use evidence::terminal_value;
pub use evidence::{attach_exits, is_running, observation_key, project_history, terminal_facts, OBSERVED_EXIT};
use probe::{inspect, program, Available};
pub(crate) use probe::{inspect_programs, programs};
pub use state::State;

pub const ROUTE: &str = "moss_execution_route";
pub const NOT_SENT: &str = "moss_not_dispatched";
const MAX_PROGRAMS: usize = 8;
const MAX_BINDINGS: usize = 12;
const UNVERIFIED: &str =
    "[moss_probe_unknown] 未能核实可用环境，命令没有发出。请核对已选设备的终端状态，不要推断权限已被撤销。";
const MISSING: &str = "[moss_no_environment] 当前可用环境不满足程序要求，命令没有发出。请核对依赖和目标资源。";
const INVALID: &str =
    "[invalid_arguments] required_programs 只接受 1 至 8 个程序名，以英文逗号分隔，不接受命令行、路径或参数。";
const DENIED: &str = "[permission_denied] 执行环境检查被拒绝，未发送命令。请核对设备的执行策略。";

pub struct Directory {
    pub routes: RuntimeCoreNodeRouteState,
    pub features: Value,
    pub cache: Arc<ProgramCache>,
}

#[derive(Default)]
pub struct ProgramCache {
    observations: Mutex<VecDeque<Observation>>,
    active: Mutex<BTreeSet<String>>,
    checking: Mutex<BTreeMap<String, Weak<tokio::sync::Mutex<()>>>>,
}

// Contention belongs to a single initiating Core, never a global process
// mutex. A cancelled future releases its reservation without any async work.
struct Reservation {
    cache: Arc<ProgramCache>,
    keys: Vec<String>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut active) = self.cache.active.lock() {
            for key in &self.keys {
                active.remove(key);
            }
        }
    }
}

struct Observation {
    local: String,
    node: String,
    revision: u64,
    programs: Vec<String>,
    present: bool,
    at: u64,
}

impl ProgramCache {
    // No synchronous registry lock is held across an await. The async lock
    // serializes only identical cold checks, never unrelated user commands.
    fn inspection(
        &self,
        local: &str,
        node: &str,
        revision: Option<u64>,
        names: &[String],
    ) -> Option<Arc<tokio::sync::Mutex<()>>> {
        let key = digest(&json!([local, node, revision, names]).to_string());
        let mut checking = self.checking.lock().ok()?;
        checking.retain(|_, slot| slot.strong_count() > 0);
        if let Some(slot) = checking.get(&key).and_then(Weak::upgrade) {
            return Some(slot);
        }
        if checking.len() >= 128 {
            return None;
        }
        let slot = Arc::new(tokio::sync::Mutex::new(()));
        checking.insert(key, Arc::downgrade(&slot));
        Some(slot)
    }

    fn lookup(&self, local: &str, node: &str, revision: u64, names: &[String], now: u64) -> Option<bool> {
        self.observations
            .lock()
            .ok()?
            .iter()
            .rev()
            .find(|item| {
                item.node == node
                    && item.local == local
                    && item.revision == revision
                    && item.programs == names
                    && now.checked_sub(item.at).is_some_and(|age| age < if item.present { 60_000 } else { 8_000 })
            })
            .map(|item| item.present)
    }

    fn store(&self, item: Observation) {
        if let Ok(mut items) = self.observations.lock() {
            items.retain(|v| !(v.local == item.local && v.node == item.node && v.programs == item.programs));
            if items.len() >= 128 {
                items.pop_front();
            }
            items.push_back(item);
        }
    }

    fn forget(&self, node: &str) {
        if let Ok(mut items) = self.observations.lock() {
            items.retain(|v| v.node != node);
        }
    }

    fn reserve(
        self: &Arc<Self>,
        owner: &str,
        node: &str,
        key: &str,
        operation: &str,
    ) -> Result<Reservation, String> {
        let mut keys = vec![format!("{owner}:op:{node}:{operation}")];
        if !key.is_empty() {
            keys.push(format!("{owner}:resource:{key}"));
        }
        let mut active = self.active.lock().map_err(|_| "MOSS execution registry unavailable")?;
        if keys.iter().any(|k| active.contains(k)) {
            return Err("[moss_resource_busy] 同一目标仍在处理，未并发执行。请查看现有任务的进度。".into());
        }
        active.extend(keys.iter().cloned());
        Ok(Reservation { cache: self.clone(), keys })
    }
}

pub fn terminal_command(name: &str) -> bool {
    matches!(name, "execute_in_terminal_session" | "execute_hidden_terminal_command")
}

pub fn terminal_tool(name: &str) -> bool {
    terminal_command(name)
        || matches!(
            name,
            "execute_in_terminal_session_streaming"
                | "create_terminal_session"
                | "get_terminal_info"
                | "get_terminal_session_screen"
                | "input_in_terminal_session"
                | "close_terminal_session"
                | "terminal_observe"
        )
}

/// Requirements are attached to a task or one invocation. They specify
/// programs on the launching host, not the platform or the external target.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalNeeds {
    pub programs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_key: Option<String>,
}

impl TerminalNeeds {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.programs.is_empty()
            || self.programs.len() > MAX_PROGRAMS
            || self.programs.iter().any(|p| !program(p))
        {
            return Err(INVALID);
        }
        if self.resource_key.as_deref().is_some_and(|k| !program(k) || k.starts_with("ref-")) {
            return Err("[invalid_arguments] resourceKey 需要不含地址、路径或凭据的简短代号。");
        }
        Ok(())
    }
}

/// Only a single bare program is inferable. A compound script, a directory
/// change, a path or an assignment is never split or interpreted by the router.
fn executable(command: &str) -> Option<&str> {
    let text = command.trim();
    if text.contains(['\n', '\r', '&', '|', ';', '<', '>', '\u{60}', '$', '(', ')']) {
        return None;
    }
    let name = text.split_ascii_whitespace().next()?;
    // Shell syntax, intrinsic commands and environment-relative paths
    // describe the selected shell, not relocatable program dependencies.
    if !program(name)
        || matches!(
            name,
            "cd" | "pwd"
                | "echo"
                | "printf"
                | "exit"
                | "true"
                | "false"
                | "if"
                | "then"
                | "while"
                | "for"
                | "test"
                | "set"
                | "export"
                | "unset"
                | "alias"
                | "history"
                | "read"
                | "type"
                | "command"
                | "source"
                | "return"
                | "shift"
                | "umask"
        )
    {
        return None;
    }
    Some(name)
}

fn implicit_program(call: &ToolCall, terminal_task: bool) -> Option<&str> {
    if call.parameters.contains_key("node_id") || local_context(call) {
        return None;
    }
    if crate::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext()
        .is_some_and(|ctx| ctx.workspacePath.is_some() || !ctx.workspaceFolders.is_empty())
    {
        return None;
    }
    let command = param(call, "command")?;
    if terminal_task {
        executable(command)
    } else {
        portable_executable(command)
    }
}

fn portable_executable(command: &str) -> Option<&str> {
    // An argument that looks like a network address can also be a local
    // filename. Outside a portable task only infer self-description.
    let name = executable(command)?;
    let mut words = command.split_ascii_whitespace();
    words.next()?;
    let argument = words.next()?;
    if words.next().is_some() {
        return None;
    }
    matches!(argument, "--version" | "--help" | "-V").then_some(name)
}

fn param<'a>(call: &'a ToolCall, name: &str) -> Option<&'a str> {
    call.parameters.get(name).and_then(Value::as_str)
}

fn fresh(call: &ToolCall) -> bool {
    !call.parameters.contains_key("session_id")
        && (call.name == "execute_hidden_terminal_command"
            || call.name == "execute_in_terminal_session"
                && call.parameters.get("one_shot").is_some_and(|v| v == true || v == "true"))
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn resource(call: &ToolCall) -> Result<String, &'static str> {
    match call.parameters.get("resource_key") {
        None => Ok(String::new()),
        Some(Value::String(key)) if program(key) => Ok(digest(key)),
        _ => Err("[invalid_arguments] resource_key 需要不含路径、地址或凭据的简短资源代号。"),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    node: String,
    resource: String,
    reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile_revision: Option<u64>,
    #[serde(default)]
    checked: usize,
    #[serde(default)]
    route_ms: u64,
}

fn operation(call: &ToolCall) -> Option<String> {
    let command = param(call, "command")?.trim();
    if command.is_empty() || command.contains('\0') {
        return None;
    }
    // A renamed target must not create a new identity for an identical
    // operation whose prior result is unknown.
    Some(digest(
        &json!([
            command,
            param(call, "session_id"),
            param(call, "cwd"),
            param(call, "profile_id"),
            param(call, "type"),
            param(call, "executor_key")
        ])
        .to_string(),
    ))
}

fn native_receipt(part: &MessagePart) -> Option<Receipt> {
    let value: Receipt = serde_json::from_str(part.attributes.get(ROUTE)?).ok()?;
    if value.node.is_empty()
        || value.node.len() > 160
        || value.node.chars().any(char::is_control)
        || !value.resource.is_empty()
            && (value.resource.len() != 64 || !value.resource.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(value)
}

#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub state: State,
    pub task: Option<String>,
    pub turn: Option<String>,
    pub pinned: Option<String>,
    pub needs: Option<TerminalNeeds>,
    pub terminal_task: bool,
    pub permit_probe: bool,
    pub permit_observation: bool,
}

tokio::task_local! { static PLACEMENT: Scope; }
tokio::task_local! { static TRACE: Option<String>; }
tokio::task_local! { static ACTIVE_ROUTE: Option<Receipt>; }

/// Provider call IDs and user-supplied task IDs are not trusted log fields.
pub fn trace_key(value: &str) -> String {
    digest(value)[..16].to_owned()
}

pub(crate) async fn traced<T>(tag: Option<String>, work: impl std::future::Future<Output = T>) -> T {
    TRACE.scope(tag, work).await
}

pub fn current_trace() -> Option<String> {
    TRACE.try_with(Clone::clone).ok().flatten()
}

pub(crate) fn trace_tag(call: &str, background: Option<String>) -> String {
    let origin = background.unwrap_or_else(|| {
        let id =
            PLACEMENT.try_with(|scope| scope.turn.as_deref().map(trace_key)).ok().flatten().unwrap_or_default();
        format!("scope=foreground turn={id}")
    });
    format!("{origin} call={}", trace_key(call))
}

pub async fn scope<T>(placement: Scope, work: impl std::future::Future<Output = T>) -> T {
    PLACEMENT.scope(placement, work).await
}

pub(crate) fn current() -> Option<Scope> {
    PLACEMENT.try_with(Clone::clone).ok()
}

/// Transfer only native state from this exact foreground dispatch. Scheduled
/// and external work never acquire another task's pending terminal handles.
pub fn dispatch_state(turn: Option<&str>) -> Option<State> {
    let turn = turn.filter(|id| !id.is_empty())?;
    let scope = current()?;
    if scope.turn.as_deref() != Some(turn) || scope.task.is_some() || scope.state.empty() {
        return None;
    }
    crate::ToolExecutionManager::ToolExecutionManager::currentToolInvocationContext()
        .filter(|c| c.isAiCall())
        .map(|_| scope.state)
}

pub(crate) struct Placement {
    pub call: ToolCall,
    receipt: Option<Receipt>,
    reservation: Option<Reservation>,
}

impl Placement {
    pub(crate) fn unchanged(call: ToolCall) -> Self {
        Self { call, receipt: None, reservation: None }
    }

    pub(crate) async fn execute<T>(&self, work: impl std::future::Future<Output = T>) -> T {
        ACTIVE_ROUTE.scope(self.receipt.clone(), work).await
    }

    pub(crate) fn finish(&self, part: &mut MessagePart) {
        let Some(receipt) = &self.receipt else { return };
        if part.attributes.get("status").is_none_or(|s| s != "success") {
            if let Some(slot) = &self.reservation {
                slot.cache.forget(&receipt.node);
            }
        }
        part.attributes.insert(ROUTE.into(), json!(receipt).to_string());
    }
}

pub(crate) fn timing(part: &MessagePart) -> String {
    if let Some(r) = native_receipt(part) {
        return format!(
            " node={} route={} checked={} routeMs={}",
            trace_key(&r.node),
            r.reason,
            r.checked,
            r.route_ms
        );
    }
    if part.attributes.contains_key(NOT_SENT) {
        let cause = part
            .content
            .strip_prefix('[')
            .and_then(|s| s.split_once(']'))
            .map(|(code, _)| code)
            .filter(|code| program(code))
            .unwrap_or("not_sent");
        return format!(" dispatched=false cause={cause}");
    }
    String::new()
}

fn candidates<'a>(
    directory: &'a Directory,
    bound: Option<&str>,
    movable: bool,
    verify: bool,
) -> Vec<&'a RuntimeCoreNodeStatus> {
    let local = &directory.routes.currentNodeId;
    let mut nodes = directory
        .routes
        .nodes
        .iter()
        .filter(|n| {
            n.reachable
                && n.canExecute
                // A newly selected, authenticated device can answer a read-only
                // probe before its capability snapshot has arrived. Missing
                // metadata alone can never authorize dispatch.
                && match directory.features[&n.nodeId]["terminal"].as_bool() {
                    Some(supported) => supported,
                    None => verify && directory.features[&n.nodeId]["terminal"].is_null(),
                }
                && (movable || bound.map_or(n.nodeId == *local, |id| id == n.nodeId))
        })
        .collect::<Vec<_>>();
    let cost = |n: &RuntimeCoreNodeStatus| {
        (bound != Some(n.nodeId.as_str()), n.nodeId != *local, n.relayHops.unwrap_or_default())
    };
    nodes.sort_by(|a, b| cost(a).cmp(&cost(b)).then_with(|| a.nodeId.cmp(&b.nodeId)));
    nodes
}

async fn choose<'a, F, Fut>(
    directory: &'a Directory,
    bound: Option<&str>,
    movable: bool,
    verify: bool,
    probe: F,
) -> Result<(String, Option<u64>, usize), String>
where
    F: Fn(&'a str) -> Fut,
    Fut: std::future::Future<Output = Available>,
{
    let nodes = candidates(directory, bound, movable, verify);
    let mut unknown = directory.routes.nodes.iter().any(|node| {
        node.reachable
            && node.canExecute
            && (movable || bound == Some(node.nodeId.as_str()))
            && !directory.features[node.nodeId.as_str()]["terminal"].is_boolean()
            && !(verify && directory.features[node.nodeId.as_str()]["terminal"].is_null())
    });
    if nodes.is_empty() {
        return Err(if unknown { UNVERIFIED } else { MISSING }.into());
    }
    if !verify {
        return Ok((nodes[0].nodeId.clone(), None, 0));
    }
    let mut checked = 0;
    // Bound environment first. Within each equal-cost tier take the first
    // verified answer, so an unresponsive peer cannot delay a ready peer.
    let mut remaining = nodes.as_slice();
    while let Some(first) = remaining.first() {
        let size = if bound == Some(first.nodeId.as_str()) || first.nodeId == directory.routes.currentNodeId {
            1
        } else {
            remaining.iter().take(3).take_while(|n| n.relayHops == first.relayHops).count()
        };
        let (group, rest) = remaining.split_at(size);
        remaining = rest;
        checked += group.len();
        use futures_util::stream::{FuturesUnordered, StreamExt};
        let mut observed = FuturesUnordered::new();
        for &node in group {
            let check = probe(&node.nodeId);
            observed.push(async move { (node, check.await) });
        }
        while let Some((node, fact)) = observed.next().await {
            match fact {
                Available::Yes(rev) => return Ok((node.nodeId.clone(), Some(rev), checked)),
                Available::Denied => return Err(DENIED.to_owned()),
                Available::Unknown => unknown = true,
                Available::No => {}
            }
        }
    }
    Err(if unknown { UNVERIFIED } else { MISSING }.into())
}

fn local_context(call: &ToolCall) -> bool {
    ["profile_id", "type", "executor_key", "cwd"].iter().any(|key| call.parameters.contains_key(*key))
}

pub(crate) fn needs_placement(call: &ToolCall) -> bool {
    terminal_command(&call.name)
        || call.name == "get_terminal_session_screen" && call.parameters.contains_key("wait_ms")
}

fn requirements(call: &mut ToolCall, scope: &Scope, automatic: bool) -> Result<(String, Vec<String>), String> {
    // A task may contain separate local steps and multiple independent
    // resources. A tool-level declaration always describes this step only.
    let explicit = call.parameters.contains_key("node_id") && !automatic;
    let defaults = scope.needs.as_ref().filter(|_| !local_context(call) && (!explicit || scope.pinned.is_some()));
    if let Some(needs) = defaults {
        needs.validate()?;
    }
    if let Some(key) = defaults.and_then(|n| n.resource_key.as_deref()) {
        call.parameters.entry("resource_key".into()).or_insert_with(|| json!(key));
    }
    let key = scope.state.key(call)?;
    let same = defaults.filter(|d| d.resource_key.as_deref().map(digest).unwrap_or_default() == key);
    let mut names = match call.parameters.remove("required_programs") {
        Some(Value::String(s)) => programs(&s)?,
        Some(_) => return Err(INVALID.into()),
        None if automatic && same.is_none() => {
            let name = param(call, "command")
                .and_then(executable)
                .ok_or("[invalid_arguments] 复合命令自动选路时需提供 required_programs。")?;
            vec![name.to_owned()]
        }
        None => match same {
            Some(needs) => needs.programs.clone(),
            None => implicit_program(call, scope.terminal_task).into_iter().map(str::to_owned).collect(),
        },
    };
    names.sort();
    names.dedup();
    call.parameters.remove("resource_key");
    Ok((key, names))
}

fn set_initial_wait(call: &mut ToolCall, scope: &Scope) {
    // Only one-shot launches have a durable, independently observable
    // handle. An explicit wait and a hidden command's kill deadline are
    // different contracts and must never be shortened here.
    if scope.task.is_some() && scope.permit_observation && call.name == "execute_in_terminal_session" && fresh(call)
    {
        call.parameters.entry("timeout_ms".into()).or_insert_with(|| json!("3000"));
    }
}

/// Bind before access checks so the user and background admission both see
/// the exact same recipient. Only capability observations can fan out.
pub(crate) async fn place(handler: &AIToolHandler, mut call: ToolCall, scope: &Scope) -> Result<Placement, String> {
    if call.name == "get_terminal_session_screen" && call.parameters.contains_key("wait_ms") {
        scope.state.verify_observation(&call)?;
        return Ok(Placement::unchanged(call));
    }
    if !terminal_command(&call.name) {
        return Ok(Placement::unchanged(call));
    }
    let automatic = param(&call, "node_id") == Some("auto");
    if !fresh(&call) {
        if call.parameters.contains_key("required_programs") || call.parameters.contains_key("resource_key") {
            return Err("[invalid_arguments] 已有会话使用原始句柄，不允许重新分配执行环境。".into());
        }
        if automatic {
            call.parameters.remove("node_id");
        }
        return Ok(Placement::unchanged(call));
    }
    let (key, names) = requirements(&mut call, scope, automatic)?;
    set_initial_wait(&mut call, scope);
    if call.parameters.contains_key("moss_profile_revision") {
        return Err("[invalid_arguments] 执行环境版本由运行时管理。".into());
    }
    let id = operation(&call).ok_or("[invalid_arguments] Missing terminal command.")?;
    scope.state.guard(&id, &key)?;
    let inherited = scope.state.binding(&key);
    let explicit = !automatic && call.parameters.contains_key("node_id");
    if !names.is_empty() && !scope.permit_probe {
        return Err("[permission_denied] 当前任务未开放终端环境检查，未发送命令。".into());
    }
    let specific = local_context(&call);
    if specific && !names.is_empty() {
        return Err(
            "[invalid_arguments] 程序选路适用于默认终端。指定的目录、配置或命名执行器必须在原环境中使用。".into()
        );
    }
    let mode = handler.getToolPermissionSystem().getAiPermissionMode().map_err(|e| e.to_string())?;
    if !mode.allowsEffect(crate::ToolExecutionManager::ToolEffect::READ) {
        return Err("[permission_denied] AI 工具已关闭，未检查设备。".into());
    }
    let clock = handler.getContext().hostRuntimeTaskSchedulerHost;
    let now = || clock.as_ref().and_then(|clock| clock.monotonicTimeMillis().ok());
    let started = now();
    let portable = scope.terminal_task && !specific && inherited.is_none();
    let need_catalog = !names.is_empty() || portable && !explicit && scope.pinned.is_none();
    let directory = handler.runtimeSupport().moss_tool_directory(need_catalog)?;
    let local = directory.routes.currentNodeId.as_str();
    let pinned = if explicit && param(&call, "node_id") == Some("local") {
        Some(local)
    } else if explicit {
        match directory.routes.resolveNodeReference(param(&call, "node_id").ok_or("Invalid node_id")?) {
            CoreNodeReferenceMatch::Resolved(node) => Some(node.nodeId.as_str()),
            _ => return Err("[node_unknown] 指定的设备不存在、未选中或不唯一。".into()),
        }
    } else if specific {
        Some(local)
    } else {
        scope.pinned.as_deref()
    };
    if scope.pinned.as_deref().is_some_and(|target| pinned != Some(target)) {
        return Err("[node_conflict] 原授权仅适用于已确认的执行设备。".into());
    }
    let bound = pinned.or(inherited);
    // No resource can migrate just because its owner is offline. Mobility is
    // requested by a dependency declaration or an explicit auto selector.
    let movable = pinned.is_none() && (!names.is_empty() || portable);
    if !movable
        && !directory.routes.nodes.iter().any(|n| n.nodeId == bound.unwrap_or(local) && n.reachable && n.canExecute)
    {
        return Err("[node_unreachable] 原执行设备当前不可用，未将操作发往其它设备。".into());
    }
    let (node, profile_revision, checked) = if names.is_empty() && !movable {
        // Unspecified requirements never authorize an opportunistic move.
        (bound.unwrap_or(local).to_owned(), None, 0)
    } else {
        choose(&directory, bound, movable, !names.is_empty(), |node| inspect(handler, &directory, node, &names))
            .await?
    };
    if scope.state.already_completed(&node, &id, scope.task.is_some()) {
        return Err("[moss_duplicate] 这条命令已有成功回执，未再次执行。请使用原结果或单独检查目标状态。".into());
    }
    let reservation = directory.cache.reserve(local, &node, &key, &id)?;
    let reason = if pinned.is_some() {
        "pinned"
    } else if inherited == Some(node.as_str()) {
        "verified_owner"
    } else if names.is_empty() {
        "terminal_host"
    } else if node == local {
        "local_capable"
    } else {
        "programs_available"
    };
    call.parameters.insert("node_id".to_owned(), json!(&node));
    if let Some(rev) = profile_revision {
        call.parameters.insert("moss_profile_revision".into(), json!(rev.to_string()));
    }
    let route_ms = started.zip(now()).map_or(0, |(a, b)| b.saturating_sub(a));
    let receipt = Receipt { node, resource: key, reason: reason.into(), profile_revision, checked, route_ms };
    Ok(Placement { call, receipt: Some(receipt), reservation: Some(reservation) })
}

#[cfg(test)]
#[path = "MossExecutionTests.rs"]
mod tests;
