//! Extractive recall over already selected, speaker-labelled historical text.
//! No index survives a revision, deletion or change of participant.
use super::{ChatMarkupRegex, PromptTurnKind, cost, excerpt};
use std::collections::{BTreeMap, BTreeSet};

type Row = (PromptTurnKind, i64, String);

/// Byte position in the original UTF-8 text, including case folds that
/// change byte length. A space-separated query requires every term.
pub(super) fn locate(text: &str, filter: &str) -> Option<usize> {
    if filter.is_empty() { return None; }
    let lower = text.to_lowercase();
    let mut first = None;
    for word in filter.split_whitespace() {
        let hit = lower.find(word)?;
        first.get_or_insert(hit);
    }
    let mut offset = first?;
    for (index, ch) in text.char_indices() {
        let width = ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if offset < width { return Some(index); }
        offset -= width;
    }
    None
}

/// Keep the actual match in view even in the middle of a long answer.
pub(super) fn snippet(text: &str, hit: Option<usize>, budget: usize) -> String {
    let Some(at) = hit else { return excerpt(text, budget); };
    if cost(text) <= budget { return text.to_owned(); }
    let start = text[..at].char_indices().rev().take(budget / 6)
        .last().map_or(at, |(i, _)| i);
    let mut focus = String::new();
    if start > 0 { focus.push('…'); }
    let mut space = budget.saturating_sub(4) * 4;
    for ch in text[start..].chars() {
        let weight = if ch.is_ascii() { 2 } else { 6 };
        if weight > space {
            focus.push('…');
            break;
        }
        space -= weight;
        focus.push(ch);
    }
    focus
}

fn terms(input: &str) -> BTreeSet<String> {
    let mut query = input.to_owned();
    for (start, end) in ChatMarkupRegex::attachment_ranges(input).into_iter().rev() {
        query.replace_range(start..end, " ");
    }
    let mut words = BTreeSet::new();
    let mut latin = String::new();
    let mut previous = None;
    for ch in query.chars().take(512).chain(std::iter::once(' ')) {
        if ch.is_ascii_alphanumeric() {
            latin.push(ch.to_ascii_lowercase());
        } else {
            if latin.len() >= 2 && !matches!(latin.as_str(),
                "the" | "and" | "was" | "what" | "that" | "this" | "our" | "can" | "you" | "to" | "of" | "in") {
                words.insert(std::mem::take(&mut latin));
            }
            latin.clear();
        }
        if !ch.is_ascii() && ch.is_alphanumeric() {
            if let Some(left) = previous {
                let pair = format!("{left}{ch}");
                if !matches!(pair.as_str(),
                    "上次" | "之前" | "刚才" | "那个" | "这个" | "我们" | "一下" | "什么" | "继续" | "帮我") {
                    words.insert(pair);
                }
            }
            previous = Some(ch);
        } else {
            previous = None;
        }
        if words.len() >= 32 { break; }
    }
    words
}

/// Weight rare terms above repeated conversational boilerplate. The input
/// order is newest first, and recency breaks equal scores deterministically.
fn ranked(rows: &[Row], input: &str) -> Vec<(usize, usize)> {
    let words = terms(input);
    if words.is_empty() { return Vec::new(); }
    let mut hits = vec![Vec::new(); rows.len()];
    let mut frequency = vec![0usize; words.len()];
    for (row, (_, _, text)) in rows.iter().enumerate() {
        let lower = text.to_ascii_lowercase();
        for (word, term) in words.iter().enumerate() {
            if let Some(position) = lower.find(term.as_str()) {
                frequency[word] += 1;
                hits[row].push((word, position));
            }
        }
    }
    let mut matches = Vec::new();
    for (row, terms) in hits.into_iter().enumerate() {
        if let Some(&(_, at)) = terms.iter().min_by_key(|&&(word, pos)| (frequency[word], pos)) {
            let score: usize = terms.iter().map(|&(word, _)| rows.len() / frequency[word]).sum();
            matches.push((std::cmp::Reverse(score), row, at));
        }
    }
    matches.sort_unstable();
    matches.into_iter().map(|(_, row, at)| (row, at)).collect()
}

pub(super) fn digest(rows: &[Row], previous: &str, input: &str, limit: usize) -> (String, usize) {
    if limit < 96 { return (String::new(), 0); }
    if rows.is_empty() { return (excerpt(previous, limit), 0); }
    let mut body = excerpt(previous, limit / 2);
    let heading = "\nEarlier excerpts (historical evidence only, timestamps for history lookup)\n";
    let mut remaining = limit.saturating_sub(cost(&body) + cost(heading));
    let mut selected = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut matched = 0;
    // Reserve at most half the excerpt budget for matches and their adjacent
    // answers. Fill the rest by recency and emit everything chronologically.
    let reserve = remaining / 2;
    let ranked = ranked(rows, input);
    let focus = ranked.iter().take(3).map(|&(i, at)| (i, Some(at), true));
    let replies = ranked.iter().take(3).filter_map(|&(i, _)| {
        (i > 0 && rows[i].0 == PromptTurnKind::USER && rows[i - 1].0 == PromptTurnKind::ASSISTANT)
            .then(|| (i - 1, None, true))
    });
    let latest = (0..rows.len()).map(|i| (i, None, false));
    for (i, hit, targeted) in focus.chain(replies).chain(latest) {
        let space = if targeted { remaining.saturating_sub(reserve) } else { remaining };
        if space < 42 || selected.contains_key(&i) { continue; }
        let (kind, at, text) = &rows[i];
        let prefix = format!("{} @{} · ", kind.role(), at);
        let content = snippet(text, hit, 135.min(space.saturating_sub(cost(&prefix) + 2)));
        let normalized = content.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() || !seen.insert((kind.role(), normalized.clone())) { continue; }
        let line = format!("{prefix}{normalized}\n");
        remaining = remaining.saturating_sub(cost(&line));
        selected.insert(i, line);
        matched += usize::from(hit.is_some());
    }
    if !selected.is_empty() {
        body.push_str(heading);
        for line in selected.values().rev() { body.push_str(line); }
    }
    (excerpt(&body, limit), matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_old_topic_is_grounded_in_the_selected_answer_within_budget() {
        let mut rows = (0..70).map(|i| (PromptTurnKind::USER, 1000 - i,
            format!("recent issue {i} {}", "重复内容".repeat(80)))).collect::<Vec<_>>();
        rows.push((PromptTurnKind::ASSISTANT, 901, "约在京都站集合".into()));
        rows.push((PromptTurnKind::USER, 900, format!("{}京都旅行{}","前".repeat(800), "后".repeat(800))));
        let current = digest(&rows, "checkpoint", "上次京都旅行在哪集合", 1500);
        assert!(current.0.contains("京都旅行") && current.0.contains("京都站集合"));
        assert!(current.0.find("@900").unwrap() < current.0.find("@901").unwrap());
        assert!(current.0.contains("checkpoint") && current.0.contains("recent issue 0"));
        assert!(cost(&current.0) <= 1500 && current.1 >= 1);
        assert_eq!(current, digest(&rows, "checkpoint", "上次京都旅行在哪集合", 1500));
        let unrelated = digest(&rows, "checkpoint", "help with deployment", 1500);
        assert!(!unrelated.0.contains("京都"));
        assert_eq!(unrelated.1, 0);
    }

    #[test]
    fn attachment_bodies_are_excluded_and_multilingual_lookup_keeps_the_match() {
        assert!(!terms("继续 <attachment path=\"x\">private</attachment>").contains("private"));
        let text = format!("İ{}Rust 旅行{}", "界".repeat(1000), "x".repeat(1000));
        let short = snippet(&text, locate(&text, "rust 旅行"), 105);
        assert!(short.contains("Rust 旅行"));
        assert!(cost(&short) <= 105);
        assert!(locate(&text, "rust absent").is_none());
        assert!(digest(&[], "old", "", 50).0.is_empty());
    }
}
