//! Developer-only maintenance commands.
//!
//! These commands are intentionally separate from normal chat and sync flows.
//! They repair residue left by chat deletion during in-flight workspace state
//! transfers and allow bounded edits to the local usage ledger. Every mutation
//! is opt-in, transaction-wrapped and reports exactly what changed.

use crate::output::CoreCommandOutput;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_store::repository::DeveloperMaintenanceStore::{
    DeveloperMaintenanceStore, ResidueCleanupSelection, ResidueKind, UsageLedgerPatch,
};

/// Runs developer maintenance commands.
pub fn run_developer_command(
    application: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("residue") => run_residue_command(application, &args[1..], output),
        Some("usage") => run_usage_command(application, &args[1..], output),
        _ => {
            print_developer_usage(output);
            Ok(())
        }
    }
}

fn maintenance_store(application: &OperitApplication) -> Result<DeveloperMaintenanceStore, String> {
    let sqlite = application
        .hostManager
        .runtimeSqliteHost
        .clone()
        .ok_or("Developer maintenance requires runtime SQLite")?;
    Ok(DeveloperMaintenanceStore::new(sqlite))
}

fn run_residue_command(
    application: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let store = maintenance_store(application)?;
    match args.first().map(String::as_str) {
        Some("scan") if args.len() == 1 => {
            let report = store.scan()?;
            output.push_stdout_line(format!(
                "Residue scan (read-only): {} orphan row(s) across {} categories.",
                report.totalMatched,
                report.categories.len()
            ));
            for category in &report.categories {
                output.push_stdout_line(format!(
                    "  {}: {} row(s)",
                    category.kind.as_key(),
                    category.matched
                ));
            }
            output.setJsonStdout(serde_json::to_value(report).map_err(|e| e.to_string())?);
            Ok(())
        }
        Some("clean") => {
            let selection = parse_cleanup_selection(&args[1..])?;
            let report = store.clean(selection)?;
            output.push_stdout_line(format!(
                "Residue cleanup removed {} row(s) ({} matched).",
                report.totalRemoved, report.totalMatched
            ));
            for category in &report.categories {
                output.push_stdout_line(format!(
                    "  {}: {} removed / {} matched",
                    category.kind.as_key(),
                    category.removed,
                    category.matched
                ));
            }
            output.setJsonStdout(serde_json::to_value(report).map_err(|e| e.to_string())?);
            Ok(())
        }
        _ => {
            print_developer_usage(output);
            Ok(())
        }
    }
}

/// Parses `--all` or one or more `--<category>` flags. Defaults to all categories.
fn parse_cleanup_selection(args: &[String]) -> Result<ResidueCleanupSelection, String> {
    if args.is_empty() {
        return Ok(ResidueCleanupSelection::all());
    }
    let mut selection = ResidueCleanupSelection::default();
    for arg in args {
        match arg.as_str() {
            "--all" => return Ok(ResidueCleanupSelection::all()),
            "--usage-requests" => selection.usage_requests = true,
            "--sync-deletions" => selection.sync_deletions = true,
            "--chat-tombstones" => selection.chat_tombstones = true,
            "--chat-operations" => selection.chat_operations = true,
            other => return Err(format!("Unknown residue category flag: {other}")),
        }
    }
    if !selection.usage_requests
        && !selection.sync_deletions
        && !selection.chat_tombstones
        && !selection.chat_operations
    {
        return Err("No residue category selected".into());
    }
    let _ = ResidueKind::all(); // keep the category registry referenced for docs
    Ok(selection)
}

fn run_usage_command(
    application: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let store = maintenance_store(application)?;
    match args.first().map(String::as_str) {
        Some("list") if args.len() == 1 => {
            let rows = store.list_ledger()?;
            output.push_stdout_line(format!("Token usage ledger rows: {}", rows.len()));
            for (id, values) in &rows {
                output.push_stdout_line(format!(
                    "#{id} requests: {} — input: {} — cached: {} — cacheWrite: {} — totalInput: {} — output: {}",
                    values.request_count,
                    format_optional(values.uncached_input_tokens),
                    format_optional(values.cached_input_tokens),
                    format_optional(values.cache_write_tokens),
                    format_optional(values.total_input_tokens),
                    format_optional(values.output_tokens),
                ));
            }
            let json = rows
                .iter()
                .map(|(id, values)| serde_json::json!({ "id": id, "values": values }))
                .collect::<Vec<_>>();
            output.setJsonStdout(serde_json::Value::Array(json));
            Ok(())
        }
        Some("set") => {
            let (id, patch) = parse_usage_set(&args[1..])?;
            let edit = store.edit_ledger(id, patch)?;
            output.push_stdout_line(format!(
                "Ledger row #{id} updated: requests {} -> {}, output {} -> {}",
                edit.before.request_count,
                edit.after.request_count,
                format_optional(edit.before.output_tokens),
                format_optional(edit.after.output_tokens),
            ));
            output.setJsonStdout(serde_json::to_value(edit).map_err(|e| e.to_string())?);
            Ok(())
        }
        _ => {
            print_developer_usage(output);
            Ok(())
        }
    }
}

/// Parses `<id> --field <value> ...` into a bounded ledger patch.
fn parse_usage_set(args: &[String]) -> Result<(i64, UsageLedgerPatch), String> {
    let id_text = args
        .first()
        .ok_or("developer usage set requires a ledger row id")?;
    let id = id_text
        .parse::<i64>()
        .map_err(|_| "Ledger row id must be an integer")?;
    let mut patch = UsageLedgerPatch::default();
    let mut index = 1;
    while index < args.len() {
        let flag = args[index].as_str();
        let value_text = args
            .get(index + 1)
            .ok_or_else(|| format!("Missing value for {flag}"))?;
        let value = value_text
            .parse::<i64>()
            .map_err(|_| format!("Value for {flag} must be a non-negative integer"))?;
        match flag {
            "--requests" => patch.requestCount = Some(value),
            "--uncached-input" => patch.uncachedInputTokens = Some(value),
            "--cached-input" => patch.cachedInputTokens = Some(value),
            "--cache-write" => patch.cacheWriteTokens = Some(value),
            "--total-input" => patch.totalInputTokens = Some(value),
            "--output" => patch.outputTokens = Some(value),
            other => return Err(format!("Unknown usage field: {other}")),
        }
        index += 2;
    }
    patch.validate()?;
    Ok((id, patch))
}

fn format_optional(value: Option<i64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
}

fn print_developer_usage(output: &mut CoreCommandOutput) {
    let lines = vec![
        "operit2 developer residue scan  Read-only scan of chat-deletion residue.",
        "operit2 developer residue clean [--all|--usage-requests|--sync-deletions|--chat-tombstones|--chat-operations]  Remove residue in one transaction (defaults to --all).",
        "operit2 developer usage list  List editable token usage ledger rows.",
        "operit2 developer usage set <id> [--requests N] [--uncached-input N] [--cached-input N] [--cache-write N] [--total-input N] [--output N]",
    ];
    for line in &lines {
        output.push_stdout_line(line.to_string());
    }
    output.setJsonStdout(serde_json::json!({"usage": lines}));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn cleanup_selection_defaults_and_flags_are_explicit() {
        let selection = parse_cleanup_selection(&[]).unwrap();
        assert_eq!(selection, ResidueCleanupSelection::all());
        let selection = parse_cleanup_selection(&args(&["--chat-tombstones"])).unwrap();
        assert!(selection.chat_tombstones);
        assert!(!selection.usage_requests);
        assert!(parse_cleanup_selection(&args(&["--bogus"])).is_err());
    }

    #[test]
    fn usage_set_parses_and_validates_fields() {
        let (id, patch) = parse_usage_set(&args(&["42", "--output", "100", "--requests", "2"])).unwrap();
        assert_eq!(id, 42);
        assert_eq!(patch.outputTokens, Some(100));
        assert_eq!(patch.requestCount, Some(2));
        assert!(parse_usage_set(&args(&["42", "--output", "-1"])).is_err());
        assert!(parse_usage_set(&args(&["not-a-number", "--output", "1"])).is_err());
        assert!(parse_usage_set(&args(&["42"])).is_err());
    }
}
