#![allow(non_snake_case)]

use serde_json::Value;

use operit_model::ModelConfigData::ProviderProfile;
use operit_model::ProviderQuota::{
    ProviderBalanceProtocol, ProviderQuotaProbeOutcome, QuotaAccountKind, QuotaBalanceBreakdown,
    QuotaProbeStatus, QuotaWindow, QuotaWindowKind,
};
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_AI_PROVIDER_USAGE;

use crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthService;

/// Reads a ToolPkg AI provider's allowance through the plugin's `usage` hook.
pub struct ToolPkgProviderUsageService {
    storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
}

impl ToolPkgProviderUsageService {
    /// Returns the runtime-managed singleton.
    pub fn getInstance(context: &operit_host_api::HostManager::HostManager) -> Self {
        Self::withStorage(context.runtimeStorageHost.clone().expect("Provider usage requires runtime storage"))
    }

    /// Binds quota probing to the same identity that owns the provider catalog.
    pub(crate) fn withStorage(storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>) -> Self {
        Self { storage }
    }

    /// Probes one ToolPkg provider profile through its active plugin's `usage` hook.
    ///
    /// A plugin that declares no `usage` hook is reported as unsupported, like a built-in
    /// provider without a public balance API.
    pub async fn probe(&self, profile: &ProviderProfile) -> ProviderQuotaProbeOutcome {
        let unsupported = |message: &str| ProviderQuotaProbeOutcome {
            accountKind: QuotaAccountKind::UNSUPPORTED,
            protocol: ProviderBalanceProtocol::TOOLPKG_PLUGIN,
            status: QuotaProbeStatus::UNSUPPORTED,
            plan: None,
            accountLabel: None,
            balance: None,
            windows: Vec::new(),
            consoleUrl: None,
            error: Some(message.to_string()),
        };
        let auth = match ToolPkgProviderAuthService::sharedFor(&self.storage) {
            Ok(auth) => auth,
            Err(error) => return unsupported(&error),
        };
        let registration = match auth.activeRegistration(&profile.id).await {
            Ok(registration) => registration,
            Err(error) => return unsupported(&error),
        };
        let Some(handler) = registration.definition.usageHandler.as_ref() else {
            return unsupported(
                "This plugin does not report usage; configure a Monthly Budget Cap instead.",
            );
        };
        let outcome = async {
            let payload = auth.binding_base_payload(&profile.id).await?;
            let value = auth
                .invokeProviderHook(&profile.id, handler, TOOLPKG_EVENT_AI_PROVIDER_USAGE, payload)
                .await?;
            parseUsageOutcome(value)
        }
        .await;
        match outcome {
            Ok(mut outcome) => {
                outcome.protocol = ProviderBalanceProtocol::TOOLPKG_PLUGIN;
                outcome
            }
            Err(error) => {
                let unauthorized = isAuthorizationError(&error);
                ProviderQuotaProbeOutcome {
                    accountKind: QuotaAccountKind::UNSUPPORTED,
                    protocol: ProviderBalanceProtocol::TOOLPKG_PLUGIN,
                    status: if unauthorized {
                        QuotaProbeStatus::UNAUTHORIZED
                    } else {
                        QuotaProbeStatus::ERROR
                    },
                    plan: None,
                    accountLabel: None,
                    balance: None,
                    windows: Vec::new(),
                    consoleUrl: None,
                    error: Some(error),
                }
            }
        }
    }
}

/// Maps a `usage` hook answer onto the normalized probe outcome.
pub(crate) fn parseUsageOutcome(value: Value) -> Result<ProviderQuotaProbeOutcome, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "ToolPkg provider usage returned an invalid object".to_string())?;
    let error = optionalText(object, "error");
    let status = match optionalText(object, "status").as_deref() {
        None => match error.as_ref() {
            Some(_) => QuotaProbeStatus::ERROR,
            None => QuotaProbeStatus::OK,
        },
        Some("ok") => QuotaProbeStatus::OK,
        Some("unauthorized") => QuotaProbeStatus::UNAUTHORIZED,
        Some("unsupported") => QuotaProbeStatus::UNSUPPORTED,
        Some("error") => QuotaProbeStatus::ERROR,
        Some(other) => {
            return Err(format!(
                "ToolPkg provider usage returned an invalid status: {other}"
            ))
        }
    };
    let accountKind = match optionalText(object, "accountKind").as_deref() {
        None => match status {
            QuotaProbeStatus::UNSUPPORTED => QuotaAccountKind::UNSUPPORTED,
            _ => QuotaAccountKind::SUBSCRIPTION,
        },
        Some("BALANCE") => QuotaAccountKind::BALANCE,
        Some("SUBSCRIPTION") => QuotaAccountKind::SUBSCRIPTION,
        Some("LOCAL_COMPUTE") => QuotaAccountKind::LOCAL_COMPUTE,
        Some("UNSUPPORTED") => QuotaAccountKind::UNSUPPORTED,
        Some(other) => {
            return Err(format!(
                "ToolPkg provider usage returned an invalid accountKind: {other}"
            ))
        }
    };
    let balance = match object.get("balance") {
        None | Some(Value::Null) => None,
        Some(value @ Value::Object(_)) => Some(parseBalance(value)?),
        Some(_) => return Err("ToolPkg provider usage field balance is invalid".to_string()),
    };
    let windows = match object.get("windows") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(parseWindow)
            .collect::<Result<Vec<QuotaWindow>, String>>()?,
        Some(_) => return Err("ToolPkg provider usage field windows is invalid".to_string()),
    };
    Ok(ProviderQuotaProbeOutcome {
        accountKind,
        protocol: ProviderBalanceProtocol::TOOLPKG_PLUGIN,
        status,
        plan: optionalText(object, "plan"),
        accountLabel: optionalText(object, "accountLabel"),
        balance,
        windows,
        consoleUrl: optionalText(object, "consoleUrl"),
        error,
    })
}

fn parseBalance(value: &Value) -> Result<QuotaBalanceBreakdown, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "ToolPkg provider usage field balance is invalid".to_string())?;
    let currency = optionalText(object, "currency").unwrap_or_default();
    if currency.len() > 16 {
        return Err("ToolPkg provider usage balance currency is invalid".to_string());
    }
    Ok(QuotaBalanceBreakdown {
        currency,
        totalBalance: optionalNumber(object, "totalBalance")?,
        cashBalance: optionalNumber(object, "cashBalance")?,
        grantedBalance: optionalNumber(object, "grantedBalance")?,
        usedAmount: optionalNumber(object, "usedAmount")?,
        dailyUsed: optionalNumber(object, "dailyUsed")?,
        monthlyUsed: optionalNumber(object, "monthlyUsed")?,
        isAvailable: object.get("isAvailable").and_then(Value::as_bool).unwrap_or(false),
        isFreeTier: object.get("isFreeTier").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn parseWindow(value: &Value) -> Result<QuotaWindow, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "ToolPkg provider usage window is not an object".to_string())?;
    let kind = match optionalText(object, "kind").as_deref() {
        None | Some("CUSTOM") => QuotaWindowKind::CUSTOM,
        Some("HOUR_5") => QuotaWindowKind::HOUR_5,
        Some("DAY_1") => QuotaWindowKind::DAY_1,
        Some("DAY_7") => QuotaWindowKind::DAY_7,
        Some("MONTH") => QuotaWindowKind::MONTH,
        Some("BALANCE") => QuotaWindowKind::BALANCE,
        Some("TOTAL") => QuotaWindowKind::TOTAL,
        Some(other) => {
            return Err(format!(
                "ToolPkg provider usage window kind is invalid: {other}"
            ))
        }
    };
    let mut window = QuotaWindow {
        name: optionalText(object, "name").unwrap_or_default(),
        kind,
        display: optionalText(object, "display").unwrap_or_default(),
        used: optionalNumber(object, "used")?,
        remaining: optionalNumber(object, "remaining")?,
        limit: optionalNumber(object, "limit")?,
        usedPercent: optionalNumber(object, "usedPercent")?,
        unlimited: object.get("unlimited").and_then(Value::as_bool).unwrap_or(false),
        resetsAtMs: optionalMillis(object, "resetsAtMs")?,
        resetSecs: optionalMillis(object, "resetSecs")?,
        spanLabel: optionalText(object, "spanLabel"),
        model: optionalText(object, "model"),
        unit: optionalText(object, "unit"),
        aside: object.get("aside").and_then(Value::as_bool).unwrap_or(false),
        runsOutAtMs: optionalMillis(object, "runsOutAtMs")?,
        runsOut: optionalNumber(object, "runsOut")?,
        balance: optionalNumber(object, "balance")?,
    };
    if window.usedPercent.is_none() {
        if let (Some(used), Some(limit)) = (window.used, window.limit) {
            if limit > 0.0 {
                window.usedPercent = Some(100.0 * used / limit);
            }
        }
    }
    if window.display.is_empty() {
        window.display = match (window.used, window.limit) {
            (Some(used), Some(limit)) => format!("{} / {}", compact(used), compact(limit)),
            (Some(used), None) => compact(used),
            _ => String::new(),
        };
    }
    Ok(window)
}

fn optionalText(object: &serde_json::Map<String, Value>, name: &str) -> Option<String> {
    match object.get(name) {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.chars().take(1024).collect())
        }
        Some(_) => None,
    }
}

fn optionalNumber(object: &serde_json::Map<String, Value>, name: &str) -> Result<Option<f64>, String> {
    // Vendors send counts as JSON strings ("3300", "438.88000002").
    match object.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number.as_f64().filter(|value| value.is_finite()).map(Some)
            .ok_or_else(|| format!("ToolPkg provider usage field {name} is invalid")),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            trimmed
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .map(Some)
                .ok_or_else(|| format!("ToolPkg provider usage field {name} is invalid"))
        }
        Some(_) => Err(format!("ToolPkg provider usage field {name} is invalid")),
    }
}

fn optionalMillis(object: &serde_json::Map<String, Value>, name: &str) -> Result<Option<i64>, String> {
    match optionalNumber(object, name)? {
        None => Ok(None),
        Some(value) if value >= 0.0 && value.fract() == 0.0 && value <= i64::MAX as f64 => {
            Ok(Some(value as i64))
        }
        Some(_) => Err(format!("ToolPkg provider usage field {name} is out of range")),
    }
}

fn compact(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value:.2}")
    }
}

fn isAuthorizationError(error: &str) -> bool {
    error.contains("authorization is required")
        || error.contains("authorization has expired")
        || error.contains("signed out")
        || error.contains("sign in again")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn usageWindowsAcceptStringCountsAndFillPercent() {
        let outcome = parseUsageOutcome(json!({
            "plan": "Free",
            "accountLabel": "138****0000",
            "windows": [
                {"name": "Credits", "used": "560", "limit": "560", "unit": "credits"}
            ]
        }))
        .expect("outcome");
        assert_eq!(outcome.status, QuotaProbeStatus::OK);
        assert_eq!(outcome.accountKind, QuotaAccountKind::SUBSCRIPTION);
        assert_eq!(outcome.plan.as_deref(), Some("Free"));
        let window = &outcome.windows[0];
        assert_eq!(window.usedPercent, Some(100.0));
        assert_eq!(window.display, "560 / 560");
        assert_eq!(window.unit.as_deref(), Some("credits"));
    }

    /// A plan's credits, the extra ones set aside, and a prepaid wallet with no total
    /// each keep what the plugin said of them.
    #[test]
    fn usageWindowsKeepAsideRunsOutAndWalletBalances() {
        let outcome = parseUsageOutcome(json!({"windows": [
            {"name": "Credits", "aside": true, "used": 455.55, "limit": 6000, "unit": "credits",
             "runsOutAtMs": "1799000000000", "runsOut": "77.23"},
            {"name": "Prepaid credits", "balance": "37.83", "unit": "credits"}
        ]}))
        .expect("outcome");
        let credits = &outcome.windows[0];
        assert!(credits.aside);
        assert_eq!(credits.runsOutAtMs, Some(1_799_000_000_000));
        assert_eq!(credits.runsOut, Some(77.23));
        assert_eq!(credits.display, "455.55 / 6000");
        let wallet = &outcome.windows[1];
        assert_eq!(wallet.balance, Some(37.83));
        assert_eq!((wallet.used, wallet.usedPercent, wallet.display.as_str()), (None, None, ""));
    }

    #[test]
    fn usageErrorsAndStatusesAreKeptApart() {
        let unauthorized = parseUsageOutcome(json!({"status": "unauthorized", "error": "sign in again"}))
            .expect("outcome");
        assert_eq!(unauthorized.status, QuotaProbeStatus::UNAUTHORIZED);
        assert_eq!(unauthorized.error.as_deref(), Some("sign in again"));
        let invalid = parseUsageOutcome(json!({"status": "maybe"}));
        assert!(invalid.is_err());
        let balance = parseUsageOutcome(json!({
            "accountKind": "BALANCE",
            "balance": {"currency": "CNY", "totalBalance": 12.5, "isAvailable": true}
        }))
        .expect("outcome");
        assert_eq!(balance.balance.as_ref().and_then(|b| b.totalBalance), Some(12.5));
        assert_eq!(balance.accountKind, QuotaAccountKind::BALANCE);
    }
}
