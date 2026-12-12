// Fixed model lists of providers that serve no model-list endpoint.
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
OPENAI_CODEX|gpt-6.1-sol|TOKEN|4|0.4|20|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6.1-sol-fast|TOKEN|4|0.4|20|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6.2-sol|TOKEN|4|0.4|20|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6.2-sol-fast|TOKEN|4|0.4|20|0|USD|1050|true|false|false|true|true|true
OPENAI_CODEX|gpt-6.2-astra|TOKEN|10|1|50|0|USD|872|true|false|false|true|true|true
OPENAI_CODEX|gpt-6.3-astra|TOKEN|10|1|50|0|USD|872|true|false|false|true|true|true
"#;
