//! Offline activation edits operate on installation descriptors only.
use super::{text, MAX_METADATA_BYTES};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// A single descriptor replacement to commit through the owning Host.
pub type Update = Option<(String, Vec<u8>)>;

/// Identifies package records without opening any plugin source or resource.
pub fn is_record(name: &str) -> bool {
    name.strip_prefix("package-")
        .and_then(|s| s.strip_suffix(".json"))
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// Projects effective installations in startup order and changes only explicit activation flags.
pub fn process(
    records: BTreeMap<String, Vec<u8>>,
    request: &Value,
) -> Result<(Value, Update), String> {
    let change = match request["operation"].as_str() {
        Some("listRescuePlugins") => None,
        Some("setRescuePlugin") => Some((
            request["id"].as_str().ok_or("Missing plugin id")?,
            request["enabled"]
                .as_bool()
                .ok_or("Missing plugin activation state")?,
        )),
        _ => return Err("Invalid plugin maintenance operation".into()),
    };
    let mut selected = BTreeMap::new();
    for (path, bytes) in records {
        if bytes.len() as u64 > MAX_METADATA_BYTES {
            return Err(format!("Oversized plugin record: {path}"));
        }
        let record: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
        let id = record["id"].as_str().ok_or("Missing plugin identity")?;
        let scope = record["scope"].as_str().ok_or("Missing plugin scope")?;
        if id.trim().is_empty()
            || !matches!(scope, "space" | "device")
            || record["kind"] != "package"
            || record["schemaVersion"] != 1
            || record
                .get("files")
                .is_some_and(|v| !v.as_object().is_some_and(|m| m.is_empty()))
            || path
                != format!(
                    "runtime/extensions/{scope}/records/package-{:x}.json",
                    Sha256::digest(id.as_bytes())
                )
        {
            return Err(format!("Invalid or unsupported plugin record: {path}"));
        }
        // Device paths sort before space paths. The shared installation owns duplicate ids.
        selected.insert(id.to_owned(), (path, record));
    }
    let mut plugins = Vec::new();
    let mut update = None;
    for (id, (path, mut record)) in selected {
        let settings = &mut record["settings"];
        let builtin = settings["builtin"]
            .as_bool()
            .ok_or("Missing builtin flag")?;
        let mut enabled: Vec<String> =
            serde_json::from_value(settings["enabledNames"].clone()).map_err(text)?;
        let mut disabled: Vec<String> =
            serde_json::from_value(settings["disabledNames"].clone()).map_err(text)?;
        if let Some((_, on)) = change.filter(|(target, _)| *target == id) {
            let members: Vec<String> =
                serde_json::from_value(settings["members"].clone()).map_err(text)?;
            enabled.retain(|name| {
                name.trim() != id && (on || !members.iter().any(|m| m == name.trim()))
            });
            disabled.retain(|name| name.trim() != id);
            if on {
                enabled.push(id.clone());
            } else {
                disabled.push(id.clone());
            }
            settings["enabledNames"] = json!(enabled);
            settings["disabledNames"] = json!(disabled);
            update = Some((path, serde_json::to_vec(&record).map_err(text)?));
        }
        let state = if enabled.iter().any(|name| name.trim() == id) {
            Some(true)
        } else if !builtin || disabled.iter().any(|name| name.trim() == id) {
            Some(false)
        } else {
            None
        };
        plugins.push(json!({"id":id,"scope":record["scope"],"builtin":builtin,"enabled":state}));
    }
    if change.is_some() && update.is_none() {
        return Err("Plugin is no longer installed".into());
    }
    Ok((json!({"plugins":plugins}), update))
}
