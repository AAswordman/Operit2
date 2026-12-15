// Bundled metadata for known subscription models.
// Columns: provider|model|billing|input|cached input|output|per request|currency|context K|image|audio|video|builtin web search|tool call|structured tools
pub const MODEL_CATALOG_MODEL_ROWS: &str = r#"
OPENAI_CODEX|gpt-5.3-codex-spark|TOKEN|1.75|0.175|14|0|USD|128|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.4|TOKEN|2.5|0.25|15|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.4-fast|TOKEN|5|0.5|30|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.4-mini|TOKEN|0.75|0.075|4.5|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.4-mini-fast|TOKEN|1.5|0.15|9|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.4-nano|TOKEN|0.2|0.02|1.25|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.5|TOKEN|5|0.5|30|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.5-fast|TOKEN|12.5|1.25|75|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.6-luna|TOKEN|0.2|0.02|1.2|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.6-luna-fast|TOKEN|0.4|0.04|2.4|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.6-sol|TOKEN|4|0.4|20|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.6-sol-fast|TOKEN|8|0.8|40|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.6-terra|TOKEN|2|0.2|12|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-5.6-terra-fast|TOKEN|4|0.4|24|0|USD|400|true|false|false|true|true|true
OPENAI_CODEX|gpt-6-astra|TOKEN|10|1|50|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6-astra-fast|TOKEN|20|2|100|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6-luna|TOKEN|0.2|0.02|1|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6-luna-fast|TOKEN|0.2|0.02|1|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6-sol|TOKEN|4|0.4|20|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6-sol-fast|TOKEN|4|0.4|20|0|USD|1050|true|false|false|true|true|true
"#;

// Published multipliers relative to models.dev prices. Data is never copied into user overrides.
// https://api-docs.deepseek.com/quick_start/pricing
// Holiday notices: https://www.gov.cn/zhengce/zhengceku/202511/content_7047091.htm
// https://www.gov.cn/zhengce/zhengceku/202611/content_7085102.htm
pub const MODEL_CATALOG_PRICING_SCHEDULES: &str = r#"
{
  "DEEPSEEK": {
    "endpointHost": "api.deepseek.com",
    "utcOffsetMinutes": 480,
    "rateWindows": [
      {
        "days": [1, 2, 3, 4, 5],
        "start": "09:00", "end": "12:00", "rate": 2.0,
        "models": ["deepseek-flash", "deepseek-v4-flash", "deepseek-v4-flash-vision-exp", "deepseek-v4-pro"]
      },
      {
        "days": [1, 2, 3, 4, 5],
        "start": "14:00", "end": "18:00", "rate": 2.0,
        "models": ["deepseek-flash", "deepseek-v4-flash", "deepseek-v4-flash-vision-exp", "deepseek-v4-pro"]
      }
    ],
    "excludedDates": [
      "2026-01-01", "2026-01-02", "2026-01-03",
      "2026-02-15", "2026-02-16", "2026-02-17", "2026-02-18", "2026-02-19", "2026-02-20", "2026-02-21", "2026-02-22", "2026-02-23",
      "2026-04-04", "2026-04-05", "2026-04-06",
      "2026-05-01", "2026-05-02", "2026-05-03", "2026-05-04", "2026-05-05",
      "2026-06-19", "2026-06-20", "2026-06-21",
      "2026-09-25", "2026-09-26", "2026-09-27",
      "2026-10-01", "2026-10-02", "2026-10-03", "2026-10-04", "2026-10-05", "2026-10-06", "2026-10-07",
      "2027-01-01", "2027-01-02", "2027-01-03",
      "2027-02-05", "2027-02-06", "2027-02-07", "2027-02-08", "2027-02-09", "2027-02-10", "2027-02-11", "2027-02-12", "2027-02-13",
      "2027-04-03", "2027-04-04", "2027-04-05",
      "2027-05-01", "2027-05-02", "2027-05-03", "2027-05-04", "2027-05-05",
      "2027-06-09",
      "2027-09-15",
      "2027-10-01", "2027-10-02", "2027-10-03", "2027-10-04", "2027-10-05", "2027-10-06", "2027-10-07"
    ]
  }
}
"#;
