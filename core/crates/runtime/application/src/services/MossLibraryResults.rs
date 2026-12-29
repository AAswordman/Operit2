//! One coverage row per requested collection, even if it did not answer.
//! Never use absence of a result as proof of a negative fact.
use super::*;
use sha2::{Digest, Sha256};

pub(super) fn availability(
    state: &RuntimeCoreNodeRouteState,
    binding: &Binding,
) -> Option<&'static str> {
    let selected = state
        .nodes
        .iter()
        .filter(|node| binding.target == "auto" || node.nodeId == binding.target);
    let mut eligible = false;
    for node in selected {
        if node.nodeId == state.currentNodeId && binding.server.is_empty() {
            continue;
        }
        if node.canExecute || node.nodeId == state.currentNodeId {
            eligible = true;
            if node.reachable {
                return None;
            }
        }
    }
    Some(if eligible {
        "offline"
    } else {
        "not_authorized_or_unbound"
    })
}

pub(super) fn classify_error(error: &str) -> &'static str {
    match error {
        CHANGED => "grant_changed",
        MISSING => "unbound",
        _ => "unavailable",
    }
}

// A service may return plain text or an explicit response envelope. Only an
// actual empty result set proves a completed search with zero matches.
fn shape(text: &str) -> &'static str {
    if text.ends_with('…') || text.ends_with("… [已截断]") {
        return "truncated";
    }
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        if value["truncated"] == true {
            return "truncated";
        }
        if value.as_array().is_some_and(Vec::is_empty)
            || value
                .get("matches")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
        {
            return "empty";
        }
    }
    "answered"
}

pub(super) fn collect(
    answers: BTreeMap<String, Result<Value, &'static str>>,
    current: impl Fn(&str, &str) -> bool,
) -> Value {
    let mut coverage = Vec::new();
    let mut results: Vec<Value> = Vec::new();
    let mut seen = BTreeMap::<String, usize>::new();
    let mut complete = true;
    for (alias, answer) in answers {
        let fail = |reason: &str| json!({"library":alias,"status":reason});
        let reply = match answer {
            Err(reason) => {
                complete = false;
                coverage.push(fail(reason));
                continue;
            }
            Ok(value) => value,
        };
        let (Some(node), Some(text), Some(revision)) = (
            reply["nodeId"].as_str(),
            reply["text"].as_str(),
            reply["revision"].as_str(),
        ) else {
            complete = false;
            coverage.push(fail("invalid_response"));
            continue;
        };
        if !current(&alias, node) {
            complete = false;
            coverage.push(fail("grant_changed"));
            continue;
        }
        let status = shape(text);
        let mut row =
            json!({"library":alias,"nodeId":node,"status":status,"bindingRevision":revision});
        if status == "truncated" {
            complete = false;
        }
        if status != "empty" {
            let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
            let index = *seen.entry(digest.clone()).or_insert_with(|| {
                let next = results.len();
                results.push(json!({"text":text,"contentDigest":digest,"libraries":[]}));
                next
            });
            results[index]["libraries"]
                .as_array_mut()
                .expect("initialized list")
                .push(json!(alias));
            row["resultIndex"] = json!(index);
        }
        coverage.push(row);
    }
    json!({"scope":"selected_libraries","complete":complete,"coverage":coverage,"results":results})
}
