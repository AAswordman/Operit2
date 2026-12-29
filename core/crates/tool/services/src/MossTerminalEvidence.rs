//! Separate private execution receipts from shared conversation history.
use super::*;

pub(super) fn terminal_value(part: &MessagePart) -> Option<Value> {
    let value = part.attributes.get("model_content").unwrap_or(&part.content);
    let body = if part.attributes.get("status").is_some_and(|s| s == "error") {
        // ConversationMarkupManager prefixes failed structured receipts with
        // the native diagnostic. Never interpret shell output as a receipt.
        let (code, body) = value.split_once("\n\n")?;
        if !code.starts_with("[nonzero_exit]") && !code.starts_with("[timeout]") {
            return None;
        }
        body
    } else {
        value
    };
    serde_json::from_str(body).ok()
}

pub fn terminal_facts(part: &MessagePart) -> Value {
    let mut facts = json!({});
    if let Some(r) = native_receipt(part) {
        facts["nodeId"] = json!(r.node);
    }
    if let Some(v) = terminal_value(part) {
        for key in ["state", "sessionState", "exitCode", "timedOut", "commandRunning", "truncated", "nodeId"] {
            if v[key].is_boolean()
                || v[key].is_i64()
                || v[key].as_str().is_some_and(|s| s.len() <= 160 && !s.chars().any(char::is_control))
            {
                facts[key] = v[key].clone();
            }
        }
    }
    if part.attributes.get("status").is_some_and(|s| s == "error") {
        if let Some(code) = part
            .content
            .strip_prefix('[')
            .and_then(|s| s.split_once(']'))
            .map(|(code, _)| code)
            .filter(|s| program(s))
        {
            facts["code"] = json!(code);
        }
    }
    if part.attributes.contains_key(NOT_SENT) {
        facts["dispatched"] = json!(false);
    }
    facts
}

/// Used only for the MOSS assistant segment sent to shared chat history,
/// after native handoff and artifact processing. The original batch still
/// supplies the current model request and the executor's private trace.
pub fn project_history(parts: &mut [MessagePart]) {
    for part in parts {
        if !matches!(part.kind, MessagePartKind::ToolCall | MessagePartKind::ToolResult)
            || !part.toolName.as_deref().is_some_and(terminal_tool)
        {
            continue;
        }
        part.content =
            if part.kind == MessagePartKind::ToolResult { terminal_facts(part).to_string() } else { String::new() };
        if let Some(args) = &mut part.arguments {
            args.values.clear();
        }
        part.providerData = Default::default();
        part.attributes.retain(|name, _| {
            matches!(name.as_str(), "status" | NOT_SENT | crate::ToolExecutionManager::MOSS_TOOL_ELAPSED_MS)
        });
    }
}

pub fn is_running(part: &MessagePart) -> bool {
    part.toolName.as_deref().is_some_and(|n| terminal_command(n) || n == "get_terminal_session_screen")
        && terminal_value(part)
            .is_some_and(|v| v["state"] == "running" && (v["timedOut"] == true || v["commandRunning"] == true))
}

/// Link a verified delayed exit to its original launch in the executor's
/// private trace. Do not turn periodic screen reads into extra learned steps.
pub const OBSERVED_EXIT: &str = "moss_observed_exit";

pub fn observation_key(session: &str) -> String {
    digest(session)
}

pub fn attach_exits(parts: &mut [MessagePart], exits: &mut BTreeMap<String, i64>) {
    if exits.is_empty() {
        return;
    }
    for part in parts.iter_mut().rev() {
        if part.kind != MessagePartKind::ToolResult
            || part.incomplete
            || part.toolName.as_deref() != Some("execute_in_terminal_session")
            || !part.attributes.get("status").is_some_and(|s| s == "success")
            || part.attributes.contains_key(OBSERVED_EXIT)
        {
            continue;
        }
        let Some(route) = native_receipt(part) else { continue };
        let Some(value) = terminal_value(part) else { continue };
        if value["state"] != "running"
            || value["timedOut"] != true
            || value["sessionState"] != "running"
            || value["nodeId"] != route.node
        {
            continue;
        }
        let Some(id) =
            value["sessionId"].as_str().filter(|s| s.starts_with(&format!("terminal://{}/", route.node)))
        else {
            continue;
        };
        if let Some(code) = exits.remove(&observation_key(id)) {
            part.attributes.insert(OBSERVED_EXIT.to_owned(), code.to_string());
            if exits.is_empty() {
                break;
            }
        }
    }
}
