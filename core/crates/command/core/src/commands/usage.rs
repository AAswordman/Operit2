use crate::output::CoreCommandOutput;
use operit_model::BillingMode::BillingMode;
use operit_model::ModelConfigData::ProviderModelSummary;
use operit_model::ProviderQuota::{pricing_currency_code, UsageResetScope};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_store::repository::UsageStatisticsStore::{
    TokenStatsModel, TokenUsageRecord, UsageRequestRecord, UsageStatisticsStore,
};
use std::collections::BTreeMap;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UsagePricingModel {
    #[serde(flatten)]
    model: TokenStatsModel,
    source: &'static str,
    pricing_configured: bool,
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RequestCosts {
    requests: usize,
    priced_requests: usize,
    unpriced_requests: usize,
    retried_requests: usize,
    retry_attempts: u64,
    unreported_attempts: u64,
    totals_by_currency: BTreeMap<String, f64>,
}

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
pub async fn run_usage_command(
    application: &mut OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let store = UsageStatisticsStore::new(
        application.hostManager.runtimeStorageHost.clone().ok_or("Usage requires runtime storage")?,
        application.hostManager.runtimeSqliteHost.clone().ok_or("Usage requires runtime SQLite")?,
    );
    match args.first().map(String::as_str) {
        Some("summary") => print_summary(&store, parse_chat_filter(&args[1..])?, output).await,
        Some("records") => print_records(&store, parse_chat_filter(&args[1..])?, output).await,
        Some("requests") => print_requests(&store, &args[1..], output).await,
        Some("models") if args.len() == 1 => print_models(&store, application, output).await,
        Some("clear") if args.len() == 1 => clear_records(&store, output).await,
        Some("models" | "clear") => Err("usage models/clear accepts no arguments".to_string()),
        _ => {
            print_usage_usage(output);
            Ok(())
        }
    }
}

/// Prints captured request details, optionally scoped to a chat and limited to the newest rows.
async fn print_requests(
    store: &UsageStatisticsStore,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let mut chat_id = None;
    let mut limit = None;
    let mut index = 0;
    while index < args.len() {
        let value = args.get(index + 1).ok_or("usage: operit2 usage requests [--chat <chat-id>] [--limit <positive-number>]")?;
        match args[index].as_str() {
            "--chat" if chat_id.is_none() && !value.trim().is_empty() && !value.starts_with('-') => chat_id = Some(value.as_str()),
            "--limit" if limit.is_none() => {
                let parsed = value.parse::<usize>().map_err(|_| "limit must be a positive number")?;
                if parsed == 0 { return Err("limit must be a positive number".into()); }
                limit = Some(parsed);
            }
            _ => return Err("usage: operit2 usage requests [--chat <chat-id>] [--limit <positive-number>]".into()),
        }
        index += 2;
    }
    let mut records = match chat_id {
        Some(id) => store.getRequestRecordsByChat(id).await?,
        None => store.getAllRequestRecords().await?,
    };
    if let Some(limit) = limit {
        let remove = records.len().saturating_sub(limit);
        records.drain(..remove);
    }
    output.push_stdout_line(format!("Usage request records: {}", records.len()));
    for record in &records {
        output.push_stdout_line(serde_json::to_string(record).map_err(|error| error.to_string())?);
    }
    output.setJsonStdout(serde_json::to_value(&records).map_err(|error| error.to_string())?);
    Ok(())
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
async fn print_summary(
    store: &UsageStatisticsStore,
    chat_id: Option<&str>,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let (summary, costs) = match chat_id {
        Some(chat_id) => {
            let requests = store.getRequestRecordsByChat(chat_id).await?;
            (
                summarize_requests(chat_id, &requests),
                summarize_request_costs(&requests),
            )
        }
        None => (
            summarize_token_records(&store.getAllTokenUsageRecords().await?),
            summarize_request_costs(&store.getAllRequestRecords().await?),
        ),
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
    output.push_stdout_line(format!(
        "Recorded request costs: {} requests priced, {} without pricing",
        costs.priced_requests, costs.unpriced_requests
    ));
    for (currency, cost) in &costs.totals_by_currency {
        output.push_stdout_line(format!("Estimated cost ({currency}): {cost}"));
    }
    if costs.retried_requests > 0 {
        output.push_stdout_line(format!(
            "Retries: {} requests, {} additional attempts, {} attempts without server usage. Token and cost totals include received reports only; unreported attempts may also be billed.",
            costs.retried_requests, costs.retry_attempts, costs.unreported_attempts,
        ));
    }
    let mut value = serde_json::to_value(summary).map_err(|error| error.to_string())?;
    value["requestCosts"] = serde_json::to_value(costs).map_err(|error| error.to_string())?;
    output.setJsonStdout(value);
    Ok(())
}

/// Sums recorded cost snapshots by currency without repricing history or treating unknown costs as free.
fn summarize_request_costs(records: &[UsageRequestRecord]) -> RequestCosts {
    let mut costs = RequestCosts {
        requests: records.len(),
        ..RequestCosts::default()
    };
    for record in records {
        if let Some(usage) = &record.reportedUsage {
            if let (Some(attempts), Some(unreported)) = (
                usage.attemptCount.filter(|attempts| *attempts > 1), usage.unreportedAttemptCount,
            ) {
                costs.retried_requests += 1;
                costs.retry_attempts += u64::from(attempts - 1);
                costs.unreported_attempts += u64::from(unreported);
            }
        }
        let currency = record.currency.trim().to_ascii_uppercase();
        if currency.is_empty() {
            costs.unpriced_requests += 1;
        } else {
            costs.priced_requests += 1;
            *costs.totals_by_currency.entry(currency).or_default() += record.estimatedCost;
        }
    }
    costs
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
                    || usage.unreportedAttemptCount.is_some_and(|count| count > 0)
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
async fn print_records(
    store: &UsageStatisticsStore,
    chat_id: Option<&str>,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    if let Some(chat_id) = chat_id {
        let records = store.getRequestRecordsByChat(chat_id).await?;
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
    let records = store
        .getAllTokenUsageRecords()
        .await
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

/// Prints current resolved model pricing and separately identified imported ledger pricing.
async fn print_models(
    store: &UsageStatisticsStore,
    application: &OperitApplication,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let mut models = ModelConfigManager::withStorage(
        application
            .hostManager
            .runtimeStorageHost
            .clone()
            .expect("usage models requires runtime storage"),
    )
    .getAllModelSummaries()
    .await
    .map_err(|error| error.to_string())?
    .iter()
    .map(configured_pricing_model)
    .collect::<Vec<_>>();
    for model in store.getAllTokenStatsModels().await? {
        let pricing_configured = imported_pricing_configured(&model);
        models.push(UsagePricingModel {
            model,
            source: "IMPORTED_LEDGER",
            pricing_configured,
        });
    }
    print_pricing_models(&models, output)
}

/// Projects the same resolved pricing used by request settlement into the CLI ledger schema.
fn configured_pricing_model(summary: &ProviderModelSummary) -> UsagePricingModel {
    let pricing = summary.pricing.as_ref();
    UsagePricingModel {
        source: "CONFIGURED_MODEL",
        pricing_configured: pricing.is_some(),
        model: TokenStatsModel {
            configId: summary.providerId.clone(),
            provider: summary.providerTypeId.clone(),
            model: summary.modelId.clone(),
            billingMode: pricing.map(|p| match p.billingMode {
                BillingMode::TOKEN => "TOKEN".to_string(),
                BillingMode::COUNT => "COUNT".to_string(),
            }),
            currency: pricing.map(|p| pricing_currency_code(&p.currency).to_string()),
            inputPricePerMillion: pricing.map(|p| p.inputPricePerMillion),
            cachedInputPricePerMillion: pricing.and_then(|p| p.cachedInputPricePerMillion),
            cacheWritePricePerMillion: pricing.and_then(|p| p.cacheWritePricePerMillion),
            outputPricePerMillion: pricing.map(|p| p.outputPricePerMillion),
            pricePerRequest: pricing.map(|p| p.pricePerRequest),
        },
    }
}

/// Requires a currency and the rates needed by the imported row's explicit billing mode.
fn imported_pricing_configured(model: &TokenStatsModel) -> bool {
    model
        .currency
        .as_ref()
        .is_some_and(|currency| !currency.trim().is_empty())
        && match model.billingMode.as_deref() {
            Some("TOKEN") => {
                model.inputPricePerMillion.is_some() && model.outputPricePerMillion.is_some()
            }
            Some("COUNT") => model.pricePerRequest.is_some(),
            _ => false,
        }
}

/// Emits additive pricing metadata and actionable text for missing pricing, including an empty catalog.
fn print_pricing_models(
    models: &[UsagePricingModel],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    output.push_stdout_line(format!("Token pricing models: {}", models.len()));
    if models.is_empty() {
        output.push_stdout_line("No pricing configured. Add a provider model and set model profile-set <provider-id> <model-id> pricing <json|@vfs-file>.");
    }
    for model in models {
        output.push_stdout_line(format!("Source: {}", model.source));
        if model.pricing_configured {
            print_stats_model(&model.model, output);
        } else {
            output.push_stdout_line(format!(
                "{} / {} — config: {} — pricing not configured; set model profile-set <provider-id> <model-id> pricing <json|@vfs-file>",
                model.model.provider, model.model.model, model.model.configId
            ));
        }
    }
    output.setJsonStdout(serde_json::to_value(models).map_err(|error| error.to_string())?);
    Ok(())
}

/// Clears this device's token ledger and captured requests through the shared reset owner.
async fn clear_records(
    store: &UsageStatisticsStore,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    store
        .clearUsageStatistics(UsageResetScope::LOCAL_ONLY)
        .await?;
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
        "operit2 usage requests [--chat <chat-id>] [--limit <positive-number>]",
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
    use operit_model::ModelConfigData::{
        ModelCapabilities, ModelContextSpec, ModelPricing, PricingCurrency,
    };
    use operit_model::ModelThinking::ModelThinkingSpec;

    /// Builds two independent provider identities for testing resolved pricing projections.
    fn model_summary(provider_id: &str, pricing: Option<ModelPricing>) -> ProviderModelSummary {
        ProviderModelSummary {
            providerId: provider_id.into(),
            providerName: "Gateway".into(),
            providerTypeId: "OPENAI".into(),
            endpoint: "https://example.test".into(),
            modelId: "group/deepseek-flash".into(),
            pricing: pricing.clone(),
            capabilities: ModelCapabilities::default(),
            context: ModelContextSpec::default(),
            thinking: ModelThinkingSpec::default(),
            listedName: None,
            inheritedPricing: pricing,
            hasPricingOverride: false,
            providerPriceRate: None,
        }
    }

    /// Keeps token rates, cache rates, currency, and provider identity aligned with resolved configuration.
    #[test]
    fn configured_pricing_projects_resolved_rates_without_an_import() {
        let mut pricing = ModelPricing::token(2.0, Some(0.5), 4.0, PricingCurrency::USD);
        pricing.cacheWritePricePerMillion = Some(3.0);
        let first = configured_pricing_model(&model_summary("gateway-a", Some(pricing.clone())));
        pricing.inputPricePerMillion = 9.0;
        let second = configured_pricing_model(&model_summary("gateway-b", Some(pricing)));
        let value = serde_json::to_value(first).unwrap();
        assert_eq!(value["source"], "CONFIGURED_MODEL");
        assert_eq!(value["pricingConfigured"], true);
        assert_eq!(value["configId"], "gateway-a");
        assert_eq!(value["provider"], "OPENAI");
        assert_eq!(value["model"], "group/deepseek-flash");
        assert_eq!(value["billingMode"], "TOKEN");
        assert_eq!(value["currency"], "USD");
        assert_eq!(value["inputPricePerMillion"], 2.0);
        assert_eq!(value["cachedInputPricePerMillion"], 0.5);
        assert_eq!(value["cacheWritePricePerMillion"], 3.0);
        assert_eq!(value["outputPricePerMillion"], 4.0);
        assert_eq!(second.model.configId, "gateway-b");
        assert_eq!(second.model.inputPricePerMillion, Some(9.0));
    }

    /// Distinguishes explicit zero-cost per-request pricing from a model with no pricing.
    #[test]
    fn zero_price_count_billing_and_missing_pricing_remain_distinct() {
        let mut pricing = ModelPricing::token(0.0, None, 0.0, PricingCurrency::CNY);
        pricing.billingMode = BillingMode::COUNT;
        let priced = configured_pricing_model(&model_summary("gateway-a", Some(pricing)));
        assert!(priced.pricing_configured);
        assert_eq!(priced.model.billingMode.as_deref(), Some("COUNT"));
        assert_eq!(priced.model.pricePerRequest, Some(0.0));
        assert_eq!(priced.model.currency.as_deref(), Some("CNY"));

        let missing = configured_pricing_model(&model_summary("gateway-b", None));
        let mut output = CoreCommandOutput::new();
        print_pricing_models(&[missing], &mut output).unwrap();
        assert!(output.stdout.contains("pricing not configured"));
        output.setJsonMode(true);
        output.finalizeJson().unwrap();
        let values: serde_json::Value = serde_json::from_str(&output.stdout).unwrap();
        assert_eq!(values[0]["pricingConfigured"], false);
        assert!(values[0]["billingMode"].is_null());
        assert!(values[0]["currency"].is_null());
        assert!(values[0]["inputPricePerMillion"].is_null());
    }

    /// Gives empty installations an actionable human-readable hint while retaining the JSON array contract.
    #[test]
    fn empty_model_list_explains_missing_pricing() {
        let mut output = CoreCommandOutput::new();
        print_pricing_models(&[], &mut output).unwrap();
        assert!(output.stdout.contains("No pricing configured"));
        assert!(output.stdout.contains("profile-set"));
        output.setJsonMode(true);
        output.finalizeJson().unwrap();
        assert_eq!(output.stdout, "[]");
    }

    /// Keeps currencies separate, includes captured partial costs, and reports unknown estimates explicitly.
    #[test]
    fn cost_summary_separates_currencies_and_unpriced_requests() {
        let mut usd = request(100, 40, 20, "CHAT_RESPONSE", "COMPLETED");
        usd.currency = "USD".into();
        usd.estimatedCost = 0.25;
        let mut partial = request(30, 5, 4, "TOOL_RESULT_RESPONSE", "CANCELLED");
        partial.currency = "usd".into();
        partial.estimatedCost = 0.125;
        let mut cny = usd.clone();
        cny.currency = "CNY".into();
        cny.estimatedCost = 2.0;
        let mut free = usd.clone();
        free.estimatedCost = 0.0;
        let unknown = request(50, 0, 10, "CHAT_RESPONSE", "COMPLETED");
        let costs = summarize_request_costs(&[usd, partial, cny, free, unknown]);
        assert_eq!(
            serde_json::to_value(costs).unwrap(),
            serde_json::json!({
                "requests": 5, "pricedRequests": 4, "unpricedRequests": 1,
                "retriedRequests": 0, "retryAttempts": 0, "unreportedAttempts": 0,
                "totalsByCurrency": {"USD": 0.375, "CNY": 2.0},
            })
        );
        assert_eq!(
            serde_json::to_value(summarize_request_costs(&[])).unwrap(),
            serde_json::json!({
                "requests": 0, "pricedRequests": 0, "unpricedRequests": 0,
                "retriedRequests": 0, "retryAttempts": 0, "unreportedAttempts": 0,
                "totalsByCurrency": {},
            })
        );
    }

    /// Warns about retry charges even when every physical attempt lacks a usage report.
    #[test]
    fn retry_coverage_survives_missing_reports_and_marks_partial_totals() {
        let mut partial = request(100, 40, 20, "CHAT_RESPONSE", "COMPLETED");
        let usage = partial.reportedUsage.as_mut().unwrap();
        usage.attemptCount = Some(3);
        usage.unreportedAttemptCount = Some(1);
        let mut missing = request(0, 0, 0, "CHAT_RESPONSE", "FAILED");
        missing.reportedUsage = Some(operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot {
            attemptCount: Some(2), unreportedAttemptCount: Some(2), ..Default::default()
        });
        let records = [partial, missing];
        let costs = summarize_request_costs(&records);
        assert_eq!(costs.retried_requests, 2);
        assert_eq!(costs.retry_attempts, 3);
        assert_eq!(costs.unreported_attempts, 3);
        let summary = summarize_requests("chat-1", &records);
        assert_eq!(summary.total_input_tokens, 100);
        let coverage = summary.measurement_coverage.unwrap();
        assert_eq!(coverage.reported_requests, 1);
        assert_eq!(coverage.incomplete_requests, 1);
        assert_eq!(coverage.unreported_requests, 1);
    }

    /// Retains imported historical identities and marks incomplete rates as unconfigured.
    #[test]
    fn imported_prices_keep_their_provenance() {
        let mut model = configured_pricing_model(&model_summary("imported", None)).model;
        model.billingMode = Some("COUNT".into());
        model.currency = Some("USD".into());
        assert!(!imported_pricing_configured(&model));
        model.pricePerRequest = Some(0.0);
        assert!(imported_pricing_configured(&model));
        let imported = UsagePricingModel {
            model,
            source: "IMPORTED_LEDGER",
            pricing_configured: true,
        };
        let mut output = CoreCommandOutput::new();
        output.setJsonMode(true);
        print_pricing_models(&[imported], &mut output).unwrap();
        output.finalizeJson().unwrap();
        let values: serde_json::Value = serde_json::from_str(&output.stdout).unwrap();
        assert_eq!(values[0]["source"], "IMPORTED_LEDGER");
        assert_eq!(values[0]["configId"], "imported");
        assert_eq!(values[0]["pricePerRequest"], 0.0);
    }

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
