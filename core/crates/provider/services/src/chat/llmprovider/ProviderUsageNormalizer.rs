use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use serde_json::Value;

/// Reads a nonnegative reported counter without inventing a value for missing fields.
fn count(value: &Value, pointers: &[&str]) -> Option<i64> {
    pointers
        .iter()
        .find_map(|pointer| value.pointer(pointer)?.as_i64().filter(|n| *n >= 0))
}

/// Normalizes Chat Completions and Responses usage; both include cache reads in input.
pub fn openai(usage: &Value) -> Option<ProviderUsageSnapshot> {
    let total = count(usage, &["/prompt_tokens", "/input_tokens"]);
    let cached = count(
        usage,
        &[
            "/prompt_tokens_details/cached_tokens",
            "/input_tokens_details/cached_tokens",
            "/prompt_cache_hit_tokens",
            "/cache_read_input_tokens",
            "/cached_tokens",
        ],
    )
    .map(|cached| total.map_or(cached, |total| cached.min(total)));
    let snapshot = ProviderUsageSnapshot {
        totalInputTokens: total,
        cachedInputTokens: cached,
        uncachedInputTokens: total
            .zip(cached)
            .map(|(total, cached)| total.saturating_sub(cached).max(0)),
        outputTokens: count(usage, &["/completion_tokens", "/output_tokens"]),
        cacheWriteTokens: count(
            usage,
            &[
                "/cache_creation_input_tokens",
                "/prompt_tokens_details/cache_creation_input_tokens",
                "/input_tokens_details/cache_creation_input_tokens",
                "/prompt_tokens_details/cache_write_tokens",
                "/input_tokens_details/cache_write_tokens",
            ],
        ),
        reasoningTokens: count(
            usage,
            &[
                "/completion_tokens_details/reasoning_tokens",
                "/output_tokens_details/reasoning_tokens",
                "/reasoning_tokens",
            ],
        ),
        reasoningIncludedInOutput: true,
        cacheWriteSeparateBilling: false,
        ..Default::default()
    };
    snapshot.has_known_fields().then_some(snapshot)
}

/// Normalizes accumulated Anthropic usage; input excludes cache reads and cache creation.
pub fn anthropic(usage: &Value) -> Option<ProviderUsageSnapshot> {
    let input = count(usage, &["/input_tokens"]);
    let cached = count(
        usage,
        &[
            "/cache_read_input_tokens",
            "/input_tokens_details/cached_tokens",
            "/cached_tokens",
        ],
    );
    let write = count(usage, &["/cache_creation_input_tokens"]).or_else(|| {
        let fields = usage.get("cache_creation")?.as_object()?;
        let values = fields
            .values()
            .map(|value| value.as_i64().filter(|n| *n >= 0))
            .collect::<Option<Vec<_>>>()?;
        (!values.is_empty()).then(|| values.into_iter().fold(0i64, i64::saturating_add))
    });
    let snapshot = ProviderUsageSnapshot {
        uncachedInputTokens: input,
        cachedInputTokens: cached,
        cacheWriteTokens: write,
        totalInputTokens: match (input, cached, write) {
            (Some(input), Some(cached), Some(write)) => {
                Some(input.saturating_add(cached).saturating_add(write))
            }
            (input, None, None) => input,
            _ => None,
        },
        outputTokens: count(usage, &["/output_tokens"]),
        reasoningTokens: None,
        reasoningIncludedInOutput: true,
        cacheWriteSeparateBilling: true,
        ..Default::default()
    };
    snapshot.has_known_fields().then_some(snapshot)
}

/// Normalizes accumulated Gemini metadata, whose reasoning is billed outside candidate output.
pub fn gemini(usage: &Value) -> Option<ProviderUsageSnapshot> {
    let total = count(usage, &["/promptTokenCount"]);
    let cached = count(usage, &["/cachedContentTokenCount"])
        .map(|cached| total.map_or(cached, |total| cached.min(total)));
    let snapshot = ProviderUsageSnapshot {
        totalInputTokens: total,
        cachedInputTokens: cached,
        uncachedInputTokens: total
            .zip(cached)
            .map(|(total, cached)| total.saturating_sub(cached).max(0)),
        outputTokens: count(usage, &["/candidatesTokenCount"]),
        reasoningTokens: count(usage, &["/thoughtsTokenCount"]),
        reasoningIncludedInOutput: false,
        cacheWriteSeparateBilling: false,
        ..Default::default()
    };
    snapshot.has_known_fields().then_some(snapshot)
}

/// Normalizes ToolPkg's explicitly reported cumulative counters.
pub fn toolpkg(usage: &Value) -> Option<ProviderUsageSnapshot> {
    let total = count(usage, &["/input", "/inputTokens"]);
    let cached = count(usage, &["/cachedInput", "/cachedInputTokens"])
        .map(|cached| total.map_or(cached, |total| cached.min(total)));
    let snapshot = ProviderUsageSnapshot {
        totalInputTokens: total,
        cachedInputTokens: cached,
        uncachedInputTokens: total
            .zip(cached)
            .map(|(total, cached)| total.saturating_sub(cached).max(0)),
        outputTokens: count(usage, &["/output", "/outputTokens"]),
        reasoningIncludedInOutput: true,
        ..Default::default()
    };
    snapshot.has_known_fields().then_some(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Missing cache details remain unknown even when total input is measured.
    #[test]
    fn missing_cache_details_are_not_zero_or_an_estimated_cache_hit() {
        let usage = openai(&json!({"prompt_tokens": 1000, "completion_tokens": 20})).unwrap();
        assert_eq!(usage.totalInputTokens, Some(1000));
        assert_eq!(usage.cachedInputTokens, None);
        assert_eq!(usage.uncachedInputTokens, None);
        assert_eq!(usage.billed_output_tokens(), Some(20));
        assert_eq!(openai(&json!(null)), None);
        assert_eq!(openai(&json!({})), None);
    }

    /// Explicit zeroes are known counters, unlike absent or negative counters.
    #[test]
    fn zero_usage_is_a_report_and_negative_usage_is_unknown() {
        let usage = openai(&json!({"prompt_tokens": 0, "completion_tokens": 0,
            "prompt_tokens_details": {"cached_tokens": 0}}))
        .unwrap();
        assert_eq!(usage.totalInputTokens, Some(0));
        assert_eq!(usage.cachedInputTokens, Some(0));
        assert_eq!(usage.uncachedInputTokens, Some(0));
        assert_eq!(usage.billed_output_tokens(), Some(0));
        assert_eq!(
            openai(&json!({"prompt_tokens": -1, "completion_tokens": -1})),
            None
        );
    }

    /// Cache reads and cache creation are independent Anthropic input components.
    #[test]
    fn anthropic_and_gemini_billing_components_are_counted_once() {
        let claude = anthropic(&json!({"input_tokens": 20, "cache_read_input_tokens": 100,
            "cache_creation_input_tokens": 30, "output_tokens": 7}))
        .unwrap();
        assert_eq!(claude.totalInputTokens, Some(150));
        assert_eq!(claude.uncachedInputTokens, Some(20));
        assert_eq!(claude.billed_cache_write_tokens(), Some(30));
        let gemini = gemini(
            &json!({"promptTokenCount": 50, "cachedContentTokenCount": 10,
            "candidatesTokenCount": 5, "thoughtsTokenCount": 8}),
        )
        .unwrap();
        assert_eq!(gemini.uncachedInputTokens, Some(40));
        assert_eq!(gemini.billed_output_tokens(), Some(13));
    }
}
