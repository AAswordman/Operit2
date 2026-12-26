#![allow(non_camel_case_types, non_snake_case)]

use serde::{Deserialize, Serialize};

use crate::ModelConfigData::ApiProviderType;

/// Classifies how a provider's remaining capacity or usage cost is billed and tracked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuotaAccountKind {
    BALANCE,
    SUBSCRIPTION,
    LOCAL_COMPUTE,
    UNSUPPORTED,
}

impl Default for QuotaAccountKind {
    fn default() -> Self {
        Self::UNSUPPORTED
    }
}

/// Identifies the rolling reset cadence or ledger category of one quota window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuotaWindowKind {
    HOUR_5,
    DAY_1,
    DAY_7,
    MONTH,
    BALANCE,
    TOTAL,
    CUSTOM,
}

impl Default for QuotaWindowKind {
    fn default() -> Self {
        Self::CUSTOM
    }
}

/// Reports the latest probe status for one provider profile or pooled API key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuotaProbeStatus {
    OK,
    UNSUPPORTED,
    UNAUTHORIZED,
    ERROR,
    STALE,
}

impl Default for QuotaProbeStatus {
    fn default() -> Self {
        Self::STALE
    }
}

/// Selects the explicit remote balance or quota wire protocol without implicit fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderBalanceProtocol {
    AUTO,
    DEEPSEEK_BALANCE,
    OPENROUTER_KEY,
    OPENROUTER_CREDITS,
    ZHIPU_CODING_PLAN,
    ZHIPU_ACCOUNT_REPORT,
    MINIMAX_TOKEN_PLAN,
    MOONSHOT_BALANCE,
    KIMI_CODING_USAGES,
    SILICONFLOW_USER_INFO,
    CODEX_WHAM_USAGE,
    SUB2API_USAGE,
    NEW_API_TOKEN,
    OPENAI_LEGACY_BILLING,
    CUSTOM_HTTP_JSON,
    LOCAL_COMPUTE,
    /// The allowance is read through a ToolPkg AI provider's `usage` hook.
    TOOLPKG_PLUGIN,
    UNSUPPORTED,
}

impl Default for ProviderBalanceProtocol {
    fn default() -> Self {
        Self::AUTO
    }
}

/// What came of one vendor daily check-in (签到), modelled after Magpie's check-in outcomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderCheckinOutcome {
    /// Checked in now and the credits were granted.
    CLAIMED,
    /// Today's was already in, here or in the vendor's app.
    DONE,
    /// The account cannot take part.
    INELIGIBLE,
    /// No check-in event is running now.
    INACTIVE,
    /// The vendor wants a captcha; the user checks in in its own app.
    CAPTCHA,
    /// The vendor refuses every client but its own app for this check-in.
    OWN_APP,
    /// No answer; asked again later.
    FAILED,
}

impl Default for ProviderCheckinOutcome {
    fn default() -> Self {
        Self::FAILED
    }
}

impl ProviderCheckinOutcome {
    /// Whether the outcome settles the vendor's day (asked again only after that day turns).
    pub fn settlesDay(&self) -> bool {
        !matches!(self, Self::FAILED | Self::INACTIVE)
    }
}

/// What came of one provider's check-in on one vendor day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderCheckinRecord {
    #[serde(default)]
    pub providerId: String,
    /// The vendor day the check-in counts in ("YYYY-MM-DD", UTC+8).
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub atMs: i64,
    pub outcome: ProviderCheckinOutcome,
    #[serde(default)]
    pub credit: Option<f64>,
    #[serde(default)]
    pub streak: Option<i64>,
    #[serde(default)]
    pub message: Option<String>,
    /// When this answer must be checked again even on the same day.
    #[serde(default)]
    pub untilMs: Option<i64>,
    #[serde(default)]
    pub tries: u32,
}

/// A provider's check-in support, automatic switch, and today's answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderCheckinState {
    #[serde(default)]
    pub providerId: String,
    /// The active plugin declares a `checkin` hook.
    pub supportsCheckin: bool,
    /// Whether Core presses the vendor's check-in once a vendor day by itself.
    pub autoEnabled: bool,
    #[serde(default)]
    pub last: Option<ProviderCheckinRecord>,
}

/// Defines whether clearing usage history affects only this node or the entire Space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsageResetScope {
    LOCAL_ONLY,
    ALL_DEVICES_IN_SPACE,
}

impl Default for UsageResetScope {
    fn default() -> Self {
        Self::LOCAL_ONLY
    }
}

/// Captures the terminal execution outcome of a single LLM request attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsageRequestStatus {
    COMPLETED,
    CANCELLED,
    FAILED,
}

impl Default for UsageRequestStatus {
    fn default() -> Self {
        Self::COMPLETED
    }
}

/// Represents one cyclical quota window or ledger limit modelled after Magpie's `QuotaWindow`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: QuotaWindowKind,
    #[serde(default)]
    pub display: String,
    #[serde(default)]
    pub used: Option<f64>,
    #[serde(default)]
    pub remaining: Option<f64>,
    #[serde(default)]
    pub limit: Option<f64>,
    #[serde(default)]
    pub usedPercent: Option<f64>,
    #[serde(default)]
    pub unlimited: bool,
    #[serde(default)]
    pub resetsAtMs: Option<i64>,
    #[serde(default)]
    pub resetSecs: Option<i64>,
    #[serde(default)]
    pub spanLabel: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    /// Using the window up doesn't stop the account: credits held apart from the plan
    /// (a vendor's extra credits, on-demand spending past the allowance).
    #[serde(default)]
    pub aside: bool,
    /// When the soonest credits left in the window are lost, apart from its reset
    /// (packages that end on their own day).
    #[serde(default)]
    pub runsOutAtMs: Option<i64>,
    /// How many, in `unit`, are lost then.
    #[serde(default)]
    pub runsOut: Option<f64>,
    /// What is left, in `unit`, of a wallet with no total to take a share of (a prepaid
    /// balance): no share is told, and a window with it and no count is a text row.
    #[serde(default)]
    pub balance: Option<f64>,
}

/// Represents normalized currency or credit balance fields returned by pay-as-you-go providers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuotaBalanceBreakdown {
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub totalBalance: Option<f64>,
    #[serde(default)]
    pub cashBalance: Option<f64>,
    #[serde(default)]
    pub grantedBalance: Option<f64>,
    #[serde(default)]
    pub usedAmount: Option<f64>,
    #[serde(default)]
    pub dailyUsed: Option<f64>,
    #[serde(default)]
    pub monthlyUsed: Option<f64>,
    #[serde(default)]
    pub isAvailable: bool,
    #[serde(default)]
    pub isFreeTier: bool,
}

/// Sanitized balance/window snapshot for one enabled key in a provider pool without raw secrets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyQuotaSnapshot {
    #[serde(default)]
    pub keyId: String,
    #[serde(default)]
    pub keyName: Option<String>,
    #[serde(default)]
    pub keyFingerprint: String,
    #[serde(default)]
    pub isEnabled: bool,
    #[serde(default)]
    pub status: QuotaProbeStatus,
    #[serde(default)]
    pub balance: Option<QuotaBalanceBreakdown>,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub asOfMs: i64,
}

/// Sanitized balance and rolling quota snapshot for one provider profile across a Space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderQuotaSnapshot {
    #[serde(default)]
    pub providerId: String,
    #[serde(default)]
    pub providerName: String,
    pub providerType: ApiProviderType,
    #[serde(default)]
    pub providerTypeId: String,
    #[serde(default)]
    pub accountKind: QuotaAccountKind,
    #[serde(default)]
    pub protocol: ProviderBalanceProtocol,
    #[serde(default)]
    pub status: QuotaProbeStatus,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub accountLabel: Option<String>,
    #[serde(default)]
    pub balance: Option<QuotaBalanceBreakdown>,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
    #[serde(default)]
    pub keySnapshots: Vec<KeyQuotaSnapshot>,
    #[serde(default)]
    pub consoleUrl: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub held: bool,
    #[serde(default)]
    pub asOfMs: i64,
    #[serde(default)]
    pub probedByNodeId: String,
    #[serde(default)]
    pub probedByDeviceName: String,
}

/// Per-provider balance probe configuration and preferred Space execution node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderQuotaProbeConfig {
    #[serde(default)]
    pub providerId: String,
    #[serde(default)]
    pub protocol: ProviderBalanceProtocol,
    #[serde(default)]
    pub customPath: Option<String>,
    #[serde(default)]
    pub customAmountJsonPath: Option<String>,
    #[serde(default)]
    pub customCurrencyJsonPath: Option<String>,
    #[serde(default)]
    pub customCurrency: Option<String>,
    #[serde(default)]
    pub preferredProbeNodeId: Option<String>,
}

/// User-defined spending cap for providers without public key-queryable balance APIs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderLocalBudget {
    #[serde(default)]
    pub providerId: String,
    #[serde(default)]
    pub monthlyBudget: f64,
    #[serde(default)]
    pub totalBudget: Option<f64>,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub resetDayOfMonth: u8,
    #[serde(default)]
    pub alertThresholdPercent: f64,
    #[serde(default)]
    pub updatedAtMs: i64,
}

/// Combined Space-synced quota center state read by the Settings Usage & Quota dashboard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderQuotaCenterState {
    #[serde(default)]
    pub snapshots: Vec<ProviderQuotaSnapshot>,
    #[serde(default)]
    pub budgets: Vec<ProviderLocalBudget>,
    #[serde(default)]
    pub probeConfigs: Vec<ProviderQuotaProbeConfig>,
    #[serde(default)]
    pub checkins: Vec<ProviderCheckinState>,
}

/// Normalized local balance/key probe response produced by `operit-providers`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderQuotaProbeOutcome {
    pub accountKind: QuotaAccountKind,
    pub protocol: ProviderBalanceProtocol,
    pub status: QuotaProbeStatus,
    pub plan: Option<String>,
    pub accountLabel: Option<String>,
    pub balance: Option<QuotaBalanceBreakdown>,
    pub windows: Vec<QuotaWindow>,
    pub consoleUrl: Option<String>,
    pub error: Option<String>,
}

/// Masks a secret token into a non-sensitive display fingerprint (`sk-...1234`).
pub fn mask_api_key_fingerprint(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        let tail: String = chars[chars.len().saturating_sub(2)..].iter().collect();
        return format!("***{tail}");
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}...{tail}")
}

/// Returns the canonical ISO currency code for one configured model pricing rule.
pub fn pricing_currency_code(currency: &crate::ModelConfigData::PricingCurrency) -> &'static str {
    match currency {
        crate::ModelConfigData::PricingCurrency::CNY => "CNY",
        crate::ModelConfigData::PricingCurrency::USD => "USD",
    }
}

/// Computes estimated request cost in the model's declared pricing currency.
pub fn calculate_model_cost(
    pricing: &crate::ModelConfigData::ModelPricing,
    input_tokens: i64,
    cached_input_tokens: i64,
    cache_write_tokens: i64,
    output_tokens: i64,
) -> f64 {
    match pricing.billingMode {
        crate::BillingMode::BillingMode::COUNT => pricing.pricePerRequest.max(0.0),
        crate::BillingMode::BillingMode::TOKEN => {
            let safe_input = input_tokens.max(0) as f64;
            let safe_cached = cached_input_tokens.max(0) as f64;
            let safe_write = cache_write_tokens.max(0) as f64;
            let safe_output = output_tokens.max(0) as f64;
            let uncached_input = (safe_input - safe_cached).max(0.0);
            let input_cost = uncached_input * pricing.inputPricePerMillion.max(0.0) / 1_000_000.0;
            let cached_cost = safe_cached
                * pricing
                    .cachedInputPricePerMillion
                    .unwrap_or(pricing.inputPricePerMillion)
                    .max(0.0)
                / 1_000_000.0;
            let write_cost =
                safe_write * pricing.cacheWritePricePerMillion.unwrap_or(0.0).max(0.0) / 1_000_000.0;
            let output_cost = safe_output * pricing.outputPricePerMillion.max(0.0) / 1_000_000.0;
            input_cost + cached_cost + write_cost + output_cost
        }
    }
}

/// Parses `"HH:MM"` or `"24:00"` into minutes from midnight (`0..=1440`).
pub fn parse_rate_window_clock(raw: &str) -> Option<i32> {
    let (h, m) = raw.trim().split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().all(|b| b.is_ascii_digit()) || !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hh: i32 = h.parse().ok()?;
    let mm: i32 = m.parse().ok()?;
    if hh > 24 || mm > 59 {
        return None;
    }
    let minutes = hh * 60 + mm;
    (minutes <= 1440).then_some(minutes)
}

/// Validates Magpie-compatible billing rate windows (up to 8 windows, 0 < rate <= 1000).
pub fn validate_rate_windows(
    windows: &[crate::ModelConfigData::ProviderRateWindow],
) -> Result<(), String> {
    if windows.len() > 8 {
        return Err("at most 8 rate windows".to_string());
    }
    for (index, window) in windows.iter().enumerate() {
        let start = parse_rate_window_clock(&window.start).ok_or_else(|| {
            format!("rate window {}: invalid start time {}", index + 1, window.start)
        })?;
        let end = parse_rate_window_clock(&window.end).ok_or_else(|| {
            format!("rate window {}: invalid end time {}", index + 1, window.end)
        })?;
        if start == 1440 {
            return Err(format!("rate window {}: start cannot be 24:00", index + 1));
        }
        if start == end {
            return Err(format!(
                "rate window {}: start and end cannot both be {}",
                index + 1,
                window.start
            ));
        }
        if window.days.iter().any(|&day| !(0..=6).contains(&day)) {
            return Err(format!("rate window {}: weekday must be 0..=6", index + 1));
        }
        if window.models.iter().any(|model| model.trim().is_empty()) {
            return Err(format!(
                "rate window {}: model filter cannot be empty",
                index + 1
            ));
        }
        if !window.rate.is_finite() || window.rate <= 0.0 || window.rate > 1000.0 {
            return Err(format!(
                "rate window {}: rate must be between 0 and 1000",
                index + 1
            ));
        }
        if (window.rate * 1000.0 - (window.rate * 1000.0).round()).abs() > 1e-6 {
            return Err(format!(
                "rate window {}: rate has at most 3 decimals",
                index + 1
            ));
        }
    }
    Ok(())
}

/// Returns the matching time-window rate at `at_local` for `model_id`, or `0.0` outside windows.
pub fn rate_at_model<Tz: chrono::TimeZone>(
    windows: &[crate::ModelConfigData::ProviderRateWindow],
    model_id: &str,
    at_local: chrono::DateTime<Tz>,
) -> f64 {
    use chrono::{Datelike, Timelike};
    if windows.is_empty() {
        return 0.0;
    }
    let minutes = (at_local.hour() * 60 + at_local.minute()) as i32;
    let weekday = at_local.weekday().num_days_from_sunday() as i32;
    let target = model_id.trim();
    for window in windows {
        if !window.models.is_empty()
            && !window.models.iter().any(|id| id.trim() == target)
        {
            continue;
        }
        let Some(start) = parse_rate_window_clock(&window.start) else {
            continue;
        };
        let Some(end) = parse_rate_window_clock(&window.end) else {
            continue;
        };
        if start == end || !window.rate.is_finite() || window.rate <= 0.0 {
            continue;
        }
        let mut effective_day = weekday;
        let in_span = if start < end {
            minutes >= start && minutes < end
        } else {
            let matched = minutes >= start || minutes < end;
            if matched && minutes < end {
                effective_day = (weekday + 6) % 7;
            }
            matched
        };
        if !in_span || (!window.days.is_empty() && !window.days.contains(&effective_day)) {
            continue;
        }
        return window.rate;
    }
    0.0
}

/// Multiplies every component of one model pricing rule by `factor`.
pub fn scale_model_pricing(
    pricing: &crate::ModelConfigData::ModelPricing,
    factor: f64,
) -> crate::ModelConfigData::ModelPricing {
    let mult = if factor.is_finite() && factor >= 0.0 {
        factor
    } else {
        1.0
    };
    crate::ModelConfigData::ModelPricing {
        billingMode: pricing.billingMode.clone(),
        inputPricePerMillion: pricing.inputPricePerMillion * mult,
        cachedInputPricePerMillion: pricing.cachedInputPricePerMillion.map(|v| v * mult),
        cacheWritePricePerMillion: pricing.cacheWritePricePerMillion.map(|v| v * mult),
        outputPricePerMillion: pricing.outputPricePerMillion * mult,
        pricePerRequest: pricing.pricePerRequest * mult,
        currency: pricing.currency.clone(),
    }
}

/// Resolves effective model pricing following Magpie precedence:
/// - Custom per-model override ignores provider `priceRate`, and is scaled only by matching `rateWindows`.
/// - Catalog / `models.dev` / listed default scales by `(provider_price_rate ?? 1.0) * window_rate`.
pub fn resolve_effective_model_pricing(
    base_pricing: Option<&crate::ModelConfigData::ModelPricing>,
    pricing_from_override: bool,
    provider_price_rate: Option<f64>,
    rate_windows: &[crate::ModelConfigData::ProviderRateWindow],
    model_id: &str,
    at_local: Option<chrono::DateTime<chrono::Local>>,
) -> Option<crate::ModelConfigData::ModelPricing> {
    let base = base_pricing?;
    let rate_factor = if pricing_from_override {
        1.0
    } else {
        provider_price_rate
            .filter(|rate| rate.is_finite() && *rate >= 0.0)
            .unwrap_or(1.0)
    };
    let window_factor = at_local
        .map(|local| {
            let w = rate_at_model(rate_windows, model_id, local);
            if w > 0.0 { w } else { 1.0 }
        })
        .unwrap_or(1.0);
    Some(scale_model_pricing(base, rate_factor * window_factor))
}

/// Resolves effective model pricing against the current local clock.
pub fn resolve_effective_model_pricing_now(
    config: &crate::ModelConfigData::ResolvedModelConfig,
) -> Option<crate::ModelConfigData::ModelPricing> {
    resolve_configured_pricing_at(config, chrono::Local::now())
}

/// Applies the catalog's declared schedule to the inherited model price.
fn resolve_configured_pricing_at(
    config: &crate::ModelConfigData::ResolvedModelConfig,
    at: chrono::DateTime<chrono::Local>,
) -> Option<crate::ModelConfigData::ModelPricing> {
    let official_rate = if config.pricingFromOverride {
        1.0
    } else {
        crate::ModelCatalog::ModelCatalog::pricingSchedule(&config.apiProviderTypeId)
            .map_or(1.0, |schedule| {
                schedule.rateAt(&config.apiEndpoint, &config.modelId, at)
            })
    };
    resolve_effective_model_pricing(
        config.pricing.as_ref(),
        config.pricingFromOverride,
        config.priceRate,
        &config.rateWindows,
        &config.modelId,
        Some(at),
    )
    .map(|pricing| scale_model_pricing(&pricing, official_rate))
}

impl crate::ModelConfigData::OfficialPricingSchedule {
    /// Matches the catalog's HTTPS origin without accepting relay hosts or custom ports.
    pub fn matchesEndpoint(&self, endpoint: &str) -> bool {
        let Some((scheme, rest)) = endpoint.trim().split_once("://") else {
            return false;
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        scheme.eq_ignore_ascii_case("https")
            && (authority.eq_ignore_ascii_case(&self.endpointHost)
                || authority
                    .strip_suffix(":443")
                    .is_some_and(|host| host.eq_ignore_ascii_case(&self.endpointHost)))
    }

    /// Evaluates the declared windows in their own timezone and excludes catalog dates.
    fn rateAt(&self, endpoint: &str, modelId: &str, at: chrono::DateTime<chrono::Local>) -> f64 {
        if !self.matchesEndpoint(endpoint) {
            return 1.0;
        }
        let offset = chrono::FixedOffset::east_opt(self.utcOffsetMinutes * 60)
            .expect("catalog timezone must be valid");
        let local = at.with_timezone(&offset);
        if self.excludedDates.contains(&local.format("%Y-%m-%d").to_string()) {
            return 1.0;
        }
        let rate = rate_at_model(&self.rateWindows, modelId, local);
        if rate > 0.0 { rate } else { 1.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModelConfigData::{ModelPricing, PricingCurrency, ProviderRateWindow};
    use chrono::TimeZone;

    #[test]
    fn rate_window_handles_midnight_crossing_and_weekday_rollback() {
        let windows = vec![ProviderRateWindow {
            days: vec![5], // Friday night 22:00 -> Saturday 06:00
            start: "22:00".to_string(),
            end: "06:00".to_string(),
            rate: 0.5,
            models: vec!["deepseek-chat".to_string()],
        }];
        let sat_0200 = chrono::Local
            .with_ymd_and_hms(2026, 12, 12, 2, 0, 0) // Saturday 2026-12-12
            .single()
            .unwrap();
        assert_eq!(rate_at_model(&windows, "deepseek-chat", sat_0200), 0.5);
        assert_eq!(rate_at_model(&windows, "other-model", sat_0200), 0.0);

        let sun_0200 = chrono::Local
            .with_ymd_and_hms(2026, 12, 13, 2, 0, 0) // Sunday 2026-12-13 (Saturday night)
            .single()
            .unwrap();
        assert_eq!(rate_at_model(&windows, "deepseek-chat", sun_0200), 0.0);
    }

    /// Verifies that schedule evaluation depends only on the declared catalog fields.
    #[test]
    fn pricing_schedule_uses_declared_timezone_models_and_excluded_dates() {
        use crate::ModelConfigData::OfficialPricingSchedule;
        let schedule = OfficialPricingSchedule {
            endpointHost: "vendor.example".into(),
            utcOffsetMinutes: -210,
            rateWindows: vec![ProviderRateWindow {
                days: vec![3],
                start: "09:30".into(),
                end: "10:30".into(),
                rate: 0.75,
                models: vec!["test-model".into()],
            }],
            excludedDates: vec!["2026-12-23".into()],
        };
        let at = |day| chrono::Utc.with_ymd_and_hms(2026, 12, day, 13, 0, 0)
            .unwrap().with_timezone(&chrono::Local);
        assert_eq!(schedule.rateAt("https://vendor.example/v1", "test-model", at(16)), 0.75);
        assert_eq!(schedule.rateAt("https://vendor.example/v1", "other-model", at(16)), 1.0);
        assert_eq!(schedule.rateAt("https://vendor.example/v1", "test-model", at(23)), 1.0);
        for endpoint in ["https://relay.example/v1", "http://vendor.example/v1",
            "https://vendor.example:444/v1", "https://vendor.example@relay.example/v1"] {
            assert!(!schedule.matchesEndpoint(endpoint));
        }
        assert!(schedule.matchesEndpoint("https://VENDOR.EXAMPLE:443/v1"));
    }

    /// Checks official price changes at the clock boundaries without changing user or relay prices.
    #[test]
    fn official_pricing_obeys_beijing_clock_and_price_source() {
        use crate::ModelConfigData::ResolvedModelConfig;
        let mut config = ResolvedModelConfig {
            providerId: String::new(),
            providerName: String::new(),
            modelId: "deepseek-v4-flash".into(),
            apiKey: String::new(),
            apiEndpoint: "https://api.deepseek.com/v1/chat/completions".into(),
            apiProviderType: ApiProviderType::DEEPSEEK,
            apiProviderTypeId: "DEEPSEEK".into(),
            useMultipleApiKeys: false,
            apiKeyPool: Vec::new(),
            currentKeyIndex: 0,
            keyRotationMode: String::new(),
            httpOptions: Default::default(),
            customHeaders: String::new(),
            requestLimitPerMinute: 0,
            maxConcurrentRequests: 1,
            pricing: Some(ModelPricing::token(0.15, Some(0.003), 0.6, PricingCurrency::USD)),
            context: Default::default(),
            capabilities: Default::default(),
            builtinTools: Vec::new(),
            request: Default::default(),
            parameters: Vec::new(),
            thinking: Default::default(),
            thinkingLevel: None,
            summary: Default::default(),
            localRuntime: Default::default(),
            priceRate: None,
            rateWindows: Vec::new(),
            pricingFromOverride: false,
        };
        let at = |month, day, hour, minute| chrono::Utc
            .with_ymd_and_hms(2026, month, day, hour, minute, 0)
            .unwrap().with_timezone(&chrono::Local);
        let price = |config: &ResolvedModelConfig, time| {
            resolve_configured_pricing_at(config, time).unwrap().inputPricePerMillion
        };
        assert_eq!(price(&config, at(12, 16, 0, 59)), 0.15); // 08:59 BJT
        assert_eq!(price(&config, at(12, 16, 1, 0)), 0.30);
        assert_eq!(price(&config, at(12, 16, 4, 0)), 0.15);
        assert_eq!(price(&config, at(12, 16, 6, 0)), 0.30);
        assert_eq!(price(&config, at(12, 16, 10, 0)), 0.15);
        assert_eq!(price(&config, at(12, 19, 1, 0)), 0.15); // Saturday
        assert_eq!(price(&config, at(10, 1, 1, 0)), 0.15); // National Day
        config.pricingFromOverride = true;
        assert_eq!(price(&config, at(12, 16, 1, 0)), 0.15);
        config.pricingFromOverride = false;
        config.apiEndpoint = "https://api.deepseek.com.relay.example/v1".into();
        assert_eq!(price(&config, at(12, 16, 1, 0)), 0.15);
    }

    #[test]
    fn effective_pricing_honors_override_and_window_precedence() {
        let base = ModelPricing::token(2.0, Some(0.5), 8.0, PricingCurrency::USD);
        let windows = vec![ProviderRateWindow {
            days: vec![],
            start: "00:00".to_string(),
            end: "24:00".to_string(),
            rate: 0.5,
            models: vec![],
        }];
        let at_noon = chrono::Local
            .with_ymd_and_hms(2026, 12, 13, 12, 0, 0)
            .single()
            .unwrap();

        // Inherited catalog pricing uses (provider_rate ?? 1.0) * window_rate.
        let inherited = resolve_effective_model_pricing(
            Some(&base),
            false,
            Some(2.0),
            &windows,
            "gpt-5",
            Some(at_noon),
        )
        .unwrap();
        assert!((inherited.inputPricePerMillion - 2.0).abs() < 1e-9);
        assert!((inherited.outputPricePerMillion - 8.0).abs() < 1e-9);

        // Custom per-model override ignores provider priceRate, scales only by window_rate.
        let overridden = resolve_effective_model_pricing(
            Some(&base),
            true,
            Some(2.0),
            &windows,
            "gpt-5",
            Some(at_noon),
        )
        .unwrap();
        assert!((overridden.inputPricePerMillion - 1.0).abs() < 1e-9);
        assert!((overridden.outputPricePerMillion - 4.0).abs() < 1e-9);
    }
}
