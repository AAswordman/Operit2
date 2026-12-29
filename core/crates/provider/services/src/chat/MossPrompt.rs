//! Deterministic presentation of already authorised Moss context. Selection,
//! sharing, expiry and the memory budget belong to the runtime memory service.
use super::*;

const RUNTIME_SUFFIX: &str = "mossRuntimeSuffix";

fn path_order(path: &str) -> (u8, &str) {
    let priority = match path.split('/').next() {
        Some("persona") => 0,
        Some("human" | "preferences") => 1,
        Some("devices" | "routes" | "current" | "pending") => 3,
        _ => 2,
    };
    (priority, path)
}

/// The memory service ranks candidates to fill its budget. Emit that exact
/// selection in a stable order, with transient routing observations last.
pub(super) fn ordered_memory(memory: &str) -> Result<String, AiServiceError> {
    if memory.is_empty() { return Ok(String::new()); }
    let invalid = || AiServiceError::RequestFailed("Invalid Moss memory context.".into());
    let (instruction, notes) = memory.rsplit_once('\n').ok_or_else(invalid)?;
    let mut notes: Value = serde_json::from_str(notes).map_err(|_| invalid())?;
    let entries = notes.get_mut("memory").and_then(Value::as_array_mut).ok_or_else(invalid)?;
    if !entries.iter().all(|entry| entry["path"].is_string()) { return Err(invalid()); }
    entries.sort_by(|a, b| path_order(a["path"].as_str().expect("validated path"))
        .cmp(&path_order(b["path"].as_str().expect("validated path"))));
    let paths = notes.get_mut("morePaths").and_then(Value::as_array_mut).ok_or_else(invalid)?;
    if !paths.iter().all(Value::is_string) { return Err(invalid()); }
    paths.sort_by(|a, b| path_order(a.as_str().expect("validated path"))
        .cmp(&path_order(b.as_str().expect("validated path"))));
    Ok(format!("{instruction}\n{notes}"))
}

/// No topology lookup here. Reachability and permission decisions still
/// require a native tool result. Only the executing host and model are stated.
pub(super) fn set_runtime(
    history: &mut [PromptTurn], config: &ResolvedModelConfig, host: Option<&str>, guidance: &str,
) -> bool {
    let Some(system) = history.iter_mut().find(|turn| turn.kind == PromptTurnKind::SYSTEM) else {
        return false;
    };
    let mut identity = json!({"model": config.modelId, "maxContextTokens": config.context.maxContextTokens});
    if let Some(host) = host { identity["host"] = json!(host); }
    let suffix = format!("\n\nCurrent Moss runtime (read-only)\n{identity}\n{guidance}");
    if let Some(previous) = system.metadata.get(RUNTIME_SUFFIX).and_then(Value::as_str) {
        if previous == suffix || !system.content.ends_with(previous) { return false; }
        system.content.truncate(system.content.len() - previous.len());
    }
    system.content.push_str(&suffix);
    system.metadata.insert(RUNTIME_SUFFIX.into(), Value::String(suffix));
    true
}

pub(super) fn remove_runtime(turn: &mut PromptTurn) {
    if let Some(Value::String(suffix)) = turn.metadata.remove(RUNTIME_SUFFIX) {
        if turn.content.ends_with(&suffix) { turn.content.truncate(turn.content.len() - suffix.len()); }
    }
}

/// Split using explicit source boundaries, never by matching the user's words.
pub(super) fn sections(turn: &PromptTurn) -> (&str, &str, &str) {
    let text = turn.content.as_str();
    let runtime = turn.metadata.get(RUNTIME_SUFFIX).and_then(Value::as_str)
        .filter(|suffix| text.ends_with(*suffix)).unwrap_or("");
    let stable = &text[..text.len() - runtime.len()];
    let offset = turn.metadata.get(MEMORY_OFFSET).and_then(Value::as_u64)
        .map(|value| value as usize).filter(|&i| stable.is_char_boundary(i));
    // The memory service's instructions and data disclaimer are stable.
    // Only the final JSON line counts against the selected note budget.
    let payload = offset.and_then(|start| stable[start..].rfind('\n').map(|i| start + i + 1));
    let (base, memory) = stable.split_at(payload.unwrap_or(stable.len()));
    (base, memory, runtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_and_versions_survive_sorting_without_moving_device_state_to_the_front() {
        let a = json!({"path":"routes/browser","text":"node","version":8});
        let b = json!({"path":"persona","text":"您好","version":2});
        let render = |entries: Value, paths: Value| ordered_memory(&format!(
            "rules\n{}", json!({"memory":entries,"morePaths":paths})
        )).unwrap();
        let left = render(json!([a,b]), json!(["devices/x", "projects/x"]));
        let right = render(json!([b,a]), json!(["projects/x", "devices/x"]));
        assert_eq!(left, right);
        assert!(left.find("persona").unwrap() < left.find("routes/browser").unwrap());
        assert!(left.contains("\"version\":8"));
    }
}
