//! Read-only discovery in the launching host’s current terminal profile.
use super::*;

pub(super) fn program(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

pub(crate) fn programs(text: &str) -> Result<Vec<String>, &'static str> {
    if text.len() > 520 {
        return Err(INVALID);
    }
    let mut names = Vec::new();
    for name in text.split(',').map(str::trim) {
        if !program(name) || names.len() == MAX_PROGRAMS {
            return Err(INVALID);
        }
        names.push(name.to_owned());
    }
    names.sort();
    names.dedup();
    Ok(names)
}

/// Only verified metadata may leave the private probe session.
pub(crate) struct ProgramCheck {
    pub platform: String,
    pub terminal: String,
    pub terminal_type: String,
    pub profile: String,
    pub schema: u32,
    pub revision: u64,
    pub present: bool,
}

/// This check runs inside the registered get_terminal_info tool and its normal
/// admission chain. Never pass the proposed command to another candidate.
pub(crate) fn inspect_programs(
    host: &dyn operit_host_api::TerminalHost,
    names: &[String],
) -> Result<ProgramCheck, String> {
    let settings = host.terminalProfileSettings().map_err(|_| UNVERIFIED)?;
    let selected = settings.profiles.iter().find(|p| p.id == settings.defaultProfileId).ok_or(UNVERIFIED)?;
    let command = check_command(&selected.terminalType, names)?;
    let name = format!("operit-check-{}", uuid::Uuid::new_v4());
    let session = host.createOrGetProfileSession(&name, &settings.defaultProfileId).map_err(|_| UNVERIFIED)?;
    if !session.isNewSession
        || session.sessionId.trim().is_empty()
        || session.sessionId.trim() != session.sessionId
        || session.sessionId.contains('\0')
    {
        return Err(UNVERIFIED.into());
    }
    // Never execute a probe in a profile that changed during launch.
    if session.sessionName != name
        || session.terminal != selected.terminal
        || session.terminalType != selected.terminalType
    {
        let _ = host.closeSession(&session.sessionId);
        return Err(UNVERIFIED.into());
    }
    // A private session, never the user's current shell or named executor.
    // The Host worker retains ownership through cleanup even on caller cancel.
    let reply = host.executeInSession(&session.sessionId, &command, 2500);
    let closed = host.closeSession(&session.sessionId).map_err(|_| UNVERIFIED)?;
    if !closed.success || closed.sessionId != session.sessionId {
        return Err(UNVERIFIED.into());
    }
    let reply = reply.map_err(|_| UNVERIFIED)?;
    if reply.timedOut
        || reply.exitCode != 0
        || reply.sessionId != session.sessionId
        || reply.terminal != session.terminal
        || reply.terminalType != session.terminalType
        || host.terminalProfileSettings().map_err(|_| UNVERIFIED)?.revision != settings.revision
    {
        return Err(UNVERIFIED.into());
    }
    Ok(ProgramCheck {
        platform: reply.platform,
        terminal: reply.terminal,
        terminal_type: reply.terminalType,
        profile: settings.defaultProfileId,
        schema: settings.schemaVersion,
        revision: settings.revision,
        present: parse_observation(&reply.output)?,
    })
}

pub(super) fn check_command(shell: &str, names: &[String]) -> Result<String, String> {
    if names.is_empty() || names.len() > MAX_PROGRAMS || !names.iter().all(|s| program(s)) {
        return Err(INVALID.into());
    }
    // Program names are strictly bounded ASCII literals. Neither shell emits
    // native paths or executes the command under inspection.
    match shell {
        "bash" | "zsh" | "shell" => {
            let checks = names
                .iter()
                .map(|name| format!("command -v '{name}' >/dev/null 2>&1"))
                .collect::<Vec<_>>()
                .join(" && ");
            Ok(format!("if {checks}; then printf '\\nOPERIT_PRESENT\\n'; else printf '\\nOPERIT_MISSING\\n'; fi"))
        }
        "powershell" => {
            let checks = names
                .iter()
                .map(|name| {
                    format!("(Get-Command -Name '{name}' -CommandType Application -ErrorAction SilentlyContinue)")
                })
                .collect::<Vec<_>>()
                .join(" -and ");
            Ok(format!(
                "if ({checks}) {{ Write-Output 'OPERIT_PRESENT' }} else {{ Write-Output 'OPERIT_MISSING' }}"
            ))
        }
        _ => Err(UNVERIFIED.into()),
    }
}

pub(super) fn parse_observation(output: &str) -> Result<bool, String> {
    let mut matches = output.lines().filter_map(|line| match line.trim() {
        "OPERIT_PRESENT" => Some(true),
        "OPERIT_MISSING" => Some(false),
        _ => None,
    });
    match (matches.next(), matches.next()) {
        (Some(value), None) => Ok(value),
        _ => Err(UNVERIFIED.into()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Available {
    Yes(u64),
    No,
    Unknown,
    Denied,
}

pub(super) fn probe_result(value: &Value, target: &str, names: &[String]) -> Available {
    if value["nodeId"] != target
        || value["checkedPrograms"] != json!(names)
        || value["defaultProfileId"].as_str().is_none_or(|s| s.trim().is_empty() || s.chars().any(char::is_control))
    {
        return Available::Unknown;
    }
    match (value["programsAvailable"].as_bool(), value["profileRevision"].as_u64()) {
        (Some(true), Some(rev)) => Available::Yes(rev),
        (Some(false), Some(_)) => Available::No,
        _ => Available::Unknown,
    }
}

pub(super) async fn inspect(
    handler: &AIToolHandler,
    directory: &Directory,
    node: &str,
    names: &[String],
) -> Available {
    let clock = handler.getContext().hostRuntimeTaskSchedulerHost;
    let now = || clock.as_ref().and_then(|clock| clock.monotonicTimeMillis().ok());
    let start = now();
    let mut source = "unverified";
    let result = inspect_inner(handler, directory, node, names, &mut source, &now).await;
    if let Some(trace) = current_trace() {
        let elapsed =
            start.zip(now()).map(|(a, b)| b.saturating_sub(a).to_string()).unwrap_or_else(|| "unknown".into());
        let fact = match result {
            Available::Yes(_) => "available",
            Available::No => "missing",
            Available::Unknown => "unverified",
            Available::Denied => "denied",
        };
        let hops =
            directory.routes.nodes.iter().find(|n| n.nodeId == node).and_then(|n| n.relayHops).unwrap_or_default();
        let local = node == directory.routes.currentNodeId;
        let count = names.len();
        let node = trace_key(node);
        let message = format!(
            "{trace} node={node} local={local} hops={hops} source={source} fact={fact} programCount={count} elapsedMs={elapsed}"
        );
        operit_util::AppLogger::AppLogger::i("MossProgramCheck", &message);
    }
    result
}

async fn inspect_inner(
    handler: &AIToolHandler,
    directory: &Directory,
    node: &str,
    names: &[String],
    source: &mut &'static str,
    now: impl Fn() -> Option<u64>,
) -> Available {
    let local = &directory.routes.currentNodeId;
    let revision = directory.features[node]["terminalRevision"].as_u64();
    let Some(slot) = directory.cache.inspection(local, node, revision, names) else {
        return Available::Unknown;
    };
    let _inspection = slot.lock().await;
    if let (Some(rev), Some(t)) = (revision, now()) {
        if let Some(found) = directory.cache.lookup(local, node, rev, names, t) {
            *source = "cache";
            return if found { Available::Yes(rev) } else { Available::No };
        }
    }
    let query = ToolCall {
        name: "get_terminal_info".into(),
        parameters: BTreeMap::from([
            ("node_id".into(), json!(node)),
            ("check_programs".into(), json!(names.join(","))),
            ("timeout_ms".into(), json!("4500")),
        ]),
    };
    // This is a bounded READ preflight, not a second task step. Never call
    // BackgroundRun::admit for the probe or replace the pending write.
    *source = "probe";
    let Ok(result) = crate::ToolExecutionManager::ToolExecutionManager::inspect_environment(handler, &query).await
    else {
        return Available::Unknown;
    };
    let [receipt] = result.as_slice() else { return Available::Unknown };
    if receipt.toolName != query.name {
        return Available::Unknown;
    }
    if !receipt.success || receipt.error.is_some() {
        return match receipt.error.as_deref() {
            Some(error)
                if error.starts_with("[permission_denied]")
                    || error == "AI tools are disabled."
                    || error == "User denied the tool execution." =>
            {
                Available::Denied
            }
            _ => Available::Unknown,
        };
    }
    let value = receipt.result.modelData().toBusinessValue();
    let observation = probe_result(&value, node, names);
    if let (Some(t), Some(revision)) = (now(), value["profileRevision"].as_u64()) {
        if matches!(observation, Available::Yes(_) | Available::No) {
            directory.cache.store(Observation {
                local: local.clone(),
                node: node.to_owned(),
                revision,
                programs: names.to_vec(),
                present: matches!(observation, Available::Yes(_)),
                at: t,
            });
        }
    }
    observation
}
