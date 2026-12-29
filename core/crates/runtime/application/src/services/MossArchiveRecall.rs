//! Historical search is requested by the user. Only a live, explicit rename
//! links topics. A topic link never makes a revoked quote available again.
use super::*;
use std::sync::OnceLock;

pub(super) fn requested(query: &str) -> bool {
    [
        "以前",
        "之前",
        "当时",
        "还记得",
        "记不记得",
        "回忆",
        "上次",
        "曾经",
        "去年",
        "半年前",
        "个月前",
        "改名",
        "搁置",
        "回顾",
        "原来",
        "记得吗",
        "remember",
        "previously",
        "used to",
        "last time",
        "months ago",
    ]
    .iter()
    .any(|key| query.contains(key))
}

fn tokenize(message: &ChatMessage) -> BTreeSet<String> {
    learning::episode_text(message)
        .map(|text| {
            terms(&text)
                .into_iter()
                .filter(|t| t.chars().count() >= 2)
                .collect()
        })
        .unwrap_or_default()
}

fn rename(text: &str) -> Option<(String, String)> {
    // Deliberately one declarative statement. A quoted hypothetical, a
    // question or someone's guess must not change the scope of a lookup.
    static RENAME: OnceLock<regex::Regex> = OnceLock::new();
    let expression=RENAME.get_or_init(||regex::Regex::new(
        r"(?ix)^(?:把|将)?[「“]?([\p{Han}a-z0-9_-]{2,24}?)[」”]?\s*(?:(?:以后|今后|现在)?(?:统一)?(?:改名为|改叫|更名为|叫作|叫做)|(?:以后|今后|现在)(?:统一)?叫|\s+renamed\s+to\s+)\s*[「“]?([\p{Han}a-z0-9_-]{2,24})[」”]?[。.!！]?$"
    ).expect("MOSS explicit project name change"));
    if [
        "不要", "不是", "没有", "比如", "如果", "可能", "别把", "是否", "或许", "假如", "假设",
    ]
    .iter()
    .any(|w| text.contains(w))
    {
        return None;
    }
    let m = expression.captures(text.trim())?;
    let (old, new) = (m[1].to_ascii_lowercase(), m[2].to_ascii_lowercase());
    (old != new).then_some((old, new))
}

fn previous_name(
    messages: &[ChatMessage],
    forgotten: &BTreeSet<String>,
    query: &str,
) -> Option<String> {
    let mut names = BTreeSet::new();
    for message in messages {
        let Some(text) = learning::episode_text(message) else {
            continue;
        };
        if forgotten.contains(&fingerprint(&text)) {
            continue;
        }
        if let Some((old, new)) = rename(&text) {
            if query.contains(&new) {
                names.insert(old);
            }
        }
    }
    if names.len() != 1 {
        return None;
    }
    names.pop_first()
}

pub(super) fn recall(
    history: &ChatHistoryManager,
    forgotten: &BTreeSet<String>,
    query: &str,
    topics: &BTreeSet<String>,
    window: &Window,
) -> Result<Vec<Value>, String> {
    let search = |terms: &BTreeSet<String>| {
        history
            .moss_recall_candidates(window.start, window.through, terms, tokenize)
            .map_err(|err| err.to_string())
    };
    let rows = search(topics)?;
    let Some(old) = previous_name(&rows, forgotten, query) else {
        return Ok(select(&rows, forgotten, query, topics, window));
    };
    // Keep a distinct candidate window for the former name. Re-read both
    // the link and its hits together, so a removal during lookup takes effect.
    let older = search(&keywords(&old))?;
    let times = rows
        .iter()
        .chain(&older)
        .map(|row| row.timestamp)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let live = history
        .moss_originals(&times)
        .map_err(|err| err.to_string())?;
    let mut expanded = topics.clone();
    if previous_name(&live, forgotten, query).as_deref() == Some(&old) {
        // Require an entire old name, not an incidental character pair.
        expanded.insert(old);
    }
    Ok(select(&live, forgotten, query, &expanded, window))
}

#[cfg(test)]
#[path = "MossArchiveRecallTests.rs"]
mod tests;
