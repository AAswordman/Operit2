//! Bind an explicit follow-up to the preceding host receipt, never to prose.
use super::{moss_tasks, ChatMessage, ChatMessageDisplayMode, MessagePartKind};
use operit_tools::runtime_support::MOSS_SCHEDULE_TOOL_NAME;
use serde_json::{json, Value};

pub(super) fn preceding_target(history: &[ChatMessage]) -> Option<Value> {
    let message = history.iter().rev().find(|row|
        row.displayMode != ChatMessageDisplayMode::HIDDEN_PLACEHOLDER)?;
    let extensions = &message.pluginExtensions;
    let Some(receipt) = extensions.get("host.moss.receipt") else {
        return moss_tasks::preceding_result(history);
    };
    if message.sender != "ai" || message.selectedVariantIndex != 0 || message.isVariantPreview
        || extensions.contains_key("host.moss.intervention")
        || extensions.contains_key("host.moss.schedule")
        || !matches!(receipt["status"].as_str(), Some("queued" | "running" | "resuming" | "paused" | "pausing"))
        || !ordinary(receipt)
    {
        return None;
    }
    let turn = extensions.get("host.moss.turn")?;
    let worker = receipt["worker"].as_str()?;
    let id = receipt["id"].as_str()?;
    let due = receipt["dueAt"].as_i64()?;
    if [worker, id].iter().any(|s| s.is_empty() || s.trim() != *s)
        || due <= 0 || receipt["title"].as_str()?.trim().is_empty()
        || turn["id"].as_str()?.trim().is_empty()
    {
        return None;
    }
    match turn["status"].as_str()? {
        "completed" | "empty" => check_tool_receipt(message, receipt)?,
        "settling" | "background" if turn["worker"] == worker && turn["userTimestamp"] == due
            && id == format!("turn-{}", message.timestamp) => {}
        _ => return None,
    }
    // Keep this disjoint from the completed-result shape used by revise.
    // Neither the displayed title nor a historical revision is a control argument.
    Some(json!({"activeReceipt":{"worker":worker, "id":id, "dueAt":due}}))
}

fn ordinary(row: &Value) -> bool {
    row["snapshot"] != true && row["externalAgent"].is_null()
        && row["plan"] != true && row["group"].is_null() && row["requestId"].is_null()
}

/// Direct native replies have no tool parts. For a model tool batch the host
/// retains the last receipt, so exclude ambiguous and multi-task admissions.
fn check_tool_receipt(message: &ChatMessage, receipt: &Value) -> Option<()> {
    if !message.parts.iter().any(|part| part.toolName.as_deref() == Some(MOSS_SCHEDULE_TOOL_NAME)) {
        return Some(());
    }
    let mut seen = false;
    for call in message.parts.iter().filter(|part| part.kind == MessagePartKind::ToolCall
        && part.toolName.as_deref() == Some(MOSS_SCHEDULE_TOOL_NAME))
    {
        if !call.isValidatedToolCall() { return None; }
        let command: Value = serde_json::from_str(call.toolParameters().ok()?.get("command")?).ok()?;
        match command["kind"].as_str()? {
            "list" | "snapshot" | "devices" | "node_settings" => continue,
            "run_now" | "append" | "append_current" | "resume" | "revise" if !seen => seen = true,
            _ => return None,
        }
        let mut results = message.parts.iter().filter(|p| p.kind == MessagePartKind::ToolResult
            && p.toolCallId == call.toolCallId && p.toolName == call.toolName);
        let result = results.next()?;
        if results.next().is_some() || result.incomplete || result.attributes.get("status")? != "success" {
            return None;
        }
        let payload: Value = serde_json::from_str(&result.content).ok()?;
        let [row] = payload["schedules"].as_array()?.as_slice() else { return None; };
        let bound = command["kind"] == "append_current" && row["pendingInput"] == true
            && row["revision"].is_string() && row["revision"] == receipt["revision"]
            && command.as_object()?.len() == 2 && command["text"].is_string();
        if !ordinary(row) || (!bound && command["id"] != receipt["id"])
            || command.get("worker").is_some_and(|worker| worker != &row["worker"])
            || command.get("dueAt").is_some_and(|due| due != &row["dueAt"])
            || command.pointer("/route/externalAgent").is_some_and(|agent| !agent.is_null())
            || ["worker", "id", "dueAt", "status"].iter().any(|key| row[*key] != receipt[*key])
        {
            return None;
        }
    }
    seen.then_some(())
}

#[cfg(test)]
#[path = "MossTaskFollowUpTests.rs"]
mod tests;
