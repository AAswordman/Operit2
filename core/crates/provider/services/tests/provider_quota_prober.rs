//! Integration tests for Sub2API, New-API, DeepSeek, Custom JSON, and generic relay protocol resolution.

#![allow(non_snake_case)]

use operit_model::ModelConfigData::{ApiProviderType, ProviderProfile};
use operit_model::ProviderQuota::{
    ProviderBalanceProtocol, QuotaAccountKind, QuotaProbeStatus, QuotaWindowKind,
};
use operit_providers::chat::llmprovider::ProviderQuotaProber::{
    parse_custom_http_json, parse_deepseek_balance, parse_new_api_token, parse_sub2api_usage,
    resolve_effective_protocol,
};

#[test]
fn parses_sub2api_wallet_and_quota_limited_payloads() {
    let wallet_body = r#"{
        "mode": "unrestricted",
        "isValid": true,
        "planName": "钱包余额",
        "remaining": 7.25,
        "unit": "USD",
        "balance": 7.25
    }"#;
    let wallet = parse_sub2api_usage(200, wallet_body, None);
    assert_eq!(wallet.status, QuotaProbeStatus::OK);
    assert_eq!(wallet.protocol, ProviderBalanceProtocol::SUB2API_USAGE);
    assert_eq!(wallet.accountKind, QuotaAccountKind::BALANCE);
    assert_eq!(wallet.balance.as_ref().unwrap().totalBalance, Some(7.25));
    assert_eq!(wallet.windows.len(), 1);

    let quota_body = r#"{
        "isValid": true,
        "mode": "quota_limited",
        "rate_limits": [
            {"window": "1d", "limit": 300, "used": 15, "remaining": 285, "reset_at": "2026-10-07T00:00:00+08:00"},
            {"window": "7d", "limit": 800, "used": 80, "remaining": 720, "reset_at": "2026-10-13T00:00:00+08:00"}
        ],
        "usage": {
            "today": {"actual_cost": 12.8},
            "total": {"actual_cost": 192.3}
        }
    }"#;
    let quota = parse_sub2api_usage(200, quota_body, None);
    assert_eq!(quota.status, QuotaProbeStatus::OK);
    assert_eq!(quota.accountKind, QuotaAccountKind::SUBSCRIPTION);
    assert_eq!(quota.windows.len(), 2);
    assert_eq!(quota.windows[0].kind, QuotaWindowKind::DAY_1);
    assert_eq!(quota.windows[0].usedPercent, Some(5.0));
    assert_eq!(quota.windows[1].kind, QuotaWindowKind::DAY_7);
    assert_eq!(quota.balance.as_ref().unwrap().dailyUsed, Some(12.8));

    let invalid = parse_sub2api_usage(200, r#"{"hello":"world"}"#, None);
    assert_eq!(invalid.status, QuotaProbeStatus::ERROR);
}

#[test]
fn parses_new_api_unlimited_and_resolves_generic_compatible_protocols() {
    let with_user_quota = r#"{
        "success": true,
        "data": {
            "name": "main-key",
            "unlimited_quota": true,
            "total_used": 1000000,
            "user_quota": {
                "total_available": 2500000,
                "total_used": 500000
            }
        }
    }"#;
    let out = parse_new_api_token(200, with_user_quota, None);
    assert_eq!(out.status, QuotaProbeStatus::OK);
    assert_eq!(out.balance.as_ref().unwrap().totalBalance, Some(5.0));
    assert_eq!(out.balance.as_ref().unwrap().usedAmount, Some(1.0));

    let without_user_quota = r#"{
        "success": true,
        "data": {
            "name": "unlimited-key",
            "unlimited_quota": true,
            "total_available": -100,
            "total_used": 500000
        }
    }"#;
    let unlim = parse_new_api_token(200, without_user_quota, None);
    assert_eq!(unlim.status, QuotaProbeStatus::OK);
    assert_eq!(unlim.balance.as_ref().unwrap().totalBalance, None);
    assert!(unlim.windows[0].unlimited);

    for generic_type in [
        ApiProviderType::OPENAI_GENERIC,
        ApiProviderType::OPENAI_RESPONSES_GENERIC,
        ApiProviderType::ANTHROPIC_GENERIC,
        ApiProviderType::GEMINI_GENERIC,
    ] {
        let mut profile = ProviderProfile::new(
            "relay-1".to_string(),
            "Relay".to_string(),
            generic_type.clone(),
            "https://relay.example.com/v1/chat/completions".to_string(),
        );
        assert_eq!(
            resolve_effective_protocol(&profile, None),
            ProviderBalanceProtocol::AUTO
        );

        profile.endpoint = "https://api.deepseek.com/v1/chat/completions".to_string();
        assert_eq!(
            resolve_effective_protocol(&profile, None),
            ProviderBalanceProtocol::DEEPSEEK_BALANCE
        );

        profile.endpoint = "http://127.0.0.1:11434/v1/chat/completions".to_string();
        assert_eq!(
            resolve_effective_protocol(&profile, None),
            ProviderBalanceProtocol::UNSUPPORTED
        );
    }

    let deepseek = parse_deepseek_balance(
        200,
        r#"{"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"42.50","granted_balance":"2.50","topped_up_balance":"40.00"}]}"#,
        None,
    );
    assert_eq!(deepseek.status, QuotaProbeStatus::OK);
    assert_eq!(deepseek.balance.as_ref().unwrap().totalBalance, Some(42.5));

    let custom = parse_custom_http_json(
        200,
        r#"{"success":true,"data":{"quota":2500000}}"#,
        "$data.quota / 500000",
        None,
        Some("USD"),
        None,
    );
    assert_eq!(custom.status, QuotaProbeStatus::OK);
    assert_eq!(custom.balance.as_ref().unwrap().totalBalance, Some(5.0));
    let invalid_divisor = parse_custom_http_json(
        200, r#"{"data":{"quota":2500000}}"#, "data.quota / 0", None, Some("USD"), None,
    );
    assert_eq!(invalid_divisor.status, QuotaProbeStatus::ERROR);

}
