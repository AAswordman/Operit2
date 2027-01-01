//! Equivalent history replacement. Payloads retire only after their whole atomic effect is covered.
use super::{digest, newer, Data, Edit, Path, Revision, Snapshot, Target, Transaction};
use crate::SyncOperationStore::{SyncOperation, SyncOperationSemantics};
use operit_host_api::{HostError, HostResult, RuntimeSqliteTransaction, SqliteValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "full")]
use crate::{
    SqliteStore::{SqliteStore, SqliteStoreError, SqliteTransaction},
    SyncOperationStore::{SyncOperationKnowledge, SyncReceipt},
};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS _operit_compacted(
 id TEXT PRIMARY KEY, origin TEXT NOT NULL, sequence INTEGER NOT NULL,
 business_time INTEGER NOT NULL, fingerprint TEXT NOT NULL, retired INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS _operit_compacted_origin ON _operit_compacted(origin,sequence);
CREATE INDEX IF NOT EXISTS _operit_compacted_time ON _operit_compacted(business_time);
CREATE TABLE IF NOT EXISTS _operit_compaction_scopes(
 scope TEXT NOT NULL,id TEXT NOT NULL,PRIMARY KEY(scope,id));
CREATE INDEX IF NOT EXISTS _operit_compaction_ids ON _operit_compaction_scopes(id);
CREATE TABLE IF NOT EXISTS _operit_transaction_initialization(id INTEGER PRIMARY KEY CHECK(id=1),
 operation_id TEXT NOT NULL,origin TEXT NOT NULL,sequence INTEGER NOT NULL,original TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _operit_initialization_metadata(id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _operit_initialization_coverage(id TEXT PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS _operit_initialization_coverage_ranges(
 origin TEXT NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL,
 PRIMARY KEY(origin,first)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS _operit_compaction_progress(version INTEGER PRIMARY KEY);";

fn text(value: &str) -> SqliteValue {
    SqliteValue::Text(value.into())
}
fn error(value: impl std::fmt::Display) -> HostError {
    HostError::new(value.to_string())
}

/// Replaces a correction's separate replay checkpoint with an actual, exportable initialization.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Initialization {
    pub data: Data,
    pub covered: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<serde_json::Value>,
}
impl Initialization {
    pub fn from_snapshot(snapshot: impl Into<Self>) -> Self { snapshot.into() }
    pub fn snapshot(&self, node: &str, generation: u64) -> Snapshot {
        Snapshot {
            damage: None,
            node: node.into(),
            generation,
            data: self.data.clone(),
            covered: self.covered.clone(),
        }
    }
    /// Encodes an initialization, leasing a blob when a SQL snapshot exceeds the inline limit.
    pub async fn operation(self, domain: &str, encrypted: bool) -> super::Result<SyncOperation> {
        #[cfg(feature = "full")]
        if self.data.sql.is_some() {
            return super::sql_snapshot::publish_operation(self, domain, encrypted).await;
        }
        self.inline_operation(domain, encrypted)
    }

    /// Encodes a fully inline initialization, such as a preferences baseline.
    pub fn inline_operation(mut self, domain: &str, encrypted: bool) -> super::Result<SyncOperation> {
        #[cfg(feature = "full")]
        if self.data.sql.is_some() { return Err("Disk-backed SQL initialization requires the SQL encoder".into()); }
        let values = std::mem::take(&mut self.data.values);
        let mut payload = serde_json::json!({"storagePath":self.data.owner.path,"schemaVersion":self.data.owner.format,
            "encrypted":encrypted,"initialization":self});
        payload["initialization"]["data"]["values"] = serde_json::Value::Object(values.into_iter().collect());
        payload.sort_all_objects();
        let origin = format!("~init:{}", digest(&(domain, &payload))?);
        Ok(SyncOperation {
            opId: format!("{origin}:1"),
            originDeviceId: origin,
            sequence: 1,
            domain: domain.into(),
            entityType: "initialization".into(),
            entityId: self.data.owner.path.clone(),
            operation: "initialize".into(),
            semantics: SyncOperationSemantics::Transaction,
            payload,
            createdAt: self.data.revision.as_ref().map_or(0, |r| r.createdAt),
            schemaVersion: 1,
        })
    }
    /// Checks the immutable envelope without materializing a second copy of its business payload.
    /// Owner decoding still validates the complete schema when applying the transaction.
    pub fn validate_identity(operation: &SyncOperation) -> super::Result<bool> {
        if operation.operation != "initialize" || operation.entityType != "initialization" { return Ok(false); }
        let Some(payload) = operation.payload.as_object() else { return Ok(false); };
        let Some(data) = payload.get("initialization").and_then(|v|v.get("data")) else { return Ok(false); };
        let Some(path) = data.get("owner").and_then(|v|v.get("path")).and_then(serde_json::Value::as_str) else { return Ok(false); };
        let Some(format) = data.get("owner").and_then(|v|v.get("format")).and_then(serde_json::Value::as_u64) else { return Ok(false); };
        let created = data.get("revision").and_then(|v|v.get("createdAt")).and_then(serde_json::Value::as_i64).unwrap_or(0);
        let origin = format!("~init:{}", digest(&(&operation.domain, super::CanonicalValue(&operation.payload)))?);
        Ok(payload.len() == 4 && payload.get("encrypted").is_some_and(serde_json::Value::is_boolean)
            && payload.get("storagePath").and_then(serde_json::Value::as_str) == Some(path)
            && payload.get("schemaVersion").and_then(serde_json::Value::as_u64) == Some(format)
            && operation.originDeviceId == origin && operation.opId == format!("{origin}:1")
            && operation.sequence == 1 && operation.createdAt == created && operation.schemaVersion == 1
            && operation.semantics == SyncOperationSemantics::Transaction && operation.entityId == path)
    }

    pub fn decode(operation: &SyncOperation) -> super::Result<Option<Self>> {
        if operation.operation != "initialize" || operation.entityType != "initialization" {
            return Ok(None);
        }
        let mut value = Self::deserialize(&operation.payload["initialization"]).map_err(|e| e.to_string())?;
        // Values and increment histories can each dwarf the rest of the checkpoint.
        // Compare them in place instead of building a second JSON tree for every edit.
        let values = std::mem::take(&mut value.data.values);
        let additions = std::mem::take(&mut value.data.additions);
        let canonical = serde_json::to_value(&value).map_err(|e| e.to_string())?;
        value.data.values = values;
        value.data.additions = additions;
        let raw = operation.payload["initialization"].as_object().ok_or("Invalid initialization")?;
        let data = raw["data"].as_object().ok_or("Invalid initialization data")?;
        let expected = canonical["data"].as_object().ok_or("Invalid canonical data")?;
        let canonical = canonical.as_object().ok_or("Invalid canonical initialization")?;
        // Typed decoding already required every Addition and Revision field and its type.
        // Reject extra fields and sequence representations of either struct as before.
        let additions = data.get("additions").and_then(serde_json::Value::as_object).is_some_and(|scopes| scopes.values().all(|scope|
            scope.as_array().is_some_and(|items| items.iter().all(|item|
                item.as_object().is_some_and(|fields| fields.len() == 2)
                && item["revision"].as_object().is_some_and(|fields| fields.len() == 3)))));
        let matches = additions && raw.len() == canonical.len()
            && canonical.iter().all(|(key,value)| key == "data" || raw.get(key) == Some(value))
            && data.len() == expected.len()
            && expected.iter().all(|(key,value)| matches!(key.as_str(), "values" | "additions") || data.get(key) == Some(value))
            && data.get("values").and_then(serde_json::Value::as_object).is_some_and(|values| values.len() == value.data.values.len()
                && value.data.values.iter().all(|(key,value)| values.get(key) == Some(value)));
        if !matches || !Self::validate_identity(operation)? {
            return Err("Invalid initialization transaction identity".into());
        }
        Ok(Some(value))
    }
}

impl From<Snapshot> for Initialization {
    fn from(snapshot: Snapshot) -> Self {
        Self { data: snapshot.data, covered: snapshot.covered, definition: None }
    }
}

impl From<&Snapshot> for Initialization {
    fn from(snapshot: &Snapshot) -> Self { snapshot.clone().into() }
}

/// A footprint includes every effect of an atomic transaction. Only absolute
/// assignments can cover earlier effects; increments never cover each other.
#[derive(Clone, Debug)]
struct Effect {
    owner: String,
    key: String,
    path: Vec<Path>,
    absolute: bool,
    creation: bool,
}

fn effects(transaction: &Transaction) -> super::Result<Vec<Effect>> {
    let Target::Data(owner) = &transaction.target else {
        return Ok(Vec::new());
    };
    let owner = serde_json::to_string(owner).map_err(|e| e.to_string())?;
    let mut effects = Vec::new();
    let mut push = |key: &str, path: &[Path], absolute: bool, creates: bool| {
        // Array writes can create/reorder identities, and positional deletions
        // shift siblings. Their containing array must be replaced before the
        // original is disposable; equality of item paths is not a proof.
        let array = path.iter().position(|part| {
            matches!(part, Path::Item(_))
                || matches!(part, Path::Field(field) if field.parse::<usize>().is_ok())
        });
        effects.push(Effect {
            owner: owner.clone(),
            key: key.into(),
            path: array.map_or_else(|| path.to_vec(), |index| path[..index].to_vec()),
            absolute: absolute && array.is_none(),
            creation: false,
        });
        // A child write can leave an empty ancestor object after a later child
        // deletion. Keep that creation unless a later write recreates the same
        // container, or an absolute ancestor replacement removes it entirely.
        if creates {
            for end in 0..array.unwrap_or(path.len()) {
                effects.push(Effect {
                    owner: owner.clone(),
                    key: key.into(),
                    path: path[..end].to_vec(),
                    absolute: false,
                    creation: true,
                });
            }
        }
    };
    for edit in &transaction.edits {
        match edit {
            Edit::Set { key, path, .. } => push(key, path, true, true),
            Edit::Delete { key, path } => push(key, path, true, false),
            Edit::Increment { key, path, .. } => push(key, path, false, true),
            Edit::Patch { key, set, delete } => {
                for field in set.keys() {
                    push(key, &[Path::Field(field.clone())], true, true);
                }
                for field in delete {
                    push(key, &[Path::Field(field.clone())], true, false);
                }
            }
            Edit::ReplaceRecords { prefix, .. } => push(prefix, &[Path::Records], true, false),
        }
    }
    Ok(effects)
}

/// Exact absolute footprints for owners using the indexed replacement ledger.
pub fn scopes(transaction: &Transaction) -> super::Result<Option<BTreeSet<String>>> {
    let effects = effects(transaction)?;
    if effects.is_empty() || effects.iter().any(|effect| !effect.absolute) {
        return Ok(None);
    }
    effects
        .into_iter()
        .map(|effect| {
            let owner: super::Owner =
                serde_json::from_str(&effect.owner).map_err(|e| e.to_string())?;
            serde_json::to_string(&(owner, effect.key, effect.path)).map_err(|e| e.to_string())
        })
        .collect::<super::Result<BTreeSet<_>>>()
        .map(Some)
}

/// Select whole originals using ancestor and namespace coverage. A partial
/// winner, an unabsorbed increment, or a referenced original remains intact.
pub fn superseded<'a>(
    transactions: impl IntoIterator<Item = &'a Transaction>,
) -> super::Result<BTreeSet<String>> {
    let mut footprints = Footprints::default();
    for tx in super::unique(transactions, |tx| &tx.id)?.into_values() {
        footprints.insert(tx)?;
    }
    footprints.superseded()
}

/// Only keys, paths and revisions participate in coverage. Values may be released after replay.
#[derive(Default)]
pub(crate) struct Footprints(BTreeMap<String, (Revision, Target, Vec<Effect>)>);

impl Footprints {
    /// Preserve the effects of each atomic original as one retirement candidate.
    fn insert(&mut self, tx: &Transaction) -> super::Result<()> {
        self.0.insert(tx.id.clone(), (tx.revision.clone(), tx.target.clone(), effects(tx)?));
        Ok(())
    }

    /// Imports and portable declarations remain immutable even after normalization.
    pub(crate) fn preference(&mut self, tx: &Transaction) -> super::Result<()> {
        if !tx.id.starts_with("~import:") && tx.edits.iter().all(|edit|
            !crate::PluginPreferenceSchema::reserved(edit.key()) && edit.key() != crate::PreferenceMerge::PLUGIN_MERGE_DECLARATION_KEY) {
            self.insert(tx)?;
        }
        Ok(())
    }

    /// The replayed version of an original replaces its archived routing and format.
    pub(crate) fn extend(&mut self, mut replayed: Self) { self.0.append(&mut replayed.0); }

    /// Preserve clock-regression barriers and explicit references before testing coverage.
    pub(crate) fn superseded(&self) -> super::Result<BTreeSet<String>> {
        let mut origins = super::OriginQueues::new();
        let mut protected = BTreeSet::new();
        for (id, (revision, target, effects)) in &self.0 {
            if let Target::Transaction(reference) = target { protected.insert(reference); }
            super::enqueue(&mut origins, revision.clone(), (id, revision, target, effects))?;
        }
        let mut clocks = BTreeMap::new();
        let mut regressed = BTreeSet::new();
        let transactions = super::by_revision(origins).collect::<Vec<_>>();
        for &(_, revision, target, _) in &transactions {
            let previous = clocks.insert(&revision.originDeviceId, revision.createdAt);
            if previous.is_some_and(|time| time > revision.createdAt) {
                regressed.insert(serde_json::to_string(target).map_err(|e| e.to_string())?);
            }
        }
        let mut assignments = BTreeMap::new();
        let mut creations = BTreeMap::new();
        let mut candidates = Vec::new();
        for (id, revision, target, effects) in transactions {
            if protected.contains(id) || regressed.contains(&serde_json::to_string(target).map_err(|e| e.to_string())?) { continue; }
            for effect in effects.iter().filter(|effect| effect.absolute || effect.creation) {
                let key = (effect.owner.as_str(), effect.key.as_str(), effect.path.as_slice());
                let index = if effect.creation { &mut creations } else { &mut assignments };
                let winner = index.entry(key).or_insert(revision);
                if newer(revision, winner) { *winner = revision; }
            }
            candidates.push((id, revision, effects));
        }
        let covered = |effect: &Effect, revision: &Revision| {
            let wins = |key: &str, path: &[Path]| {
                assignments.get(&(effect.owner.as_str(), key, path))
                    .is_some_and(|winner| newer(winner, revision))
            };
            // A whole namespace replaces every matching key, including identities
            // absent locally and nested namespace replacements.
            if effect.key.char_indices().map(|(index, _)| index).chain([effect.key.len()])
                .any(|end| wins(&effect.key[..end], &[Path::Records]))
            {
                return true;
            }
            if effect.path == [Path::Records] {
                return false;
            }
            if effect.creation
                && creations.get(&(effect.owner.as_str(), effect.key.as_str(), effect.path.as_slice()))
                    .is_some_and(|winner| newer(winner, revision))
            {
                return true;
            }
            (0..=effect.path.len()).any(|end| wins(&effect.key, &effect.path[..end]))
        };
        Ok(candidates.into_iter().filter(|(_, revision, effects)| {
            !effects.is_empty() && effects.iter().all(|effect| covered(effect, revision))
        }).map(|(id, _, _)| id.clone()).collect())
    }
}

/// Returns a retired original's verification result without restoring its deleted payload.
pub(crate) fn retired(
    tx: &mut dyn RuntimeSqliteTransaction,
    operation: &SyncOperation,
) -> HostResult<bool> {
    retired_with_digest(tx, operation, None)
}

/// Reuse an admission digest when verifying an already compacted identity.
pub(crate) fn retired_with_digest(tx: &mut dyn RuntimeSqliteTransaction, operation: &SyncOperation,
    prepared: Option<&str>) -> HostResult<bool> {
    let rows = tx.query(
        "SELECT fingerprint,retired FROM _operit_compacted WHERE id=?1",
        vec![text(&operation.opId)],
    )?;
    let Some(row) = rows.first() else {
        return Ok(false);
    };
    let fingerprint = row.valueAt(0)?.asString()?;
    if !fingerprint.is_empty() {
        let digest;
        let canonical = match prepared {
            Some(hash) => hash,
            None => { digest = super::operation_digest(operation).map_err(error)?; &digest }
        };
        if fingerprint != canonical {
            if fingerprint != super::digest(operation).map_err(error)? {
                return Err(error(format!("Conflicting immutable operation {}", operation.opId)));
            }
            tx.execute("UPDATE _operit_compacted SET fingerprint=?1 WHERE id=?2",
                vec![text(canonical), text(&operation.opId)])?;
        }
    }
    Ok(row.valueAt(1)?.asI64()? != 0)
}

/// Indexed write-time coverage. Every remaining scope of an old transaction must be replaced.
pub(crate) fn record(
    tx: &mut dyn RuntimeSqliteTransaction,
    operation: &SyncOperation,
    scopes: Option<BTreeSet<String>>,
) -> HostResult<Vec<String>> {
    if !register(tx, operation)? { return Ok(vec![]); }
    let Some(scopes) = scopes else { return Ok(vec![]); };
    replace_scopes(tx, &Revision::fromOperation(operation), Some(&operation.opId), scopes)
}

/// A retained deletion can replace older effects without itself becoming eligible for retirement.
pub(crate) fn replace_scopes(
    tx: &mut dyn RuntimeSqliteTransaction,
    revision: &Revision,
    owner: Option<&str>,
    scopes: BTreeSet<String>,
) -> HostResult<Vec<String>> {
    let mut candidates = BTreeSet::new();
    if let Some(id) = owner { candidates.insert(id.to_owned()); }
    for scope in scopes {
        let rows = tx.query(
            "SELECT c.id,c.origin,c.sequence,c.business_time FROM _operit_compaction_scopes s
            JOIN _operit_compacted c ON c.id=s.id WHERE s.scope=?1",
            vec![text(&scope)],
        )?;
        let mut covered = false;
        for row in rows {
            let id = row.valueAt(0)?.asString()?;
            let previous = Revision {
                originDeviceId: row.valueAt(1)?.asString()?,
                sequence: row.valueAt(2)?.asI64()?,
                createdAt: row.valueAt(3)?.asI64()?,
            };
            if newer(revision, &previous) {
                tx.execute(
                    "DELETE FROM _operit_compaction_scopes WHERE scope=?1 AND id=?2",
                    vec![text(&scope), text(&id)],
                )?;
                candidates.insert(id);
            } else {
                covered = true;
            }
        }
        if let Some(id) = owner.filter(|_| !covered) {
            tx.execute(
                "INSERT INTO _operit_compaction_scopes(scope,id) VALUES(?1,?2)",
                vec![text(&scope), text(id)],
            )?;
        }
    }
    retire_unscoped(tx, candidates)
}

fn register(tx: &mut dyn RuntimeSqliteTransaction, operation: &SyncOperation) -> HostResult<bool> {
    if retired(tx, operation)? { return Ok(false); }
    let revision = Revision::fromOperation(operation);
    Ok(tx.execute(
        "INSERT OR IGNORE INTO _operit_compacted(id,origin,sequence,business_time,fingerprint) VALUES(?1,?2,?3,?4,?5)",
        vec![text(&operation.opId), text(&revision.originDeviceId), SqliteValue::Integer(revision.sequence),
            SqliteValue::Integer(revision.createdAt), text(&super::operation_digest(operation).map_err(error)?)],
    )? != 0)
}

fn retire_unscoped(tx: &mut dyn RuntimeSqliteTransaction, candidates: BTreeSet<String>) -> HostResult<Vec<String>> {
    let mut retired = Vec::new();
    for id in candidates {
        if tx
            .query(
                "SELECT 1 FROM _operit_compaction_scopes WHERE id=?1 LIMIT 1",
                vec![text(&id)],
            )?
            .is_empty()
        {
            tx.execute(
                "UPDATE _operit_compacted SET retired=1 WHERE id=?1",
                vec![text(&id)],
            )?;
            retired.push(id);
        }
    }
    Ok(retired)
}

/// Local preference commits arrive in author sequence order. Track remaining
/// effects, not payload history; removing a covered effect makes later edits cheap
/// even when an unrelated effect still pins its atomic original.
pub(crate) fn record_preference(
    tx: &mut dyn RuntimeSqliteTransaction,
    operation: &SyncOperation,
    transaction: &Transaction,
) -> HostResult<Vec<String>> {
    fn hex(value: &[u8]) -> String {
        const DIGITS: &[u8] = b"0123456789abcdef";
        value.iter().flat_map(|byte| [DIGITS[(byte >> 4) as usize] as char, DIGITS[(byte & 15) as usize] as char]).collect()
    }
    let effects = effects(transaction).map_err(error)?;
    if effects.is_empty() || !register(tx, operation)? { return Ok(vec![]); }
    let mut scopes = BTreeSet::new();
    let mut coverage = BTreeSet::new();
    for effect in effects {
        // Hex components keep arbitrary Unicode keys and escaped JSON paths
        // unambiguous. Every descendant sorts below the prefix followed by 'g'.
        let root = format!("preference/{}/{}/", effect.owner, operation.originDeviceId);
        let key = hex(effect.key.as_bytes());
        let path = effect.path.iter().filter(|part| **part != Path::Records)
            .map(|part| serde_json::to_vec(part).map(|value| format!("{}/", hex(&value))))
            .collect::<Result<String, _>>().map_err(error)?;
        let suffix = if effect.path == [Path::Records] { key } else { format!("{key}/{path}") };
        let kind = if effect.creation { "c" } else { "e" };
        scopes.insert(format!("{root}{kind}/{suffix}"));
        if effect.absolute {
            coverage.insert((format!("{root}e/{suffix}"), true));
            coverage.insert((format!("{root}c/{suffix}"), true));
        } else if effect.creation {
            coverage.insert((format!("{root}c/{suffix}"), false));
        }
    }
    let mut candidates = BTreeSet::new();
    for (scope, descendants) in coverage {
        let mut params = vec![text(&scope), text(&operation.originDeviceId), SqliteValue::Integer(operation.sequence)];
        let predicate = if descendants {
            params.push(text(&format!("{scope}g")));
            "s.scope>=?1 AND s.scope<?4"
        } else { "s.scope=?1" };
        let rows = tx.query(&format!(
            "SELECT s.scope,s.id FROM _operit_compaction_scopes s
             CROSS JOIN _operit_compacted c ON c.id=s.id WHERE {predicate}
             AND c.origin=?2 AND c.sequence<?3"),
            params)?;
        for row in rows {
            let id = row.valueAt(1)?.asString()?;
            tx.execute("DELETE FROM _operit_compaction_scopes WHERE scope=?1 AND id=?2",
                vec![row.valueAt(0)?.clone(), text(&id)])?;
            candidates.insert(id);
        }
    }
    for scope in scopes {
        tx.execute("INSERT INTO _operit_compaction_scopes(scope,id) VALUES(?1,?2)",
            vec![text(&scope), text(&operation.opId)])?;
    }
    retire_unscoped(tx, candidates)
}

pub(crate) fn seal(
    tx: &mut dyn RuntimeSqliteTransaction,
    operation: &SyncOperation,
) -> HostResult<()> {
    record(tx, operation, None)?;
    tx.execute(
        "UPDATE _operit_compacted SET retired=1 WHERE id=?1",
        vec![text(&operation.opId)],
    )?;
    tx.execute(
        "DELETE FROM _operit_compaction_scopes WHERE id=?1",
        vec![text(&operation.opId)],
    )?;
    Ok(())
}

#[cfg(feature = "full")]
pub(crate) fn initialization(
    tx: &mut crate::SqliteStore::SqliteTransaction<'_>,
) -> Result<Option<SyncOperation>, crate::SqliteStore::SqliteStoreError> {
    use crate::SqliteStore::SqliteRowGet;
    tx.queryOne(
        "SELECT original FROM _operit_transaction_initialization WHERE id=1",
        vec![],
    )?
    .map(|row| {
        serde_json::from_str(&row.get::<_, String>(0)?)
            .map_err(|e| crate::SqliteStore::SqliteStoreError::Message(e.to_string()))
    })
    .transpose()
}

#[cfg(feature = "full")]
/// Callers supply coverage from the already validated initializer or the committed snapshot.
pub(crate) fn save_initialization(
    tx: &mut crate::SqliteStore::SqliteTransaction<'_>,
    operation: &SyncOperation,
    covered: &BTreeSet<String>,
    data: &Data,
) -> Result<(), crate::SqliteStore::SqliteStoreError> {
    save_indexed_initialization(tx, operation, &Coverage::from_ids(covered), data)
}

#[cfg(feature = "full")]
/// Persist exactly the intervals and exceptions referenced by the immutable header.
pub(super) fn save_indexed_initialization(
    tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, coverage: &Coverage, data: &Data,
) -> Result<(), SqliteStoreError> {
    use crate::SqliteStore::{SqliteStoreError, SqliteRowGet};
    let fail = |e: String| SqliteStoreError::Message(e);
    if let Some(row) = tx.queryOne("SELECT operation_id,origin,sequence FROM _operit_transaction_initialization WHERE id=1",vec![])? {
        let id: String = row.get(0)?;
        if id != operation.opId {
            seal_identity(tx.raw(), &id, &row.get::<_,String>(1)?, row.get(2)?, 0, "")?;
        }
    }
    record(tx.raw(), operation, None)?;
    let original = serde_json::to_string(operation).map_err(|e|fail(e.to_string()))?;
    tx.execute("INSERT INTO _operit_transaction_initialization(id,operation_id,origin,sequence,original) VALUES(1,?1,?2,?3,?4)
        ON CONFLICT(id) DO UPDATE SET operation_id=excluded.operation_id,origin=excluded.origin,sequence=excluded.sequence,original=excluded.original",
        vec![text(&operation.opId),text(&operation.originDeviceId),SqliteValue::Integer(operation.sequence),SqliteValue::Text(original)])?;
    tx.execute("INSERT INTO _operit_initialization_metadata VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET data=excluded.data",vec![text(&serde_json::to_string(&serde_json::json!({"owner":data.owner,"revision":data.revision,"restoration":data.restoration,"originalFingerprint":super::digest(operation).map_err(fail)?})).map_err(|e|fail(e.to_string()))?)])?;
    coverage.replace(tx)
}

/// Reads the identity of the committed initialization.
#[cfg(feature = "full")]
pub(crate) async fn initialization_identity(
    store: &crate::SqliteStore::SqliteStore,
) -> Result<Option<(String, String, i64)>, crate::SqliteStore::SqliteStoreError> {
    use crate::SqliteStore::SqliteRowGet;
    store.queryOne("SELECT operation_id,origin,sequence FROM _operit_transaction_initialization WHERE id=1",vec![]).await?.map(|row|
        Ok((row.get(0)?,row.get(1)?,row.get(2)?))).transpose()
}

/// Check the peer receipt before expanding a frozen correction into a transferable file.
#[cfg(feature = "full")]
pub(crate) async fn coverage_gap<K: SyncOperationKnowledge>(store: &SqliteStore, clock: &K) -> Result<Option<&'static str>, SqliteStoreError> {
    // Checkpoint ids rotate. Only missing originals require a transfer, unless coverage is empty.
    migrate_coverage(store).await?;
    let (has_exception, ranges) = store.runConnection("sqlite.coverageGap", |connection| {
        let mut tx = connection.beginReadTransaction()?;
        let mut has_exception = false;
        let mut ranges = Vec::new();
        visit_coverage(tx.as_mut(), |key, first, last| {
            if !initializer_id(key, first) {
                if first == 0 {
                    // A sequence receipt cannot prove possession of a verbatim exception.
                    has_exception = true;
                } else {
                    ranges.push((key.to_owned(), first, last));
                }
            }
            Ok(())
        })?;
        tx.rollback()?;
        Ok((has_exception, ranges))
    }).await?;
    if has_exception { return Ok(Some("missing-covered")); }
    if ranges.is_empty() { return Ok(Some("empty-coverage")); }
    for (origin, first, last) in ranges {
        let mut cursor = first - 1;
        loop {
            match clock.nextMissingSequence(&origin, cursor) {
                Some(next) if next <= last && clock.containsSequence(&origin, next) => cursor = next,
                Some(next) if next <= last => return Ok(Some("missing-covered")),
                _ => break,
            }
        }
    }
    Ok(None)
}

/// Bind the sealed chat metadata to the indexed raw rows without serializing their bodies.
#[cfg(feature = "full")]
pub(super) fn correction_fingerprint(snapshot: &Snapshot, root: &str) -> Result<String, SqliteStoreError> {
    let data = &snapshot.data;
    digest(&(&data.owner, &data.revision, &data.restoration, &snapshot.covered, root)).map_err(SqliteStoreError::Message)
}

/// Persist the exact correction boundary without reading unchanged business rows.
#[cfg(feature = "full")]
pub(super) fn freeze_correction(tx: &mut SqliteTransaction<'_>, snapshot: &Snapshot, root: &str) -> Result<(), SqliteStoreError> {
    let data = &snapshot.data;
    let fingerprint = correction_fingerprint(snapshot, root)?;
    let metadata = serde_json::json!({"owner":data.owner,"revision":data.revision,"restoration":data.restoration,
        "frozenCorrection":fingerprint});
    tx.execute("UPDATE _operit_compacted SET retired=1 WHERE id IN (SELECT operation_id FROM _operit_transaction_initialization)", vec![])?;
    tx.execute("DELETE FROM _operit_transaction_initialization", vec![])?;
    tx.execute("INSERT INTO _operit_initialization_metadata VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        vec![text(&metadata.to_string())])?;
    Coverage::from_ids(&snapshot.covered).replace(tx)
}

/// Inventory and payload planning must agree even when a new seal rotates only the identity.
#[cfg(feature = "full")]
pub(crate) async fn initialization_for_peer<K: crate::SyncOperationStore::SyncOperationKnowledge>(
    store: &crate::SqliteStore::SqliteStore, clock: &K, export_path: Option<&str>,
) -> Result<Option<(String, String, i64)>, crate::SqliteStore::SqliteStoreError> {
    use crate::SqliteStore::SqliteRowGet;
    use operit_util::AppLogger::AppLogger;
    let Some((id, origin, sequence)) = initialization_identity(store).await? else { return Ok(None); };
    if clock.containsSequence(&origin, sequence) { return Ok(None); }

    let short = origin.trim_start_matches("~init:");
    let Some(reason) = coverage_gap(store, clock).await? else {
        if let Some(path) = export_path {
            AppLogger::trace("CoreSyncTrace", &format!("sync_checkpoint.covered path={path} origin={short:.12}"));
        }
        return Ok(None);
    };
    let Some(path) = export_path else { return Ok(Some((id, origin, sequence))); };
    let bytes: i64 = store.queryOne("SELECT length(CAST(original AS BLOB)) FROM _operit_transaction_initialization WHERE id=1", vec![]).await?
        .ok_or_else(||crate::SqliteStore::SqliteStoreError::Message("Missing initialization".into()))?.get(0)?;
    AppLogger::i("CoreSyncTrace", &format!(
        "sync_checkpoint.export path={path} origin={short:.12} sequence={sequence} bytes={bytes} reason={reason}"));
    Ok(Some((id, origin, sequence)))
}

/// Reads indexed coverage ranges followed by exact legacy IDs in the caller's snapshot.
#[cfg(feature = "full")]
pub(super) fn visit_coverage(
    tx: &mut dyn RuntimeSqliteTransaction,
    mut visit: impl FnMut(&str, i64, i64) -> HostResult<()>,
) -> HostResult<()> {
    use super::receipt_index::{visit_ids, visit_ranges};
    visit_ranges(tx, "_operit_initialization_coverage_ranges", &mut visit)?;
    visit_ids(tx, "_operit_initialization_coverage", "id", |id, _| visit(id, 0, 0))
}

#[cfg(feature = "full")]
const COVERAGE_MIGRATED: &str = "SELECT 1 FROM _operit_compaction_progress WHERE version=3";

#[cfg(feature = "full")]
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Coverage {
    ranges: SyncReceipt,
    raw: BTreeSet<String>,
}

#[cfg(feature = "full")]
impl Coverage {
    /// Compresses canonical positive IDs while preserving every other spelling verbatim.
    pub(super) fn from_ids(ids: &BTreeSet<String>) -> Self {
        let mut coverage = Self::default();
        for id in ids {
            coverage.insert(id);
        }
        coverage
    }

    /// Adds an exact ID, splitting origins at the final colon.
    pub(super) fn insert(&mut self, id: &str) {
        if let Some((origin, sequence)) = canonical_id(id) {
            self.ranges.observe(origin, sequence);
        } else {
            self.raw.insert(id.to_owned());
        }
    }

    /// Loads sparse ranges and verbatim IDs from the caller's transaction.
    pub(super) fn read(tx: &mut SqliteTransaction<'_>) -> Result<Self, SqliteStoreError> {
        let mut coverage = Self::default();
        visit_coverage(tx.raw(), |key, first, last| {
            if first == 0 { coverage.insert(key); }
            else { coverage.ranges.observeRange(key, first, last); }
            Ok(())
        })?;
        Ok(coverage)
    }

    /// Check a retention candidate without expanding every previously sealed sequence.
    pub(super) fn contains(&self, id: &str) -> bool {
        match canonical_id(id) {
            Some((origin, sequence)) => self.ranges.containsSequence(origin, sequence),
            None => self.raw.contains(id),
        }
    }

    /// Require every retiring original, including arrivals since the capture.
    pub(super) fn covers(&self, ids: &[String]) -> bool {
        ids.iter().all(|id| self.contains(id))
    }

    /// Merge the exact live and retired IDs without expanding contiguous author sequences.
    pub(super) fn include_history(&mut self, tx: &mut SqliteTransaction<'_>) -> Result<(), SqliteStoreError> {
        use super::receipt_index::{visit_ids, visit_ranges};
        visit_ranges(tx.raw(), "_operit_receipt_ranges", |origin, first, last| {
            self.ranges.observeRange(origin, first, last);
            Ok(())
        })?;
        visit_ids(tx.raw(), "_operit_receipt_exceptions", "id", |id, _| {
            self.insert(id);
            Ok(())
        })?;
        Ok(())
    }

    /// Validate canonical intervals and bound ID allocation before materializing a wire snapshot.
    pub(super) fn validate_manifest(&self) -> Result<(), String> {
        self.ranges.validate()?;
        if self.raw.iter().any(|id| canonical_id(id).is_some()) {
            return Err("Noncanonical chat coverage exception".into());
        }
        // Installation currently uses a BTreeSet of owned strings. Account for each key
        // and its longest decimal suffix without enumerating untrusted sequence spans.
        let mut budget = 128 * 1024 * 1024u64;
        for (origin, ranges) in &self.ranges.ranges {
            if ranges.is_empty() || ranges.windows(2).any(|w| w[0][1].saturating_add(1) == w[1][0]) {
                return Err("Noncanonical chat coverage ranges".into());
            }
            let per_id = origin.len() as u64 + 20 + 24;
            for [first, last] in ranges {
                let count = (last - first + 1) as u64;
                budget = budget.checked_sub(count.saturating_mul(per_id)).ok_or("Chat coverage exceeds installation budget")?;
            }
        }
        Ok(())
    }

    /// Expand only when a snapshot actually needs the original ID set for replay.
    pub(super) fn into_ids(mut self) -> BTreeSet<String> {
        for (origin, ranges) in self.ranges.ranges {
            for [first, last] in ranges {
                self.raw.extend((first..=last).map(|seq| format!("{origin}:{seq}")));
            }
        }
        self.raw
    }

    /// Replaces both representations within the caller's transaction.
    fn replace(&self, tx: &mut SqliteTransaction<'_>) -> Result<(), SqliteStoreError> {
        let rows: Vec<_> = self.ranges.ranges.iter().flat_map(|(origin, ranges)| {
            ranges.iter().map(move |[first, last]| (origin, *first, *last))
        }).collect();
        tx.execute("DELETE FROM _operit_initialization_coverage_ranges", vec![])?;
        for batch in rows.chunks(300) {
            tx.execute(&format!("INSERT INTO _operit_initialization_coverage_ranges VALUES {}",
                vec!["(?,?,?)"; batch.len()].join(",")), batch.iter().flat_map(|(origin, first, last)| {
                [text(origin), SqliteValue::Integer(*first), SqliteValue::Integer(*last)]
            }).collect())?;
        }
        tx.execute("DELETE FROM _operit_initialization_coverage", vec![])?;
        let raw: Vec<_> = self.raw.iter().map(|id| text(id)).collect();
        for batch in raw.chunks(900) {
            tx.execute(&format!("INSERT INTO _operit_initialization_coverage VALUES {}",
                vec!["(?)"; batch.len()].join(",")), batch.to_vec())?;
        }
        Ok(())
    }
}

/// Accepts only IDs that can be regenerated byte-for-byte from their sequence.
fn canonical_id(id: &str) -> Option<(&str, i64)> {
    let (origin, sequence) = id.rsplit_once(':')?;
    if origin.is_empty() || !matches!(sequence.as_bytes().first(), Some(b'1'..=b'9')) {
        return None;
    }
    Some((origin, sequence.parse().ok()?))
}

/// Matches the original initializer prefix for both verbatim IDs and range origins.
#[cfg(feature = "full")]
fn initializer_id(key: &str, first: i64) -> bool {
    key.starts_with("~init:") || (first > 0 && key == "~init")
}

/// Converts old coverage once, including databases with a pending restoration.
#[cfg(feature = "full")]
pub(crate) async fn migrate_coverage(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    if store.queryOne(COVERAGE_MIGRATED, vec![]).await?.is_some() { return Ok(()); }
    store.runTransaction(|tx| {
        if tx.queryOne(COVERAGE_MIGRATED, vec![])?.is_some() { return Ok(()); }
        Coverage::read(tx)?.replace(tx)?;
        tx.execute("INSERT INTO _operit_compaction_progress VALUES(3)", vec![])?;
        Ok(())
    }).await
}

/// Tests the previous sealed originals against an incoming initializer's exact coverage.
#[cfg(feature = "full")]
pub(crate) fn covers_sealed_originals(tx: &mut SqliteTransaction<'_>, ids: &BTreeSet<String>) -> Result<bool, SqliteStoreError> {
    let source = Coverage::from_ids(ids);
    let mut includes = true;
    visit_coverage(tx.raw(), |key, first, last| {
        if !includes || initializer_id(key, first) { return Ok(()); }
        includes = if first == 0 {
            ids.contains(key)
        } else if let Some(ranges) = source.ranges.ranges.get(key) {
            let index = ranges.partition_point(|range| range[0] <= first);
            index > 0 && ranges[index - 1][1] >= last
        } else { false };
        Ok(())
    })?;
    Ok(includes)
}

/// Seals retained SQL operations and the old initializer during restoration.
#[cfg(feature = "full")]
pub(crate) fn extend_restoration_coverage(tx: &mut SqliteTransaction<'_>, id: &str) -> Result<(), SqliteStoreError> {
    let mut coverage = Coverage::read(tx)?;
    tx.visitRows("SELECT opId FROM sync_sql_operations UNION ALL
        SELECT operation_id FROM _operit_transaction_initialization", vec![], &mut |row| {
        coverage.insert(&row.valueAt(0)?.asString()?);
        Ok(())
    })?;
    coverage.insert(id);
    coverage.replace(tx)
}

/// Tests exact membership using an indexed range predecessor and the verbatim IDs.
#[cfg(feature = "full")]
pub(crate) fn contains_coverage(tx: &mut SqliteTransaction<'_>, id: &str) -> Result<bool, SqliteStoreError> {
    let Some((origin, sequence)) = canonical_id(id) else {
        return Ok(tx.queryOne("SELECT 1 FROM _operit_initialization_coverage WHERE id=?1", vec![text(id)])?.is_some());
    };
    Ok(tx.queryOne("SELECT 1 WHERE EXISTS(SELECT 1 FROM _operit_initialization_coverage WHERE id=?3)
        OR (SELECT last>=?2 FROM _operit_initialization_coverage_ranges
            WHERE origin=?1 AND first<=?2 ORDER BY first DESC LIMIT 1)",
        vec![text(origin), SqliteValue::Integer(sequence), text(id)])?.is_some())
}

#[cfg(all(test, feature = "full"))]
#[path = "CompactionTests.rs"]
mod tests;

/// Fault recovery can retire damaged payloads using their committed identity metadata.
pub(crate) fn seal_identity(
    tx: &mut dyn RuntimeSqliteTransaction,
    id: &str,
    origin: &str,
    sequence: i64,
    time: i64,
    fingerprint: &str,
) -> HostResult<()> {
    tx.execute("INSERT INTO _operit_compacted(id,origin,sequence,business_time,fingerprint,retired) VALUES(?1,?2,?3,?4,?5,1)
        ON CONFLICT(id) DO UPDATE SET retired=1",vec![text(id),text(origin),SqliteValue::Integer(sequence),SqliteValue::Integer(time),text(fingerprint)])?;
    tx.execute(
        "DELETE FROM _operit_compaction_scopes WHERE id=?1",
        vec![text(id)],
    )?;
    Ok(())
}

/// Adds the sealed initialization coverage to a receipt.
#[cfg(feature = "full")]
pub(crate) async fn observe_coverage(
    store: &crate::SqliteStore::SqliteStore,
    receipt: &mut crate::SyncOperationStore::SyncReceipt,
) -> Result<(), crate::SqliteStore::SqliteStoreError> {
    migrate_coverage(store).await?;
    let covered = store.runConnection("sqlite.observeCoverage", |connection| {
        let mut tx = connection.beginReadTransaction()?;
        let mut covered = SyncReceipt::default();
        visit_coverage(tx.as_mut(), |key, first, last| {
            if first == 0 { observe_id(&mut covered, key); }
            else { covered.observeRange(key, first, last); }
            Ok(())
        })?;
        tx.rollback()?;
        Ok(covered)
    }).await?;
    receipt.merge(covered);
    Ok(())
}

/// Advertise only identities the receiver can reproduce exactly from a sequence.
pub(crate) fn observe_id(receipt: &mut crate::SyncOperationStore::SyncReceipt, id: &str) {
    if let Some((origin, sequence)) = canonical_id(id) {
        receipt.observe(origin, sequence);
    }
}

#[cfg(feature = "full")]
/// Installs every ledger table idempotently, including partially upgraded databases.
pub(crate) async fn prepare(
    store: &crate::SqliteStore::SqliteStore,
) -> Result<(), crate::SqliteStore::SqliteStoreError> {
    store.executeBatch(SCHEMA).await?;
    super::sql_snapshot::migrate_initialization(store).await?;
    migrate_coverage(store).await
}
