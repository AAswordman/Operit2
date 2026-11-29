use crate::output::CoreCommandOutput;
use operit_model::ProviderQuota::UsageResetScope;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_store::repository::UsageStatisticsStore::{
    TokenStatsModel, TokenUsageRecord, UsageRequestRecord, UsageStatisticsStore,
};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UsageSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    measurement_coverage: Option<UsageMeasurementCoverage>,
    records: usize,
    requests: i64,
    uncached_input_tokens: i64,
    cached_input_tokens: i64,
    cache_write_tokens: i64,
    total_input_tokens: i64,
    output_tokens: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    chat_id: Option<String>,
}

/// Reports requests whose server usage is absent or incomplete instead of implying zero usage.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UsageMeasurementCoverage {
    reported_requests: usize,
    unreported_requests: usize,
    incomplete_requests: usize,
}

/// Runs token usage commands.
pub fn run_usage_command(
    _application: &mut OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("summary") => print_summary(parse_chat_filter(&args[1..])?, output),
        Some("records") => print_records(parse_chat_filter(&args[1..])?, output),
        Some("models") if args.len() == 1 => print_models(output),
        Some("clear") if args.len() == 1 => clear_records(output),
        Some("models" | "clear") => Err("usage models/clear accepts no arguments".to_string()),
        _ => {
            print_usage_usage(output);
            Ok(())
        }
    }
}

/// Parses the optional chat scope without silently ignoring invalid arguments.
fn parse_chat_filter(args: &[String]) -> Result<Option<&str>, String> {
    match args {
        [] => Ok(None),
        [flag, chat_id]
            if flag == "--chat" && !chat_id.trim().is_empty() && !chat_id.starts_with('-') =>
        {
            Ok(Some(chat_id.as_str()))
        }
        _ => Err("usage: operit2 usage <summary|records> [--chat <chat-id>]".to_string()),
    }
}

/// Prints aggregate token usage.
fn print_summary(chat_id: Option<&str>, output: &mut CoreCommandOutput) -> Result<(), String> {
    let store = UsageStatisticsStore::new();
    let summary = match chat_id {
        Some(chat_id) => summarize_requests(chat_id, &store.getRequestRecordsByChat(chat_id)?),
        None => summarize_token_records(&store.getAllTokenUsageRecords()?),
    };
    if let Some(chat_id) = &summary.chat_id {
        output.push_stdout_line(format!("Chat: {chat_id}"));
    }
    output.push_stdout_line(format!("Records: {}", summary.records));
    output.push_stdout_line(format!("Requests: {}", summary.requests));
    output.push_stdout_line(format!(
        "Uncached input tokens: {}",
        summary.uncached_input_tokens
    ));
    output.push_stdout_line(format!(
        "Cached input tokens: {}",
        summary.cached_input_tokens
    ));
    output.push_stdout_line(format!(
        "Cache write tokens: {}",
        summary.cache_write_tokens
    ));
    output.push_stdout_line(format!(
        "Total input tokens: {}",
        summary.total_input_tokens
    ));
    output.push_stdout_line(format!("Output tokens: {}", summary.output_tokens));
    if let Some(coverage) = &summary.measurement_coverage {
        output.push_stdout_line(format!(
            "Server usage: {} reported requests, {} unreported, {} incomplete reports",
            coverage.reported_requests, coverage.unreported_requests, coverage.incomplete_requests,
        ));
    }
    output.setJsonStdout(serde_json::to_value(summary).map_err(|error| error.to_string())?);
    Ok(())
}

/// Aggregates the existing global ledger while retaining its nullable token semantics.
fn summarize_token_records(records: &[TokenUsageRecord]) -> UsageSummary {
    UsageSummary {
        measurement_coverage: None,
        records: records.len(),
        requests: records.iter().map(|r| r.requestCount).sum(),
        uncached_input_tokens: records.iter().filter_map(|r| r.uncachedInputTokens).sum(),
        cached_input_tokens: records.iter().filter_map(|r| r.cachedInputTokens).sum(),
        cache_write_tokens: records.iter().filter_map(|r| r.cacheWriteTokens).sum(),
        total_input_tokens: records.iter().filter_map(|r| r.totalInputTokens).sum(),
        output_tokens: records.iter().filter_map(|r| r.outputTokens).sum(),
        chat_id: None,
    }
}

/// Aggregates all captured requests for one chat, including partial failed or cancelled usage.
fn summarize_requests(chat_id: &str, records: &[UsageRequestRecord]) -> UsageSummary {
    let reports = records.iter().filter_map(|record| record.reportedUsage.as_ref())
        .filter(|usage| usage.has_known_fields()).collect::<Vec<_>>();
    UsageSummary {
        measurement_coverage: Some(UsageMeasurementCoverage {
            reported_requests: reports.len(),
            unreported_requests: records.len() - reports.len(),
            incomplete_requests: reports.iter().filter(|usage|
                usage.totalInputTokens.is_none() || usage.cachedInputTokens.is_none()
                    || usage.uncachedInputTokens.is_none() || usage.billed_output_tokens().is_none()
            ).count(),
        }),
        records: records.len(),
        requests: records.len() as i64,
        uncached_input_tokens: reports.iter().filter_map(|r| r.uncachedInputTokens).sum(),
        cached_input_tokens: reports.iter().filter_map(|r| r.cachedInputTokens).sum(),
        cache_write_tokens: reports.iter().filter_map(|r| r.billed_cache_write_tokens()).sum(),
        total_input_tokens: reports.iter().filter_map(|r| r.totalInputTokens).sum(),
        output_tokens: reports.iter().filter_map(|r| r.billed_output_tokens()).sum(),
        chat_id: Some(chat_id.to_string()),
    }
}

/// Prints token usage records.
fn print_records(chat_id: Option<&str>, output: &mut CoreCommandOutput) -> Result<(), String> {
    if let Some(chat_id) = chat_id {
        let records = UsageStatisticsStore::new().getRequestRecordsByChat(chat_id)?;
        output.push_stdout_line(format!("Chat: {chat_id}"));
        output.push_stdout_line(format!("Usage request records: {}", records.len()));
        for record in &records {
            let reported = record.reportedUsage.as_ref();
            output.push_stdout_line(format!(
                "#{} {} / {} — chat: {} — source: {:?} — status: {:?} — reported input: {} — cached: {} — output: {}",
                record.id, record.provider, record.modelName, chat_id, record.source,
                record.status,
                format_optional_i64(reported.and_then(|usage| usage.totalInputTokens)),
                format_optional_i64(reported.and_then(|usage| usage.cachedInputTokens)),
                format_optional_i64(reported.and_then(|usage| usage.billed_output_tokens()))
            ));
        }
        output.setJsonStdout(serde_json::to_value(&records).map_err(|error| error.to_string())?);
        return Ok(());
    }
    let records = UsageStatisticsStore::new()
        .getAllTokenUsageRecords()
        .map_err(|e| e.to_string())?;
    let values = records
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    output.push_stdout_line(format!("Token usage records: {}", records.len()));
    for record in &records {
        print_usage_record(record, output);
    }
    output.setJsonStdout(serde_json::Value::Array(values));
    Ok(())
}

/// Prints token pricing models.
fn print_models(output: &mut CoreCommandOutput) -> Result<(), String> {
    let models = UsageStatisticsStore::new()
        .getAllTokenStatsModels()
        .map_err(|e| e.to_string())?;
    let values = models
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    output.push_stdout_line(format!("Token pricing models: {}", models.len()));
    for model in &models {
        print_stats_model(model, output);
    }
    output.setJsonStdout(serde_json::Value::Array(values));
    Ok(())
}

/// Clears this device's token ledger and captured requests through the shared reset owner.
fn clear_records(output: &mut CoreCommandOutput) -> Result<(), String> {
    UsageStatisticsStore::new().clearUsageStatistics(UsageResetScope::LOCAL_ONLY)?;
    output.push_stdout_line("Local token usage records and captured request records cleared.");
    output.setJsonStdout(serde_json::json!({
        "clearedTokenUsageRecords": true,
        "clearedRequestRecords": true,
        "scope": "LOCAL_ONLY",
    }));
    Ok(())
}

/// Prints one token usage record as a compact ledger line.
fn print_usage_record(record: &TokenUsageRecord, output: &mut CoreCommandOutput) {
    output.push_stdout_line(format!(
        "#{} {} / {} — requests: {} — input: {} — cached: {} — output: {}",
        record.id,
        record.provider,
        record.model,
        record.requestCount,
        format_optional_i64(record.totalInputTokens),
        format_optional_i64(record.cachedInputTokens),
        format_optional_i64(record.outputTokens)
    ));
}

/// Prints one token pricing model as a compact ledger line.
fn print_stats_model(model: &TokenStatsModel, output: &mut CoreCommandOutput) {
    output.push_stdout_line(format!(
        "{} / {} — config: {} — billing: {} — currency: {} — input: {} — cached: {} — write: {} — output: {} — request: {}",
        model.provider,
        model.model,
        model.configId,
        format_optional_string(model.billingMode.as_ref()),
        format_optional_string(model.currency.as_ref()),
        format_optional_f64(model.inputPricePerMillion),
        format_optional_f64(model.cachedInputPricePerMillion),
        format_optional_f64(model.cacheWritePricePerMillion),
        format_optional_f64(model.outputPricePerMillion),
        format_optional_f64(model.pricePerRequest)
    ));
}

/// Formats an optional integer for CLI text.
fn format_optional_i64(value: Option<i64>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "-".to_string(),
    }
}

/// Formats an optional float for CLI text.
fn format_optional_f64(value: Option<f64>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "-".to_string(),
    }
}

/// Formats an optional string for CLI text.
fn format_optional_string(value: Option<&String>) -> String {
    match value {
        Some(value) => value.clone(),
        None => "-".to_string(),
    }
}

/// Prints token usage command usage.
fn print_usage_usage(output: &mut CoreCommandOutput) {
    let lines = vec![
        "operit2 usage summary [--chat <chat-id>]",
        "operit2 usage records [--chat <chat-id>]",
        "operit2 usage models",
        "operit2 usage clear",
    ];
    for line in &lines {
        output.push_stdout_line(line);
    }
    output.setJsonStdout(serde_json::json!({"usage": lines}));
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Builds captured request fixtures with explicit chat, source, status, and token accounting.
    fn request(
        input: i64,
        cached: i64,
        output: i64,
        source: &str,
        status: &str,
    ) -> UsageRequestRecord {
        serde_json::from_value(serde_json::json!({
            "id": "request-1", "createdAtMs": 10,
            "providerModel": "OPENAI:test", "provider": "OPENAI", "modelName": "test",
            "functionType": "CHAT", "source": source, "chatId": "chat-1",
            "inputTokens": input, "cachedInputTokens": cached, "outputTokens": output,
            "cacheWriteTokens": 7, "status": status,
            "reportedUsage": {
                "totalInputTokens": input, "uncachedInputTokens": (input - cached).max(0),
                "cachedInputTokens": cached, "cacheWriteTokens": 7, "outputTokens": output,
                "reasoningIncludedInOutput": true, "cacheWriteSeparateBilling": true,
            },
        }))
        .unwrap()
    }

    /// Rejects malformed scopes so a mistyped chat filter cannot silently query global usage.
    #[test]
    fn chat_filter_requires_one_nonempty_id() {
        assert_eq!(parse_chat_filter(&[]).unwrap(), None);
        let valid = vec!["--chat".into(), "chat-1".into()];
        assert_eq!(parse_chat_filter(&valid).unwrap(), Some("chat-1"));
        for args in [
            vec!["--chat"],
            vec!["--chat", ""],
            vec!["--chat", " "],
            vec!["--chat", "--json"],
            vec!["--chat", "chat-1", "--chat", "chat-2"],
            vec!["--unknown", "chat-1"],
            vec!["chat-1"],
        ] {
            let args = args.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(parse_chat_filter(&args).is_err(), "accepted {args:?}");
        }
    }

    /// Counts each captured request once and retains reported usage from cancelled or failed requests.
    #[test]
    fn chat_summary_includes_partial_usage_and_clamps_uncached_per_request() {
        let records = vec![
            request(100, 40, 20, "CHAT_RESPONSE", "COMPLETED"),
            request(30, 5, 4, "TOOL_RESULT_RESPONSE", "CANCELLED"),
            request(10, 12, 0, "SUMMARY_GENERATION", "FAILED"),
            request(0, 0, 0, "TITLE_GENERATION", "FAILED"),
        ];
        let summary = serde_json::to_value(summarize_requests("chat-1", &records)).unwrap();
        assert_eq!(
            summary,
            serde_json::json!({
                "chatId": "chat-1", "records": 4, "requests": 4,
                "measurementCoverage": {"reportedRequests": 4, "unreportedRequests": 0, "incompleteRequests": 0},
                "uncachedInputTokens": 85, "cachedInputTokens": 57,
                "cacheWriteTokens": 28, "totalInputTokens": 140, "outputTokens": 24,
            })
        );
    }

    /// Returns an explicit scoped zero for chats with no captured requests.
    #[test]
    fn empty_chat_summary_stays_scoped() {
        let summary = serde_json::to_value(summarize_requests("missing", &[])).unwrap();
        assert_eq!(
            summary,
            serde_json::json!({
                "chatId": "missing", "records": 0, "requests": 0,
                "measurementCoverage": {"reportedRequests": 0, "unreportedRequests": 0, "incompleteRequests": 0},
                "uncachedInputTokens": 0, "cachedInputTokens": 0,
                "cacheWriteTokens": 0, "totalInputTokens": 0, "outputTokens": 0,
            })
        );
    }

    /// Keeps legacy estimates and absent cache details outside measured token totals.
    #[test]
    fn chat_summary_excludes_estimates_and_exposes_incomplete_reports() {
        let mut estimated = request(10000, 9999, 100, "CHAT_RESPONSE", "COMPLETED");
        estimated.reportedUsage = None;
        let mut partial = request(80, 70, 20, "CHAT_RESPONSE", "COMPLETED");
        let usage = partial.reportedUsage.as_mut().unwrap();
        usage.cachedInputTokens = None;
        usage.uncachedInputTokens = None;
        let value = serde_json::to_value(summarize_requests("chat-1", &[estimated, partial])).unwrap();
        assert_eq!(value["totalInputTokens"], 80);
        assert_eq!(value["cachedInputTokens"], 0);
        assert_eq!(value["uncachedInputTokens"], 0);
        assert_eq!(value["outputTokens"], 20);
        assert_eq!(value["measurementCoverage"], serde_json::json!({
            "reportedRequests": 1, "unreportedRequests": 1, "incompleteRequests": 1,
        }));
    }

    /// Preserves the global summary schema, imported request counts, and nullable ledger values.
    #[test]
    fn global_summary_keeps_ledger_contract() {
        let records = vec![TokenUsageRecord {
            id: 1,
            importKey: Some("op1".into()),
            occurredAtMs: None,
            configId: "config".into(),
            provider: "OPENAI".into(),
            model: "test".into(),
            requestCount: 5,
            uncachedInputTokens: None,
            cachedInputTokens: Some(12),
            cacheWriteTokens: None,
            totalInputTokens: Some(30),
            outputTokens: Some(4),
        }];
        let summary = serde_json::to_value(summarize_token_records(&records)).unwrap();
        assert_eq!(
            summary,
            serde_json::json!({
                "records": 1, "requests": 5, "uncachedInputTokens": 0,
                "cachedInputTokens": 12, "cacheWriteTokens": 0,
                "totalInputTokens": 30, "outputTokens": 4,
            })
        );
    }
}
