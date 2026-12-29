//! A local CLI uses the same structured commands as the MOSS tool. Explicit
//! mutation, expected versions and a separate read path keep automation safe.
use serde_json::{json, Value};

pub(super) const HELP:&[&str]=&[
    "operit2 cli extension moss interest list [query] [--offset N]",
    "operit2 cli extension moss interest read <id> [--offset N]",
    "operit2 cli extension moss interest review <id> [--at MS]",
    "operit2 cli extension moss interest compare <id> <temporary-conditions-json>",
    "operit2 cli extension moss interest create <id> <title> <reason> <conditions-json> --yes",
    "operit2 cli extension moss interest revise <id> <version> <reason> <conditions-json> --yes",
    "operit2 cli extension moss interest observe <id> <version> <variant> <source> <facts-json> [--at MS] [--expires MS] --yes",
    "operit2 cli extension moss interest withdraw <id> <version> <evidence-version> --yes",
    "operit2 cli extension moss interest <pause|resume|cancel|forget|offer> <id> <version> --yes",
    r#"Conditions: [{"key":"totalCNY","op":"lt","value":600},{"key":"offline","op":"eq","value":true}]"#,
    r#"Facts: {"totalCNY":579,"offline":true}. Use the same variant only for matching configurations."#,
    "Local to this identity and device. No automatic polling, notifications or external actions.",
];

const INVALID: &str = "Invalid arguments. See operit2 cli extension moss interest help.";

fn number(v: &str) -> Result<u64, String> {
    v.parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("Expected a positive version or time.".into())
}
fn typed(s: &str) -> Result<Value, String> {
    if s.len() > 16384 {
        return Err(INVALID.into());
    }
    serde_json::from_str(s).map_err(|_| "Expected valid JSON for conditions or facts.".into())
}

pub(super) fn command(args: &[&str]) -> Result<Value, String> {
    let mut value = match args {
        ["list"] => json!({}),
        ["list", query] if !query.starts_with("--") => json!({"query":query}),
        ["read" | "review", id] => json!({"id":id}),
        ["review", id, "--at", time] => json!({"id":id,"asOf":number(time)?}),
        ["compare", id, rules] => json!({"id":id,"overrides":typed(rules)?}),
        [prefix @ .., "--offset", n] if matches!(prefix, ["list"] | ["list", _] | ["read", _]) => {
            let mut value = command(prefix)?;
            value["offset"] = json!(n.parse::<usize>().map_err(|_| INVALID)?);
            return Ok(value);
        }
        ["create", id, title, reason, rules, "--yes"] => {
            json!({"id":id,"title":title,"reason":reason,"conditions":typed(rules)?})
        }
        ["revise", id, v, reason, rules, "--yes"] => {
            json!({"id":id,"version":number(v)?,"reason":reason,"conditions":typed(rules)?})
        }
        ["observe", id, v, variant, source, facts, times @ .., "--yes"] => {
            let mut value = json!({"id":id,"version":number(v)?,"variant":variant,"source":source,"facts":typed(facts)?});
            for param in times.chunks(2) {
                match param {
                    ["--at", time] if value.get("observedAt").is_none() => {
                        value["observedAt"] = json!(number(time)?)
                    }
                    ["--expires", time] if value.get("expiresAt").is_none() => {
                        value["expiresAt"] = json!(number(time)?)
                    }
                    _ => return Err(INVALID.into()),
                }
            }
            value
        }
        ["withdraw", id, v, proof, "--yes"] => {
            json!({"id":id,"version":number(v)?,"evidenceVersion":number(proof)?})
        }
        ["pause" | "resume" | "cancel" | "forget" | "offer", id, v, "--yes"] => {
            json!({"id":id,"version":number(v)?})
        }
        _ => return Err(INVALID.into()),
    };
    value["kind"] = json!("interest");
    value["action"] = json!(if args[0] == "compare" {
        "review"
    } else {
        args[0]
    });
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interest_commands_keep_revision_and_require_explicit_mutation() {
        assert!(command(&["pause", "pet", "1"]).is_err());
        assert!(command(&["cancel", "pet", "0", "--yes"]).is_err());
        assert!(command(&["read", "pet", "--yes"]).is_err());
        assert!(command(&[
            "observe", "pet", "1", "x", "list", "{}", "--at", "2", "--at", "5", "--yes"
        ])
        .is_err());
        assert_eq!(
            command(&["read", "pet", "--offset", "12"]).unwrap()["offset"],
            12
        );
        let o = command(&[
            "observe",
            "pet",
            "4",
            "v2",
            "invoice",
            r#"{"total":579}"#,
            "--expires",
            "42",
            "--at",
            "3",
            "--yes",
        ])
        .unwrap();
        assert_eq!(
            o,
            json!({"kind":"interest","action":"observe","id":"pet","version":4,"variant":"v2","source":"invoice",
          "facts":{"total":579},"observedAt":3,"expiresAt":42})
        );
    }
}
