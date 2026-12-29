//! Reads public model rates for the exact routes in repository benchmarks.
use serde_json::{json, Value};

const SCENARIOS: [(u64, u64); 2] = [(10_000, 1_000), (50_000, 5_000)];

pub(super) fn slug(text: &str) -> bool {
    !text.is_empty() && text.len() <= 128 && text != "." && text != ".."
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte))
}

/// Build requests from measured rows, never from URLs provided by the document.
pub(super) fn sources(body: &str) -> Vec<String> {
    let Some(document) = serde_json::from_str::<Value>(body).ok() else { return Vec::new(); };
    let Some(rows) = document["models"].as_array() else { return Vec::new(); };
    let mut urls = Vec::new();
    for row in rows {
        let Some(model) = row["model"].as_str() else { continue; };
        let url = match row["provider"].as_str() {
            Some("openai") if slug(model) => format!("https://developers.openai.com/api/docs/models/{model}.md"),
            Some("openrouter") if model.split_once('/').is_some_and(|(org, id)| slug(org) && slug(id)) =>
                format!("https://openrouter.ai/api/v1/models/{model}/endpoints"),
            _ => continue,
        };
        if !urls.contains(&url) { urls.push(url); }
        if urls.len() == 8 { break; }
    }
    urls
}

pub(super) fn project(host: &str, path: &str, body: &str) -> Option<Value> {
    if host == "developers.openai.com" {
        let model = path.strip_prefix("/api/docs/models/")?.strip_suffix(".md")?;
        return openai(model, body);
    }
    let model = path.strip_prefix("/api/v1/models/")?.strip_suffix("/endpoints")?;
    openrouter(model, body)
}

fn openai(model: &str, body: &str) -> Option<Value> {
    let mut lines = body.lines().map(str::trim);
    let declaration = format!("Model ID: `{model}`");
    lines.find(|line| *line == declaration)?;
    lines.find(|line| *line == "## Pricing")?;
    let section = lines.take_while(|line| !line.starts_with("## ")).collect::<Vec<_>>();
    let rates = section.iter().skip_while(|line| **line != "### Text tokens").skip(1)
        .take_while(|line| !line.starts_with("### "))
        .filter_map(|line| {
            let mut cells = line.strip_prefix('|')?.split('|').map(str::trim);
            let label = cells.next()?;
            let value = cells.next()?.strip_prefix('$')?;
            if cells.next()? != "1M tokens" { return None; }
            Some((label, price(value, 1.0)?))
        });
    let mut input = None;
    let mut output = None;
    for (label, rate) in rates {
        match label {
            "Input" if input.is_none() => input = Some(rate),
            "Output" if output.is_none() => output = Some(rate),
            "Input" | "Output" => return None,
            _ => {}
        }
    }
    let notes = section.iter().filter(|line| line.starts_with("- ")
        && (line.contains("input tokens") || line.contains("context")))
        .take(4).map(|line| line.chars().take(256).collect::<String>()).collect::<Vec<_>>();
    let (input, output) = (input?, output?);
    let estimates = estimates(|_| (input.as_str(), output.as_str()));
    Some(json!({"route":"openai","model":model,"tier":"standard text",
        "input":input,"output":output,"context_notes":notes,
        "estimates_at_standard_rate":estimates}))
}

fn openrouter(model: &str, body: &str) -> Option<Value> {
    let document: Value = serde_json::from_str(body).ok()?;
    let data = &document["data"];
    if data["id"].as_str()? != model { return None; }
    let mut rates = Vec::new();
    for endpoint in data["endpoints"].as_array()? {
        if endpoint["model_id"].as_str() != Some(model) { continue; }
        if !endpoint["service_tier"].is_null() && endpoint["service_tier"] != "standard" { continue; }
        let pricing = &endpoint["pricing"];
        let Some((input, output)) = router_pair(pricing) else { continue; };
        let mut overrides = pricing["overrides"].as_array().map(|rows| {
            rows.iter().map(|row| {
                let (input, output) = router_pair(row)?;
                Some((row["min_prompt_tokens"].as_u64()?, input, output))
            }).collect::<Option<Vec<_>>>()
        }).unwrap_or_else(|| Some(Vec::new()))?;
        overrides.sort_by_key(|row| row.0);
        let cost_scenarios = estimates(|tokens| {
            match overrides.iter().rev().find(|row| tokens >= row.0) {
                Some((_, input, output)) => (input.as_str(), output.as_str()),
                None => (input.as_str(), output.as_str()),
            }
        });
        let overrides = overrides.into_iter().map(|(threshold, input, output)| {
            json!({"min_input_tokens_per_request":threshold,"input":input,"output":output})
        }).collect::<Vec<_>>();
        let rate = json!({"input":input,"output":output,"overrides":overrides,"estimates":cost_scenarios});
        if !rates.contains(&rate) { rates.push(rate); }
    }
    if rates.is_empty() { return None; }
    Some(json!({"route":"openrouter","model":model,"tier":"standard text","rates":rates}))
}

/// Compute both scenarios using the selected per-request rates, in dollars.
fn estimates<'a>(rates: impl Fn(u64) -> (&'a str, &'a str)) -> Vec<Value> {
    SCENARIOS.iter().map(|&(input, output)| {
        let (input_rate, output_rate) = rates(input);
        let input_usd = input_rate.parse::<f64>().expect("normalized input rate") * input as f64;
        let output_usd = output_rate.parse::<f64>().expect("normalized output rate") * output as f64;
        json!({"input_tokens":input,"output_tokens":output,
            "input_rate":input_rate,"output_rate":output_rate,
            "usd":decimal((input_usd + output_usd) / 1_000_000.0)})
    }).collect()
}

fn router_pair(pricing: &Value) -> Option<(String, String)> {
    Some((price(pricing["prompt"].as_str()?, 1_000_000.0)?,
        price(pricing["completion"].as_str()?, 1_000_000.0)?))
}

fn price(raw: &str, scale: f64) -> Option<String> {
    let rate = raw.parse::<f64>().ok()? * scale;
    if !rate.is_finite() || rate < 0.0 { return None; }
    Some(decimal(rate))
}

fn decimal(rate: f64) -> String {
    let decimal = format!("{rate:.12}");
    decimal.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_models_select_public_routes_and_deduplicate() {
        let body = r#"{"models":[{"provider":"openai","model":"model-a"},{"provider":"openai","model":"model-a"},{"provider":"openrouter","model":"org/model-b"},{"provider":"openrouter","model":"evil.org/a?path=/"},{"provider":"subscription","model":"model-c"}]}"#;
        assert_eq!(sources(body), ["https://developers.openai.com/api/docs/models/model-a.md",
            "https://openrouter.ai/api/v1/models/org/model-b/endpoints"]);
    }

    #[test]
    fn standard_rates_preserve_units_and_context_tiers() {
        let doc = "# Example\nModel ID: `model-a`\n## Pricing\n### Text tokens\n| Input | $0.1 | 1M tokens |\n| Cached input | $0.01 | 1M tokens |\n| Output | $0.5 | 1M tokens |\n### Pricing notes\n- Prompts with more than 272K input tokens cost extra.\n## Endpoints";
        let rate = openai("model-a", doc).unwrap();
        assert_eq!(rate["input"], "0.1");
        assert_eq!(rate["output"], "0.5");
        assert!(rate["context_notes"][0].as_str().unwrap().contains("272K"));
        assert!(openai("other", doc).is_none());
        let body = r#"{"data":{"id":"org/model-b","endpoints":[{"model_id":"org/model-b","service_tier":"flex","pricing":{"prompt":"0.00000005","completion":"0.00000025"}},{"model_id":"org/model-b","service_tier":null,"pricing":{"prompt":"0.0000001","completion":"0.0000005","overrides":[{"min_prompt_tokens":100000,"prompt":"0.0000005","completion":"0.0000025"}]}}]}}"#;
        let rate = openrouter("org/model-b", body).unwrap();
        assert_eq!(rate["rates"][0]["overrides"], json!([{
            "min_input_tokens_per_request":100000,"input":"0.5","output":"2.5"}]));
        assert_eq!(rate["rates"][0]["estimates"][1]["usd"], "0.0075");
        let lower_threshold = body.replace("100000", "50000");
        let tiered = openrouter("org/model-b", &lower_threshold).unwrap();
        assert_eq!(tiered["rates"][0]["estimates"][1]["usd"], "0.0375");
        assert!(openrouter("org/model-c", body).is_none());
    }
}
