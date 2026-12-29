//! Private occurrence state for command admission, handoff and observation.
use super::*;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    // Empty key is scoped to the current occurrence. Named targets remain
    // independent even when the same interpreter can reach both.
    bindings: BTreeMap<String, String>,
    pending: BTreeMap<String, Pending>,
    last_settled: Option<String>,
    last_node: Option<String>,
    // Preserve successful operations across native foreground handoff even
    // after the corresponding tool output has left the model window.
    handed_off: BTreeSet<String>,
    uncertain: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    declined: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    in_flight: Option<Started>,
}

/// Recorded atomically with permission consumption, before invoking the
/// selected host. Only digests and the authenticated destination are durable.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Started {
    node: String,
    id: String,
    resource: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Pending {
    node: String,
    session: Option<String>,
    #[serde(default)]
    resource: String,
}

fn on_node(node: &str, operation: &str) -> String {
    digest(&json!([node, operation]).to_string())
}

impl State {
    pub fn empty(&self) -> bool {
        self.bindings.is_empty()
            && self.pending.is_empty()
            && self.handed_off.is_empty()
            && self.uncertain.is_empty()
            && self.declined.is_empty()
            && self.in_flight.is_none()
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn dispatched(&self) -> bool {
        self.in_flight.is_some()
    }

    pub fn pending_handle(&self) -> Option<&str> {
        self.pending.values().find_map(|p| p.session.as_deref())
    }

    pub fn mark_started(&mut self, request: &ToolCall) -> Result<(), String> {
        if !terminal_command(&request.name) || !fresh(request) {
            return Ok(());
        }
        let placement =
            ACTIVE_ROUTE.try_with(Clone::clone).ok().flatten().ok_or("缺少当前工具的原生执行记录，未执行命令。")?;
        if param(request, "node_id") != Some(placement.node.as_str()) {
            return Err("终端设备在授权后发生变化，未执行命令。".into());
        }
        let id = operation(request).ok_or("缺少有效终端命令。")?;
        if self.in_flight.is_some() {
            return Err("任务仍有操作等待回执。".into());
        }
        self.guard(&id, &placement.resource)?;
        self.in_flight = Some(Started { node: placement.node, id, resource: placement.resource });
        Ok(())
    }

    /// If a process died after admission we cannot know whether the command
    /// ran. This must keep blocking resubmission after the user resumes.
    pub fn interrupted(&mut self) {
        if let Some(s) = self.in_flight.take() {
            self.pending.insert(s.id, Pending { node: s.node, resource: s.resource, session: None });
        }
    }

    pub fn conflicts_with(&self, other: &State) -> bool {
        let Some(s) = &self.in_flight else {
            return false;
        };
        let conflict = |id: &str, node: &str, key: &str| {
            (!s.resource.is_empty() && s.resource == key) || (s.node == node && s.id == id)
        };
        other.in_flight.as_ref().is_some_and(|op| conflict(&op.id, &op.node, &op.resource))
            || other.pending.iter().any(|(id, p)| conflict(id, &p.node, &p.resource))
    }

    pub fn needs_review(&self) -> bool {
        self.pending.values().any(|p| p.session.is_none())
    }

    pub fn release_for_review(&mut self) {
        if let Some(p) = self.pending.values_mut().find(|p| p.session.is_some()) {
            p.session = None;
        }
    }

    /// Only an explicit answer to an interruption can resolve an operation
    /// with no receipt. It does not authorize automatic re-execution.
    pub fn reviewed(&mut self) {
        for (id, p) in &self.pending {
            if p.session.is_none() {
                self.uncertain.insert(id.clone());
            }
        }
        self.pending.retain(|_, p| p.session.is_some());
    }

    pub fn observation(&self) -> Option<ToolCall> {
        let session = self.pending_handle()?;
        Some(ToolCall {
            name: "get_terminal_session_screen".into(),
            parameters: BTreeMap::from([("session_id".into(), json!(session)), ("wait_ms".into(), json!("15000"))]),
        })
    }

    pub fn matches_running(&self, call: &ToolCall, part: &MessagePart) -> bool {
        let Some(id) = param(call, "session_id") else { return false };
        terminal_value(part).is_some_and(|v| {
            v["state"] == "running"
                && v["sessionState"] == "running"
                && v["commandRunning"] == true
                && v["exitCode"].is_null()
                && v["sessionId"] == id
                && self.pending.values().any(|op| op.session.as_deref() == Some(id) && v["nodeId"] == op.node)
        })
    }

    /// A negative decision applies to the operation within this occurrence.
    /// Changing the destination, timeout or resource alias cannot renew it.
    pub fn decline(&mut self, request: &ToolCall) {
        if terminal_command(&request.name) && fresh(request) {
            if let Some(id) = operation(request) {
                self.declined.insert(id);
            }
        }
    }

    pub(super) fn guard(&self, id: &str, key: &str) -> Result<(), &'static str> {
        if self.declined.contains(id) {
            return Err("[permission_denied] 用户已拒绝本次任务中的这项操作。请停止该操作，不要改换设备重试。");
        }
        if self.pending.contains_key(id)
            || self.uncertain.contains(id)
            || self.pending.values().any(|p| !key.is_empty() && p.resource == key)
        {
            return Err("[moss_operation_pending] 原操作的结果待核实，未重复执行。请检查原会话或目标状态。");
        }
        if self.pending.len() >= MAX_BINDINGS {
            return Err("[moss_operation_pending] 未确认的命令过多，请先检查现有会话。");
        }
        if !self.bindings.contains_key(key) && self.bindings.len() >= MAX_BINDINGS {
            return Err("[invalid_arguments] 本次任务的资源数已达上限，请使用已有目标或分拆任务。");
        }
        Ok(())
    }

    pub(super) fn already_completed(&self, node: &str, id: &str, background: bool) -> bool {
        let settled = on_node(node, id);
        self.handed_off.contains(&settled) || background && self.last_settled.as_ref() == Some(&settled)
    }

    pub fn inherit(&mut self, call: &ToolCall, result: &MessagePart) {
        self.record(call, result);
        if !terminal_command(&call.name)
            || result.toolName.as_deref() != Some(call.name.as_str())
            || result.incomplete
            || result.kind != MessagePartKind::ToolResult
            || !result.attributes.get("status").is_some_and(|s| s == "success")
        {
            return;
        }
        let Some(r) = native_receipt(result) else { return };
        let Some(id) = operation(call) else { return };
        if terminal_value(result).is_some_and(|v| {
            v["nodeId"] == r.node && v["state"] == "completed" && v["timedOut"] == false && v["exitCode"] == 0
        }) {
            self.handed_off.insert(on_node(&r.node, &id));
        }
    }

    fn settle(&mut self, id: String, key: String, node: &str) {
        if self.bindings.len() < MAX_BINDINGS || self.bindings.contains_key(&key) {
            self.bindings.insert(key, node.to_owned());
        }
        self.last_settled = Some(on_node(node, &id));
        self.last_node = Some(node.to_owned());
    }

    pub fn allow_new_observation(&mut self) {
        self.last_settled = None;
    }

    pub fn context(&self) -> Value {
        json!({
            "terminalNode":self.bindings.get(""),
            "targets":self.bindings.iter().filter(|(key,_)| !key.is_empty())
                .map(|(key,node)| json!({"resource_key":alias(key),"nodeId":node})).collect::<Vec<_>>(),
            "unconfirmed":self.pending.values().map(|p| json!({
                "nodeId":p.node,"sessionId":p.session,
                "resource_key":(!p.resource.is_empty()).then(|| alias(&p.resource))
            })).collect::<Vec<_>>(),
        })
    }

    pub(super) fn binding(&self, key: &str) -> Option<&str> {
        self.bindings.get(key).map(String::as_str)
    }

    pub fn terminal_node(&self) -> Option<&str> {
        self.last_node.as_deref()
    }

    pub(super) fn verify_observation(&self, call: &ToolCall) -> Result<(), String> {
        let known = param(call, "session_id").is_some_and(|id| {
            self.pending
                .values()
                .any(|p| p.session.as_deref() == Some(id) && id.starts_with(&format!("terminal://{}/", p.node)))
        });
        if !known {
            return Err(
                "[invalid_session] 只能等待本次任务已登记的一次性命令，请使用原回执中的完整会话标识。".into()
            );
        }
        Ok(())
    }

    pub(super) fn key(&self, call: &ToolCall) -> Result<String, &'static str> {
        if let Some(alias_id) = param(call, "resource_key").filter(|s| s.starts_with("ref-")) {
            return self
                .bindings
                .keys()
                .chain(self.pending.values().map(|p| &p.resource))
                .find(|k| !k.is_empty() && alias(k) == alias_id)
                .cloned()
                .ok_or("[invalid_arguments] 这个资源代号不属于当前任务。");
        }
        resource(call)
    }

    /// Accept only completed, typed native terminal receipts. Inventory calls,
    /// free text, failed commands and browser/file results cannot select a shell.
    pub fn record(&mut self, call: &ToolCall, part: &MessagePart) {
        if part.incomplete
            || part.kind != MessagePartKind::ToolResult
            || part.toolName.as_deref() != Some(call.name.as_str())
        {
            return;
        }
        let success = part.attributes.get("status").is_some_and(|s| s == "success");
        if call.name == "get_terminal_session_screen" {
            if !success
                && call.parameters.contains_key("wait_ms")
                && (part.content.starts_with("[session_not_registered]")
                    || part.content.starts_with("[cleanup_unconfirmed]"))
            {
                for pending in self.pending.values_mut() {
                    if pending.session.is_some() && pending.session.as_deref() == param(call, "session_id") {
                        pending.session = None;
                    }
                }
            }
            if let Some(o) = terminal_value(part).filter(|_| success) {
                let session = o["sessionId"].as_str();
                if session.is_some()
                    && param(call, "session_id") == session
                    && call.parameters.contains_key("wait_ms")
                    && o["commandRunning"] == false
                    && o["sessionState"] == "closed"
                    && ((o["state"] == "completed" && o["exitCode"] == 0)
                        || (o["state"] == "nonzero_exit" && o["exitCode"].as_i64().is_some_and(|code| code != 0)))
                {
                    let ids = self
                        .pending
                        .iter()
                        .filter(|(_, p)| p.session.as_deref() == session && o["nodeId"] == p.node)
                        .map(|(id, _)| id.clone())
                        .collect::<Vec<_>>();
                    for id in ids {
                        let Some(pending) = self.pending.remove(&id) else { continue };
                        if o["state"] == "completed" && o["exitCode"] == 0 {
                            self.settle(id, pending.resource, &pending.node);
                        }
                    }
                }
            }
            return;
        }
        if !terminal_command(&call.name) {
            return;
        }
        let Some(receipt) = native_receipt(part) else { return };
        let key = receipt.resource;
        let Some(id) = operation(call) else { return };
        if self.in_flight.as_ref().is_some_and(|s| s.id != id || s.node != receipt.node) {
            return;
        }
        if !success {
            self.in_flight = None;
            if terminal_value(part).is_some_and(|v| {
                v["nodeId"] == receipt.node && v["state"] == "nonzero_exit" && v["timedOut"] == false
            }) {
                self.last_node = Some(receipt.node.clone());
            }
            if [
                "[device_timeout]",
                "[cleanup_unconfirmed]",
                "[ownership_unconfirmed]",
                "[invalid_peer_result]",
                "[device_error]",
                "[timeout]",
            ]
            .iter()
            .any(|code| part.content.starts_with(code))
            {
                self.pending.insert(id, Pending { node: receipt.node, session: None, resource: key });
            }
            return;
        }
        let Some(o) = terminal_value(part) else { return };
        let Some(node) =
            o["nodeId"].as_str().filter(|s| !s.is_empty() && s.len() <= 160 && !s.chars().any(char::is_control))
        else {
            return;
        };
        if receipt.node != node {
            return;
        }
        if o["state"] == "running" && o["timedOut"] == true && o["sessionState"] == "running" {
            self.in_flight = None;
            let session =
                o["sessionId"].as_str().filter(|s| s.starts_with(&format!("terminal://{node}/")) && s.len() <= 360);
            self.last_node = Some(node.to_owned());
            self.pending
                .insert(id, Pending { node: node.into(), session: session.map(str::to_owned), resource: key });
        } else if o["state"] == "completed" && o["timedOut"] == false && o["exitCode"] == 0 {
            self.in_flight = None;
            self.pending.remove(&id);
            if fresh(call) && !local_context(call) {
                self.settle(id, key, node);
            }
        }
    }
}

fn alias(key: &str) -> String {
    format!("ref-{}", key.chars().take(16).collect::<String>())
}
