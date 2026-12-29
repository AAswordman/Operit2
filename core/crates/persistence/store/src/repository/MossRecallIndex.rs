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
        let mut votes: BTreeMap<i64, usize> = BTreeMap::new();
        for term in keywords {
            if let Some(set) = self.postings.get(&token(term)) {
                let weight = 1 + 256 / (set.len() + 1);
                for at in set.range(start..=through) {
                    *votes.entry(*at).or_default() += weight;
                }
            }
        }
        let mut ordered = votes.into_iter().collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|(at, n)| std::cmp::Reverse((*n, *at)));
        ordered.truncate(MOSS_PROMPT_ROWS as usize);
        let mut ids = ordered.into_iter().map(|(at, _)| at).collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }
}

impl ChatHistoryManager {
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
        let mut current = BTreeMap::new();
        for row in rows {
            current.insert(row.get::<_, i64>(0)?, row.get::<_, String>(1)?);
        }
        let obsolete = index
            .entries
            .iter()
            .filter_map(|(at, (digest, _))| (current.get(at) != Some(digest)).then_some(*at))
            .collect::<Vec<_>>();
        for at in obsolete {
            index.remove(at)
        }
        let missing = current
            .keys()
            .filter(|at| !index.entries.contains_key(*at))
            .copied()
            .collect::<Vec<_>>();
        for chunk in missing.chunks(96) {
            for original in self.moss_originals(chunk)? {
                let at = original.timestamp;
                let Some(turn) = original.pluginExtensions.get("host.moss.turn") else {
                    continue;
                };
                if turn["inputDigest"].as_str() != Some(current[&at].as_str()) {
                    continue;
                }
                index.replace(at, current[&at].clone(), tokenize(&original));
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
}
