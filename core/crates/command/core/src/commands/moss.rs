//! Local, headless equivalent of the MOSS extension panel. Neither remote
//! peers nor model tools can substitute a target identity or supply a raw RPC.
use crate::output::CoreCommandOutput;
use operit_runtime::core::{
    application::OperitApplication::OperitApplication, chat::ChatRuntimeSlot::ChatRuntimeSlot,
};
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use serde_json::{json, Value};

#[path = "moss_interests.rs"]
mod interests;

const HELP: &[&str] = &[
    "operit2 cli extension moss interest help",
    "operit2 cli extension moss recall <query>",
    "operit2 cli extension moss library <name> on <auto|node-id> <local-mcp-id|-> --yes",
    "operit2 cli extension moss library <name> off --yes",
    "operit2 cli extension moss group <name> <library1,library2|-> --yes",
    "operit2 cli extension moss search <library1,library2> <query>",
    "operit2 cli extension moss query <library:name|group:name> <query>",
    "operit2 cli extension moss module <id> <on|off> --yes",
    "operit2 cli extension moss learning <personal|projects> <on|off> --yes",
    "operit2 cli extension moss learning projects linked --yes",
    "operit2 cli extension moss explain <module|connector|toolpkg:package-id>",
    "operit2 extension moss inspect",
    "operit2 extension moss devices",
    "operit2 extension moss configure <connector> <on|off> <auto|node-id> <local-mcp-id|-> --yes",
    "operit2 extension moss probe <connector>",
    "operit2 extension moss query <connector> [input]",
    "Use - for no local server. Enabled bindings serve devices in this Space under their existing roles.",
];
const INVALID: &str = "Invalid operation. See operit2 extension moss help.";

fn toggle(value: &str) -> Result<bool, String> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(INVALID.into()),
    }
}

fn operation(args: &[&str], snapshot: &Value) -> Result<Value, String> {
    let revision = snapshot["revision"]
        .as_str()
        .ok_or("Missing MOSS revision")?;
    let id = args.get(1).ok_or(INVALID)?;
    if id.trim().is_empty() {
        return Err(INVALID.into());
    }
    match args {
        ["library", name, "on", target, server, "--yes"] => {
            let alias = format!("library:{name}");
            operation(&["configure", &alias, "on", target, server, "--yes"], snapshot)
        }
        ["library", name, "off", "--yes"] => {
            let alias = format!("library:{name}");
            operation(&["configure", &alias, "off", "auto", "-", "--yes"], snapshot)
        }
        ["group", name, ids, "--yes"] => {
            let members = if *ids == "-" { Vec::new() } else { ids.split(',').collect::<Vec<_>>() };
            Ok(json!({"action":"set_library_group","id":name,"libraries":members,"expectedRevision":revision}))
        }
        ["search", ids, query] => Ok(json!({"action":"search_libraries",
            "libraries":ids.split(',').collect::<Vec<_>>(),"input":query,"expectedRevision":revision})),
        ["learning", "personal" | "projects", "on" | "off", "--yes"]
        | ["learning", "projects", "linked", "--yes"] => Ok(json!({
            "action":"set_learning","source":id,"mode":args[2],"expectedRevision":revision
        })),
        ["module", id, flag, "--yes"] => Ok(json!({"action":"set_module","id":id,"enabled":toggle(flag)?,"expectedRevision":revision})),
        ["configure", _, flag, target, server, "--yes"]
            if !target.is_empty() && !server.is_empty() =>
        {
            let server = if *server == "-" { "" } else { server };
            Ok(
                json!({"action":"set_connector","id":id,"enabled":toggle(flag)?,
                "target":target,"server":server,"expectedRevision":revision}),
            )
        }
        ["explain", _] => Ok(json!({"action":"explain","id":id})),
        ["probe", _] => Ok(json!({"action":"probe","id":id,"expectedRevision":revision})),
        ["query", _] | ["query", _, _] => Ok(json!({"action":"run","id":id,
            "input":args.get(2).copied().unwrap_or(""),"expectedRevision":revision})),
        _ => Err(INVALID.into()),
    }
}

async fn dispatch(
    app: &OperitApplication,
    local: &str,
    mut command: Value,
) -> Result<Value, String> {
    command["nodeId"] = json!(local);
    command["kind"] = json!("extensions");
    let pending = {
        let mut holder = app.chatRuntimeHolder.lock().await;
        holder
            .getCore(ChatRuntimeSlot::MAIN)
            .manageMossNodeSettings(command)
    };
    pending.await
}

pub(super) async fn run(
    app: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let words = args.iter().map(String::as_str).collect::<Vec<_>>();
    let args = words.as_slice();
    if matches!(args, [] | ["help" | "-h" | "--help"]) {
        for line in HELP.iter().chain(interests::HELP) {
            output.push_stdout_line(*line);
        }
        output.setJsonStdout(json!({"usage": HELP.iter().chain(interests::HELP).collect::<Vec<_>>()}));
        return Ok(());
    }
    if matches!(args, ["interest"] | ["interest", "help" | "--help" | "-h"]) {
        for line in interests::HELP {
            output.push_stdout_line(*line);
        }
        output.setJsonStdout(json!({"usage":interests::HELP}));
        return Ok(());
    }
    let storage = app
        .hostManager
        .runtimeStorageHost
        .clone()
        .ok_or("Runtime storage is unavailable")?;
    let local = CoreNodeIdentityStore::new(storage).identity()?.nodeId;
    let memory = match args {
        ["interest", sub @ ..] => Some(interests::command(sub)?),
        ["recall", query] => Some(json!({"kind":"recall","query":query})),
        _ => None,
    };
    if let Some(request) = memory {
        let response = {
            let mut holder = app.chatRuntimeHolder.lock().await;
            holder.getCore(ChatRuntimeSlot::MAIN).manageLocalMossMemoryCommand(&local, request)?
        };
        if !output.isJsonMode() {
            output.push_stdout_line(serde_json::to_string_pretty(&response).map_err(|e| e.to_string())?);
        }
        output.setJsonStdout(response);
        return Ok(());
    }
    if !matches!(args, ["devices" | "inspect"] | ["explain" | "library" | "group" | "search" | "learning" | "module" | "configure" | "probe" | "query", ..]) {
        return Err(INVALID.into());
    }
    let current = dispatch(app, &local, json!({"action":"inspect"})).await?;
    if current["nodeId"] != local {
        return Err("MOSS identity changed.".into());
    }
    let value = match args {
        ["devices"] => json!({"nodeId":local,"devices":current["devices"]}),
        ["inspect"] => current,
        _ => dispatch(app, &local, operation(args, &current)?).await?,
    };
    if !output.isJsonMode() {
        output.push_stdout_line(serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?);
    }
    output.setJsonStdout(value);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moss_connectors_do_not_change_the_task_device_filter() {
        let state = json!({"revision":"v5","devices":[{"nodeId":"server"}]});
        for flag in ["on", "off"] {
            assert!(operation(&["select", "server", flag, "--yes"], &state).is_err());
        }
        assert!(HELP.iter().all(|line| !line.contains("moss select")));
        let binding = operation(&["configure", "open-watch-cinema", "on", "server", "-", "--yes"], &state).unwrap();
        assert_eq!(binding["target"], "server");
    }

    #[test]
    fn moss_cli_never_accepts_arbitrary_commands_or_stale_revision_arguments() {
        let state = json!({"revision":"local"});
        assert_eq!(
            operation(
                &["configure", "moss-memory", "on", "auto", "-", "--yes"],
                &state
            )
            .unwrap(),
            json!({"action":"set_connector","id":"moss-memory","enabled":true,"target":"auto",
                "server":"","expectedRevision":"local"})
        );
        assert!(operation(&["configure", "moss-memory", "on", "auto", "md"], &state).is_err());
        assert!(operation(&["run", "id", "raw"], &state).is_err());
        assert!(operation(&["query", "id", "q", "other-node"], &state).is_err());
        assert_eq!(
            operation(&["query", "id", "茶馆"], &state).unwrap()["input"],
            "茶馆"
        );
    }
}
