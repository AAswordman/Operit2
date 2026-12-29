//! Bounded, model-only views of public repository evidence. Keep the original
//! display result, VFS document and visit cache independent of this projection.
use serde_json::Value;
use url::Url;
use crate::runtime_support::MOSS_REPOSITORY_EVIDENCE_HEADER;
use super::pricing;

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Resource {
    Search,
    Repository,
    Readme,
    Evidence,
    Pricing,
}

pub(super) fn resource(url: &str, headers: &[(String, String)]) -> Option<Resource> {
    if !headers.is_empty() { return None; }
    let url = Url::parse(url).ok()?;
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty()
        || url.password().is_some() || url.fragment().is_some() {
        return None;
    }
    let path = url.path_segments()?.collect::<Vec<_>>();
    if path.iter().any(|segment| segment.is_empty() || segment.contains('%')) {
        return None;
    }
    match (url.host_str()?, path.as_slice()) {
        ("api.github.com", ["search", "repositories"]) if url.query_pairs().all(|(name, _)|
            matches!(name.as_ref(), "q" | "sort" | "order" | "page" | "per_page")) => Some(Resource::Search),
        ("api.github.com", ["repos", _, _]) if url.query().is_none() => Some(Resource::Repository),
        ("raw.githubusercontent.com", [_, _, _, .., name]) if url.query().is_none()
            && matches!(name.to_ascii_lowercase().as_str(), "readme" | "readme.md" | "readme.rst") =>
            Some(Resource::Readme),
        ("raw.githubusercontent.com", [_, _, _, .., name]) if url.query().is_none()
            && matches!(name.to_ascii_lowercase().as_str(),
                "tested_models.json" | "model_picks.json" | "benchmarks.md" | "benchmark.md") =>
            Some(Resource::Evidence),
        ("developers.openai.com", ["api", "docs", "models", model]) if url.query().is_none()
            && model.strip_suffix(".md").is_some_and(pricing::slug) => Some(Resource::Pricing),
        ("openrouter.ai", ["api", "v1", "models", org, model, "endpoints"]) if url.query().is_none()
            && pricing::slug(org) && pricing::slug(model) => Some(Resource::Pricing),
        _ => None,
    }
}

fn clean(text: &str, limit: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit).collect()
}

fn facts(repo: &Value) -> Option<String> {
    let name = repo["full_name"].as_str()?;
    if name.len() > 150 || name.split('/').count() != 2
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)) {
        return None;
    }
    let mut row = name.to_owned();
    for (label, value) in [
        ("lang", &repo["language"]), ("license", &repo["license"]["spdx_id"]),
        ("stars", &repo["stargazers_count"]), ("forks", &repo["forks_count"]),
        ("pushed", &repo["pushed_at"]), ("archived", &repo["archived"]),
    ] {
        if value.is_string() || value.is_boolean() || value.is_number() {
            let value = value.to_string();
            let field = clean(value.trim_matches('"'), 32);
            row.push_str(&format!(" {label}={field}"));
        }
    }
    Some(row)
}

fn readme(body: &str) -> Option<String> {
    // A long install guide should not displace the design and limitations.
    // Preserve the author's words and headings, never derive capabilities
    // from the name of the project.
    let mut output = String::new();
    let mut heading = String::new();
    let mut code = false;
    let mut section = 0;
    let mut priority = false;
    let mut design = String::new();
    let mut used = [0usize; 2];
    for raw in body.lines() {
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            code = !code;
            continue;
        }
        if code || line.is_empty() || line.starts_with("![") || line.starts_with("[![") {
            continue;
        }
        if line.starts_with('#') {
            heading = clean(line.trim_start_matches('#'), 72);
            let title = heading.to_ascii_lowercase();
            priority = ["architecture", "how it works", "why it feels fast", "safety",
                "privacy", "features", "limitations", "license", "local commands",
                "架构", "实现原理", "安全", "隐私", "限制", "许可证"]
                .iter().any(|key| title.contains(*key));
            section = 0;
            continue;
        }
        let slot = usize::from(priority);
        if used[slot] >= [900, 2100][slot] || section >= 520 || line.len() > 4096 { continue; }
        let mut markup = false;
        let text: String = line.chars().filter(|&c| match c {
            '<' => { markup = true; false }
            '>' => { markup = false; false }
            _ => !markup,
        }).collect();
        let text = clean(&text, 520 - section);
        if text.is_empty() || (!priority && text.len() < 24) || text.starts_with("http")
            || text.starts_with("[!") { continue; }
        let target = if priority { &mut design } else { &mut output };
        if !heading.is_empty() {
            used[slot] += heading.chars().count() + 2;
            target.push_str(&format!("\n{heading}\n"));
            heading.clear();
        }
        let count = text.chars().count();
        target.push_str(&text);
        target.push('\n');
        section += count;
        used[slot] += count + 1;
        if used[0] >= 900 && used[1] >= 2100 { break; }
    }
    output.push_str(&design);
    (!output.is_empty()).then_some(output)
}

pub(super) fn project(source: &str, body: &str) -> Option<String> {
    let kind = resource(source, &[])?;
    if source.len() > 1024 || body.len() > 5 * 1024 * 1024 { return None; }
    if kind == Resource::Readme {
        let excerpt = readme(body)?;
        return Some(format!("README excerpts (author claims)\n{excerpt}\nSource: {source}"));
    }
    if kind == Resource::Evidence {
        return evidence(source, body);
    }
    if kind == Resource::Pricing {
        let url = Url::parse(source).ok()?;
        let rates = pricing::project(url.host_str()?, url.path(), body)?;
        return Some(format!("{MOSS_REPOSITORY_EVIDENCE_HEADER}\nModel pricing evidence (USD per million tokens)\nSource: {source}\n{rates}"));
    }
    let data = serde_json::from_str::<Value>(body).ok()?;
    if kind == Resource::Repository {
        let row = facts(&data)?;
        let mut lines = vec![format!("GitHub repo: {row}"), format!("Source: {source}")];
        for key in ["html_url", "description", "default_branch", "created_at", "updated_at", "homepage"] {
            if let Some(value) = data[key].as_str().filter(|text| !text.is_empty()) {
                lines.push(format!("{key}: {}", clean(value, 320)));
            }
        }
        return Some(lines.join("\n"));
    }
    let total = data["total_count"].as_u64()?;
    let incomplete = data["incomplete_results"].as_bool()?;
    let items = data["items"].as_array()?;
    let mut rows = Vec::new();
    for repo in items.iter().take(40) {
        let mut row = facts(repo)?;
        if let Some(text) = repo["description"].as_str() {
            row.push_str(&format!(" | {}", clean(text, 100)));
        }
        rows.push(row);
    }
    Some(format!(
        "GitHub search: total_count={total} returned={} shown={} incomplete_results={incomplete}\nQuery: {source}\n{}",
        items.len(), rows.len(), rows.join("\n"),
    ))
}

fn evidence(source: &str, body: &str) -> Option<String> {
    let text = if source.ends_with(".json") {
        let document: Value = serde_json::from_str(body).ok()?;
        let models = document.get("models")?;
        if !models.is_array() && !models.is_object() { return None; }
        serde_json::to_string(&serde_json::json!({
            "benchmark": document.get("benchmark"),
            "updated": document.get("updated"),
            "models": models,
        })).ok()?
    } else {
        // Keep the full opening benchmark section when the document has
        // separate offline/simulator results. Mark the section boundary.
        let mut offset = 0;
        let end = body.split_inclusive('\n').find_map(|line| {
            let start = offset;
            offset += line.len();
            line.trim().eq_ignore_ascii_case("## Offline speed tests").then_some(start)
        });
        if let Some(end) = end {
            let section = &body[..end];
            format!("Opening benchmark section (later offline tests omitted)\n{section}")
        } else {
            body.to_owned()
        }
    };
    if text.len() > 8_000 { return None; }
    Some(format!("{MOSS_REPOSITORY_EVIDENCE_HEADER}\nSource: {source}\n{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn model_lists_keep_empty_arrays_and_benchmarks_keep_all_opening_rows() {
        let list = "https://raw.githubusercontent.com/demo/app/main/src/tested_models.json";
        let data = project(list, r#"{"models":{"openrouter":[],"vercel":[]},"updated":"2026-12-15"}"#).unwrap();
        assert!(data.contains(r#""openrouter":[],"vercel":[]"#));
        let source = "https://raw.githubusercontent.com/demo/app/main/BENCHMARKS.md";
        let doc = format!("# Benchmarks\n## Planner models\n| Luna | 26/30 |\n| Haiku | 26/30 |\n| Flash | 20/30 |\n## Offline speed tests\n{}",
            "stub result\n".repeat(1300));
        let data = project(source, &doc).unwrap();
        assert!(data.contains("| Flash | 20/30 |") && !data.contains("stub result"));
    }

    #[test]
    fn only_plain_repository_reads_use_the_static_visitor() {
        let target = "https://api.github.com/repos/demo/agent";
        assert_eq!(resource(target, &[]), Some(Resource::Repository));
        assert_eq!(resource(target, &[("Accept".into(), "application/json".into())]), None);
        for url in [
            "https://api.github.com.example.org/repos/a/b",
            "https://api.github.com:8443/repos/a/b",
            "https://api.github.com/search/repositories?q=a&extra=1",
            "https://api.github.com/repos/a/b/issues",
            "https://raw.githubusercontent.com/a/b/main/image.png",
            "https://github.com/a/b", "http://api.github.com/repos/a/b",
        ] {
            assert_eq!(resource(url, &[]), None);
        }
    }

    #[test]
    fn search_reads_the_whole_payload_before_the_display_preview_is_cut() {
        let items = (0..45).map(|i| json!({
            "full_name": format!("demo/project{i}"), "owner":{"url":"x".repeat(13000)},
            "language":"Rust", "license":{"spdx_id":"MIT"}, "stargazers_count":14,
        })).collect::<Vec<_>>();
        let data = json!({"total_count":500, "incomplete_results":true, "items":items});
        let url = "https://api.github.com/search/repositories?q=desktop&per_page=45";
        let result = project(url, &data.to_string()).unwrap();
        assert!(result.contains("total_count=500 returned=45 shown=40 incomplete_results=true"));
        assert!(result.contains("demo/project39 lang=Rust license=MIT stars=14"));
        assert!(!result.contains("demo/project40") && !result.contains("owner"));
        assert!(result.contains(url));
        assert!(project(url, r#"{"message":"Unavailable"}"#).is_none());
    }

    #[test]
    fn repository_and_readme_keep_sources_and_omit_unknown_values() {
        let url = "https://api.github.com/repos/demo/app";
        let data = json!({"full_name":"demo/app","language":"Python","license":null,"forks_count":0});
        let result = project(url, &data.to_string()).unwrap();
        assert!(result.starts_with("GitHub repo: demo/app lang=Python forks=0"));
        assert!(!result.contains("license="));
        let raw = "https://raw.githubusercontent.com/demo/app/main/README.md";
        let md = format!("<img src='logo.png'>\n# Demo\n**Desktop automation with local models.**\n{}\n## Architecture\nCapture and control run locally.",
            "## Installation\nDownload and install on your computer.\n".repeat(50));
        let result = project(raw, &md).unwrap();
        assert!(result.contains("Desktop automation") && result.contains("run locally"));
        assert!(result.contains(raw) && !result.contains("logo.png"));
    }
}
