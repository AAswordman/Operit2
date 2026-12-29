//! Versioned node-local MOSS interests. Only the runtime evaluates evidence.
//! A single atomic preferences edit covers the current decision, its history
//! and evidence. No Space propagation or external access is implied.
use crate::PreferencesDataStore::{
    stringPreferencesKey, CoreNodeStateStore, Preferences, PreferencesDataStoreError as Error,
};
use operit_host_api::RuntimeStorageHost;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

const FILE: &str = "runtime/moss/interests.preferences.json";
const RECORD: &str = "interests";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Fact {
    Number(i64),
    Flag(bool),
    Text(String),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    Eq,
    Lt,
    Lte,
    Gt,
    Gte,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub key: String,
    pub op: Operator,
    pub value: Fact,
}

/// A reference to the original selected submission, never a copy of its text.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submission {
    pub timestamp: i64,
    pub turn: String,
    pub digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decision {
    pub version: u64,
    pub at: i64,
    pub reason: String,
    pub conditions: Vec<Condition>,
    pub submission: Option<Submission>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Observation {
    pub version: u64,
    pub at: i64,
    pub observed_at: i64,
    pub expires_at: Option<i64>,
    pub source: String,
    pub variant: String,
    /// Withdrawn values are removed. Their keys remain so older values in
    /// the same source slot cannot silently become current again.
    pub facts: BTreeMap<String, Option<Fact>>,
    pub submission: Option<Submission>,
    pub withdrawn_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Paused,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Interest {
    pub id: String,
    pub title: String,
    pub version: u64,
    pub status: Status,
    pub updated_at: i64,
    pub decisions: Vec<Decision>,
    pub observations: Vec<Observation>,
    pub last_offer: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    revision: u64,
    items: BTreeMap<String, Interest>,
}

fn load(data: &Preferences) -> Result<Book, Error> {
    let Some(value) = data.get(&stringPreferencesKey(RECORD)) else {
        return Ok(Book::default());
    };
    let book: Book = serde_json::from_value(value.clone())?;
    for (key, item) in &book.items {
        if item.id != *key
            || item.version == 0
            || item.version > book.revision
            || item.decisions.is_empty()
        {
            return Err(Error::Message("Invalid MOSS interest record.".into()));
        }
    }
    Ok(book)
}

pub struct InterestStore(CoreNodeStateStore);

impl InterestStore {
    pub fn new(host: Arc<dyn RuntimeStorageHost>) -> Self {
        Self(
            CoreNodeStateStore::newWithStorage(host, FILE).withSchema(1, |from, _| match from {
                0 => Ok(()),
                _ => Err(Error::MissingMigration { from, to: from + 1 }),
            }),
        )
    }

    pub fn items(&self) -> Result<BTreeMap<String, Interest>, String> {
        load(&self.0.data().map_err(|e| e.to_string())?)
            .map(|book| book.items)
            .map_err(|e| e.to_string())
    }

    /// Version zero creates a new id. The counter survives erasure, so that
    /// a revision for an old item can never mutate a new item with the same id.
    pub fn edit<T>(
        &self,
        id: &str,
        expected: u64,
        f: impl FnOnce(Option<Interest>, u64) -> Result<(Option<Interest>, T), String>,
    ) -> Result<T, String> {
        self.0
            .try_edit_result(|prefs| -> Result<T, Error> {
                let mut book = load(prefs)?;
                let old = book.items.remove(id);
                if old.as_ref().map_or(0, |entry| entry.version) != expected {
                    return Err(Error::Message(
                        "关注记录已变化，请重新读取版本后再操作。".into(),
                    ));
                }
                let next = book
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| Error::Message("Interest revision overflow.".into()))?;
                let (item, result) = f(old, next).map_err(Error::Message)?;
                if let Some(item) = item {
                    if item.id != id || item.version != next || item.decisions.is_empty() {
                        return Err(Error::Message("Invalid MOSS interest update.".into()));
                    }
                    book.items.insert(id.to_owned(), item);
                }
                book.revision = next;
                prefs.set(&stringPreferencesKey(RECORD), serde_json::to_value(book)?);
                Ok(result)
            })
            .map_err(|e| e.to_string())
    }
}
