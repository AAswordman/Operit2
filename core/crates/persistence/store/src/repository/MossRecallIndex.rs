//! Identity-scoped, disposable lexical postings. No saved copy of chat text.
//! Source versions are checked again when reading a hit. The runtime decides
//! which authenticated messages and search terms are eligible.
use super::*;
use std::{
    collections::BTreeSet,
    hash::{DefaultHasher, Hash, Hasher},
};

#[derive(Default)]
pub(super) struct Index {
    entries: BTreeMap<i64, (String, Vec<u64>)>,
    postings: HashMap<u64, BTreeSet<i64>>,
}

fn token(term: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    term.hash(&mut hash);
    hash.finish()
}
impl Index {
    fn remove(&mut self, at: i64) {
        if let Some((_, keys)) = self.entries.remove(&at) {
            for id in keys {
                if let Some(set) = self.postings.get_mut(&id) {
                    set.remove(&at);
                    if set.is_empty() {
                        self.postings.remove(&id);
                    }
                }
            }
        }
    }

    fn replace(&mut self, at: i64, digest: String, terms: BTreeSet<String>) {
        self.remove(at);
        let keys = terms.iter().map(|s| token(s)).collect::<Vec<_>>();
        for id in &keys {
            self.postings.entry(*id).or_default().insert(at);
        }
        self.entries.insert(at, (digest, keys));
    }

    fn rank(&self, keywords: &BTreeSet<String>, start: i64, through: i64) -> Vec<i64> {
        if through < start {
            return vec![];
        }
        if keywords.is_empty() {
            return self
                .entries
                .range(start..=through)
                .rev()
                .filter(|(_, (_, terms))| !terms.is_empty())
                .take(MOSS_PROMPT_ROWS as usize)
                .map(|(at, _)| *at)
                .collect();
        }
        // Merge newest first. Once the weakest retained hit matches the
        // combined weight of every still-open list, older ties cannot win.
        use std::{cmp::Reverse, collections::BinaryHeap};
        let limit = MOSS_PROMPT_ROWS as usize;
        let mut lists = Vec::new();
        let mut heads = BinaryHeap::new();
        let mut possible = 0;
        for set in keywords.iter().filter_map(|word| self.postings.get(&token(word))) {
            let mut times = set.range(start..=through).rev();
            if let Some(&at) = times.next() {
                let weight = 1 + 256 / (set.len() + 1);
                possible += weight;
                heads.push((at, lists.len()));
                lists.push((times, weight));
            }
        }
        let mut best = BinaryHeap::with_capacity(limit);
        let mut score = 0;
        while let Some((at, i)) = heads.pop() {
            let (times, weight) = &mut lists[i];
            score += *weight;
            if let Some(&next) = times.next() {
                heads.push((next, i));
            } else {
                possible -= *weight;
            }
            if heads.peek().is_some_and(|&(next, _)| next == at) { continue; }
            let hit = Reverse((score, at));
            if best.len() < limit {
                best.push(hit);
            } else if let Some(mut weakest) = best.peek_mut() {
                if hit < *weakest { *weakest = hit; }
            }
            if best.len() == limit && best.peek().is_some_and(|Reverse((n, _))| *n >= possible) {
                break;
            }
            score = 0;
        }
        let mut ids: Vec<_> = best.into_iter().map(|Reverse((_, at))| at).collect();
        ids.sort_unstable();
        ids
    }
}

impl ChatHistoryManager {
    /// An opt-in or edit fence includes every sender and visibility state.
    pub fn moss_latest_timestamp(&self) -> ChatHistoryManagerResult<i64> {
        Ok(self.database.store().queryScalar(
            "SELECT COALESCE(MAX(timestamp), 0) FROM messages WHERE chatId = ?1", sqliteParams![MOSS_CHAT_ID],
        )?)
    }

    /// Assistants count toward the recent window, but their bodies are never
    /// needed when verifying a user's original input.
    pub fn moss_recent_inputs(&self, through: i64) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.moss_window(through, MOSS_PROMPT_ROWS, true)
    }

    /// A single base markdown part is the only original user projection.
    /// Neither attachments, alternate messages, assistants, reasoning nor
    /// tool bodies are hydrated on this path. Selection is checked in SQL.
    pub fn moss_originals(&self, times: &[i64]) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        if times.len() > (2 * MOSS_PROMPT_ROWS) as usize {
            return Err(ChatHistoryManagerError::IllegalArgument(
                "MOSS recall batch exceeds two windows.".into(),
            ));
        }
        if times.is_empty() {
            return Ok(Vec::new());
        }
        let slots = vec!["?"; times.len()].join(",");
        let mut params = sqliteParams![MOSS_CHAT_ID];
        params.extend(times.iter().map(crate::SqliteStore::toSqliteValue));
        let rows=self.database.store().queryRows(&format!(
            "SELECT m.timestamp,m.pluginExtensions,p.content
             FROM messages m JOIN message_parts p
               ON m.chatId=p.chatId AND p.messageTimestamp=m.timestamp AND p.variantIndex=0
             WHERE m.chatId=? AND m.timestamp IN ({slots})
               AND m.sender='user' AND m.selectedVariantIndex=0 AND m.displayMode!='HIDDEN_PLACEHOLDER'
               AND p.kind='markdown' AND p.incomplete=0 AND length(p.content)<=1000
               AND NOT EXISTS (SELECT 1 FROM message_parts extra WHERE extra.chatId=p.chatId
                  AND extra.messageTimestamp=p.messageTimestamp AND extra.variantIndex=0 AND extra.partId<>p.partId)
             ORDER BY m.timestamp"),params)?;
        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            let mut m =
                ChatMessage::new_with_markdown_timestamp("user".into(), row.get(2)?, row.get(0)?);
            m.pluginExtensions =
                crate::PluginExtensions::decodePluginExtensions(&row.get::<_, String>(1)?)?;
            records.push(m)
        }
        Ok(records)
    }

    /// Refresh only changed records, including inserts arriving out of order
    /// from Space. Search does not depend on the newest assistant summary.
    pub fn moss_recall_candidates(
        &self,
        start: i64,
        through: i64,
        keywords: &BTreeSet<String>,
        tokenize: fn(&ChatMessage) -> BTreeSet<String>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let mut index = self.moss_recall.lock().map_err(|_| {
            ChatHistoryManagerError::IllegalState("MOSS recall index is unavailable.".into())
        })?;
        let rows = self.database.store().queryRows(
            r#"SELECT timestamp,
            json_extract(pluginExtensions,'$."host.moss.turn".inputDigest')
            FROM messages WHERE chatId=?1 AND sender='user'
            AND displayMode!='HIDDEN_PLACEHOLDER' AND selectedVariantIndex=0
            AND instr(pluginExtensions,'host.moss.turn')>0
            AND json_type(pluginExtensions,'$."host.moss.turn".inputDigest')='text'
            ORDER BY timestamp"#,
            sqliteParams![MOSS_CHAT_ID],
        )?;
        // Both sequences are chronological. Only changes need a second copy.
        let mut known = index.entries.iter().peekable();
        let mut missing = BTreeMap::new();
        let mut obsolete = Vec::new();
        for row in rows {
            let at = row.get::<_, i64>(0)?;
            let digest = row.get::<_, String>(1)?;
            while let Some((&gone, _)) = known.next_if(|&(&t, _)| t < at) {
                obsolete.push(gone);
            }
            if let Some((_, (old, _))) = known.next_if(|&(&t, _)| t == at) {
                if *old == digest { continue; }
                obsolete.push(at);
            }
            missing.insert(at, digest);
        }
        obsolete.extend(known.map(|(&at, _)| at));
        for at in obsolete { index.remove(at); }
        let times = missing.keys().copied().collect::<Vec<_>>();
        for chunk in times.chunks(MOSS_PROMPT_ROWS as usize) {
            for original in self.moss_originals(chunk)? {
                let at = original.timestamp;
                let Some(turn) = original.pluginExtensions.get("host.moss.turn") else {
                    continue;
                };
                let digest = missing.remove(&at).expect("one original per requested timestamp");
                if turn["inputDigest"].as_str() == Some(digest.as_str()) {
                    index.replace(at, digest, tokenize(&original));
                }
            }
        }
        let hits = index.rank(keywords, start, through);
        drop(index);
        self.moss_originals(&hits)
    }

    pub fn clear_moss_recall_index(&self) -> ChatHistoryManagerResult<()> {
        let mut index = self.moss_recall.lock().map_err(|_| {
            ChatHistoryManagerError::IllegalState("MOSS recall index is unavailable.".into())
        })?;
        *index = Index::default();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recall_postings_update_out_of_order_and_confine_time_ranges() {
        let mut index = Index::default();
        let topic = BTreeSet::from(["白昼".into()]);
        index.replace(500, "v2".into(), topic.clone());
        index.replace(10, "v1".into(), topic.clone());
        assert_eq!(index.rank(&topic, 0, 400), vec![10]);
        index.replace(10, "edit".into(), BTreeSet::from(["晚上".into()]));
        assert_eq!(index.rank(&topic, 0, 900), vec![500]);
        index.remove(500);
        assert!(index.rank(&topic, 0, 900).is_empty());
        assert!(!index.postings.contains_key(&token("白昼")));
    }

    #[test]
    fn moss_top_window_matches_full_weighted_ranking_across_ties_and_rare_hits() {
        let mut index = Index::default();
        let words = BTreeSet::from(["常见".into(), "同组".into(), "少见".into(), "无命中".into()]);
        for at in 1..=800 {
            let mut terms = BTreeSet::from(["常见".into()]);
            if at % 3 == 0 { terms.insert("同组".into()); }
            if at == 7 || at == 23 { terms.insert("少见".into()); }
            index.replace(at, at.to_string(), terms);
        }
        for (start, end) in [(0, 800), (10, 500), (100, 800), (790, 800), (20, 3)] {
            let mut full = (start..=end).map(|at| {
                let votes: usize = index.postings.values().filter(|list| list.contains(&at))
                    .map(|list| 1 + 256 / (list.len() + 1)).sum();
                (votes, at)
            }).filter(|&(votes, _)| votes > 0).collect::<Vec<_>>();
            full.sort_unstable();
            let mut expected: Vec<_> = full.into_iter().rev().take(MOSS_PROMPT_ROWS as usize)
                .map(|(_, at)| at).collect();
            expected.sort_unstable();
            assert_eq!(index.rank(&words, start, end), expected);
        }
    }
}
