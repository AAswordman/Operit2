//! Relational preference state. Complete Data snapshots are boundary representations only.
use super::{kernel::OwnerState, Data, Path, Revision, Snapshot};
use crate::SyncOperationStore::SyncOperationStoreError as Error;
use operit_host_api::{RuntimeSqliteTransaction, SqliteRow, SqliteValue};
use std::collections::{BTreeMap, BTreeSet};
use super::journal::text;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS preference_state_layout(path TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS preference_values(path TEXT NOT NULL,key TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(path,key));
CREATE TABLE IF NOT EXISTS preference_versions(path TEXT NOT NULL,scope TEXT NOT NULL,root TEXT NOT NULL,
 time INTEGER NOT NULL,origin TEXT NOT NULL,sequence INTEGER NOT NULL,PRIMARY KEY(path,scope));
CREATE INDEX IF NOT EXISTS preference_versions_root ON preference_versions(path,root);
CREATE TABLE IF NOT EXISTS preference_additions(path TEXT NOT NULL,scope TEXT NOT NULL,root TEXT NOT NULL,
 position INTEGER NOT NULL,time INTEGER NOT NULL,origin TEXT NOT NULL,sequence INTEGER NOT NULL,delta INTEGER NOT NULL,
 PRIMARY KEY(path,scope,position));
CREATE INDEX IF NOT EXISTS preference_additions_identity ON preference_additions(path,root,origin,sequence);
CREATE TABLE IF NOT EXISTS preference_addition_batches(path TEXT PRIMARY KEY,generation INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS preference_addition_ordered(path TEXT NOT NULL,scope TEXT NOT NULL,PRIMARY KEY(path,scope));
CREATE TABLE IF NOT EXISTS preference_aliases(path TEXT NOT NULL,source TEXT NOT NULL,target TEXT NOT NULL,PRIMARY KEY(path,source));
CREATE TABLE IF NOT EXISTS preference_deleted(path TEXT NOT NULL,key TEXT NOT NULL,PRIMARY KEY(path,key));
CREATE TABLE IF NOT EXISTS preference_coverage(path TEXT NOT NULL,id TEXT NOT NULL,PRIMARY KEY(path,id));
CREATE TRIGGER IF NOT EXISTS preference_state_delete AFTER DELETE ON transaction_owners BEGIN
 DELETE FROM preference_state_layout WHERE path=old.path;
 DELETE FROM preference_values WHERE path=old.path;
 DELETE FROM preference_versions WHERE path=old.path;
 DELETE FROM preference_additions WHERE path=old.path;
 DELETE FROM preference_addition_batches WHERE path=old.path;
 DELETE FROM preference_addition_ordered WHERE path=old.path;
 DELETE FROM preference_aliases WHERE path=old.path;
 DELETE FROM preference_deleted WHERE path=old.path;
 DELETE FROM preference_coverage WHERE path=old.path;
END;";

/// Returns whether this owner's legacy JSON has already been imported atomically.
fn normalized(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<bool, Error> {
    Ok(!tx.query("SELECT 1 FROM preference_state_layout WHERE path=?1", vec![text(path)])?.is_empty())
}

/// Reads one revision from primitive SQL columns.
fn revision(row: &SqliteRow, offset: usize) -> Result<Revision, Error> {
    Ok(Revision {
        createdAt: row.valueAt(offset)?.asI64()?,
        originDeviceId: row.valueAt(offset + 1)?.asString()?,
        sequence: row.valueAt(offset + 2)?.asI64()?,
    })
}

/// Materializes a complete owner only for the existing merge, migration and snapshot interfaces.
pub(super) fn load(tx: &mut dyn RuntimeSqliteTransaction, path: &str, additions: bool) -> Result<Option<OwnerState>, Error> {
    let rows = tx.query("SELECT state FROM transaction_owners WHERE path=?1", vec![text(path)])?;
    let Some(row) = rows.first() else { return Ok(None); };
    let mut owner: OwnerState = serde_json::from_str(&row.valueAt(0)?.asString()?)?;
    if !normalized(tx, path)? { return Ok(Some(owner)); }
    let data = &mut owner.current.data;
    tx.visitRows("SELECT key,value FROM preference_values WHERE path=?1 ORDER BY key", vec![text(path)], &mut |row| {
        let value = match row.valueAt(1)? {
            SqliteValue::Text(value) => serde_json::from_str(value).map_err(|error| operit_host_api::HostError::new(error.to_string()))?,
            _ => return Err(operit_host_api::HostError::new("Invalid preference value column")),
        };
        data.values.insert(row.valueAt(0)?.asString()?, value);
        Ok(())
    })?;
    for row in tx.query("SELECT scope,time,origin,sequence FROM preference_versions WHERE path=?1", vec![text(path)])? {
        data.versions.insert(row.valueAt(0)?.asString()?, revision(&row, 1)?);
    }
    if additions {
        tx.visitRows("SELECT scope,time,origin,sequence,delta FROM preference_additions WHERE path=?1 ORDER BY scope,position", vec![text(path)], &mut |row| {
            data.additions.entry(row.valueAt(0)?.asString()?).or_default().push(super::Addition {
                revision: revision(&row, 1).map_err(|error| operit_host_api::HostError::new(error.to_string()))?,
                delta: row.valueAt(4)?.asI64()?,
            });
            Ok(())
        })?;
        for scope in strings(tx, "SELECT scope FROM preference_addition_ordered WHERE path=?1", path)? {
            if let Some(additions) = data.additions.get_mut(&scope) {
                additions.sort_by(|left, right| left.revision.cmp(&right.revision));
            }
        }
    }
    for row in tx.query("SELECT source,target FROM preference_aliases WHERE path=?1", vec![text(path)])? {
        data.aliases.insert(row.valueAt(0)?.asString()?, row.valueAt(1)?.asString()?);
    }
    data.deleted = strings(tx, "SELECT key FROM preference_deleted WHERE path=?1", path)?;
    if additions { owner.current.covered = strings(tx, "SELECT id FROM preference_coverage WHERE path=?1", path)?; }
    Ok(Some(owner))
}

/// Reads an indexed set without materializing any business values or increment history.
fn strings(tx: &mut dyn RuntimeSqliteTransaction, sql: &str, path: &str) -> Result<BTreeSet<String>, Error> {
    tx.query(sql, vec![text(path)])?.iter().map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
}

/// Upgrades the old owner once, keeping legacy-baseline export in its existing lifecycle.
pub(super) fn migrate(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<(), Error> {
    if normalized(tx, path)? { return Ok(()); }
    if let Some(owner) = load(tx, path, true)? {
        if owner.legacy_baseline.is_none() { save(tx, &owner, false)?; }
    }
    Ok(())
}

/// Returns committed coverage directly, including owners awaiting one-time legacy export.
pub(super) fn coverage(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<BTreeSet<String>, Error> {
    migrate(tx, path)?;
    if !normalized(tx, path)? {
        return Ok(load(tx, path, true)?.map_or_else(BTreeSet::new, |owner| owner.current.covered));
    }
    strings(tx, "SELECT id FROM preference_coverage WHERE path=?1", path)
}

/// Deletes removed map members and persists only changed entries.
fn map_delta<T: PartialEq>(
    tx: &mut dyn RuntimeSqliteTransaction, path: &str, delete: &str,
    previous: &BTreeMap<String, T>, current: &BTreeMap<String, T>,
    mut write: impl FnMut(&mut dyn RuntimeSqliteTransaction, &str, &T) -> Result<(), Error>,
) -> Result<(), Error> {
    for key in previous.keys().filter(|key| !current.contains_key(*key)) {
        tx.execute(delete, vec![text(path), text(key)])?;
    }
    for (key, value) in current {
        if previous.get(key) != Some(value) { write(tx, key, value)?; }
    }
    Ok(())
}

/// Applies exact set differences inside the same SQL transaction as the owner commit.
fn set_delta(tx: &mut dyn RuntimeSqliteTransaction, path: &str, table: &str, column: &str,
    previous: &BTreeSet<String>, current: &BTreeSet<String>) -> Result<(), Error> {
    for key in previous.difference(current) {
        tx.execute(&format!("DELETE FROM {table} WHERE path=?1 AND {column}=?2"), vec![text(path), text(key)])?;
    }
    for key in current.difference(previous) {
        tx.execute(&format!("INSERT INTO {table}(path,{column}) VALUES(?1,?2)"), vec![text(path), text(key)])?;
    }
    Ok(())
}

/// Extracts the root used by indexed field and increment queries.
fn root(scope: &str) -> Result<String, Error> {
    let (root, _): (String, Vec<Path>) = serde_json::from_str(scope)?;
    Ok(root)
}

/// Persists relational differences and a bounded header, never another complete state JSON.
pub(super) fn save(tx: &mut dyn RuntimeSqliteTransaction, owner: &OwnerState, append: bool) -> Result<(), Error> {
    let path = &owner.current.data.owner.path;
    let previous = if normalized(tx, path)? { load(tx, path, !append)? } else { None };
    let empty = Data::empty(owner.current.data.owner.clone());
    let old = previous.as_ref().map_or(&empty, |owner| &owner.current.data);
    let data = &owner.current.data;
    let header = OwnerState {
        legacy_baseline: None,
        format_progress: owner.format_progress,
        layout_progress: owner.layout_progress,
        current: Snapshot {
            node: owner.current.node.clone(), generation: owner.current.generation,
            damage: owner.current.damage.clone(), covered: BTreeSet::new(),
            data: Data {
                revision: data.revision.clone(), restoration: data.restoration.clone(),
                ..Data::empty(data.owner.clone())
            },
        },
    };
    tx.execute("INSERT INTO transaction_owners(path,state) VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET state=excluded.state",
        vec![text(path), SqliteValue::Text(serde_json::to_string(&header)?)])?;
    map_delta(tx, path, "DELETE FROM preference_values WHERE path=?1 AND key=?2", &old.values, &data.values, |tx, key, value| {
        tx.execute("INSERT INTO preference_values VALUES(?1,?2,?3) ON CONFLICT(path,key) DO UPDATE SET value=excluded.value",
            vec![text(path), text(key), SqliteValue::Text(serde_json::to_string(value)?)])?;
        #[cfg(feature="full")]
        super::Journal::index_preference_value(tx, path, key)?;
        Ok(())
    })?;
    #[cfg(feature="full")]
    for key in old.values.keys().filter(|key| !data.values.contains_key(*key)) {
        tx.execute("DELETE FROM preference_value_blobs WHERE path=?1 AND key=?2", vec![text(path), text(key)])?;
    }
    map_delta(tx, path, "DELETE FROM preference_versions WHERE path=?1 AND scope=?2", &old.versions, &data.versions, |tx, scope, value| {
        tx.execute("INSERT INTO preference_versions VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(path,scope) DO UPDATE SET root=excluded.root,time=excluded.time,origin=excluded.origin,sequence=excluded.sequence",
            vec![text(path), text(scope), text(&root(scope)?), SqliteValue::Integer(value.createdAt), text(&value.originDeviceId), SqliteValue::Integer(value.sequence)])?;
        Ok(())
    })?;
    if append { append_additions(tx, owner)?; }
    else { map_delta(tx, path, "DELETE FROM preference_additions WHERE path=?1 AND scope=?2", &old.additions, &data.additions, |tx, scope, additions| {
        let before = old.additions.get(scope).map(Vec::as_slice).unwrap_or(&[]);
        let root = root(scope)?;
        let ordered = !tx.query("SELECT 1 FROM preference_addition_ordered WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?.is_empty();
        if ordered {
            tx.execute("DELETE FROM preference_additions WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?;
            tx.execute("DELETE FROM preference_addition_ordered WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?;
        }
        tx.execute("DELETE FROM preference_additions WHERE path=?1 AND scope=?2 AND position>=?3",
            vec![text(path), text(scope), SqliteValue::Integer(additions.len() as i64)])?;
        for (position, addition) in additions.iter().enumerate() {
            if !ordered && before.get(position) == Some(addition) { continue; }
            tx.execute("INSERT INTO preference_additions VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(path,scope,position) DO UPDATE SET root=excluded.root,time=excluded.time,origin=excluded.origin,sequence=excluded.sequence,delta=excluded.delta",
                vec![text(path), text(scope), text(&root), SqliteValue::Integer(position as i64), SqliteValue::Integer(addition.revision.createdAt),
                    text(&addition.revision.originDeviceId), SqliteValue::Integer(addition.revision.sequence), SqliteValue::Integer(addition.delta)])?;
        }
        Ok(())
    })?; }
    map_delta(tx, path, "DELETE FROM preference_aliases WHERE path=?1 AND source=?2", &old.aliases, &data.aliases, |tx, source, target| {
        tx.execute("INSERT INTO preference_aliases VALUES(?1,?2,?3) ON CONFLICT(path,source) DO UPDATE SET target=excluded.target", vec![text(path), text(source), text(target)])?;
        Ok(())
    })?;
    set_delta(tx, path, "preference_deleted", "key", &old.deleted, &data.deleted)?;
    let empty_coverage = BTreeSet::new();
    if append {
        for id in &owner.current.covered {
            tx.execute("INSERT OR IGNORE INTO preference_coverage VALUES(?1,?2)", vec![text(path), text(id)])?;
        }
    } else {
        set_delta(tx, path, "preference_coverage", "id", previous.as_ref().map_or(&empty_coverage, |owner| &owner.current.covered), &owner.current.covered)?;
    }
    tx.execute("INSERT OR IGNORE INTO preference_state_layout VALUES(?1)", vec![text(path)])?;
    Ok(())
}

/// Appends a new increment batch once, without loading or rewriting older contributions.
fn append_additions(tx: &mut dyn RuntimeSqliteTransaction, owner: &OwnerState) -> Result<(), Error> {
    let path = &owner.current.data.owner.path;
    let generation = i64::try_from(owner.current.generation).map_err(|_| Error::Message("Preference generation exceeds SQL range".into()))?;
    let applied = tx.query("SELECT generation FROM preference_addition_batches WHERE path=?1", vec![text(path)])?;
    if applied.first().map(|row| row.valueAt(0)?.asI64()).transpose()?.is_some_and(|previous| previous >= generation) { return Ok(()); }
    for (scope, additions) in &owner.current.data.additions {
        let root = root(scope)?;
        let rows = tx.query("SELECT COALESCE(MAX(position)+1,0) FROM preference_additions WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?;
        let position = rows[0].valueAt(0)?.asI64()?;
        for (offset, addition) in additions.iter().enumerate() {
            let offset = i64::try_from(offset).map_err(|_| Error::Message("Preference increment count exceeds SQL range".into()))?;
            let position = position.checked_add(offset).ok_or_else(|| Error::Message("Preference increment position overflow".into()))?;
            tx.execute("INSERT INTO preference_additions VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                vec![text(path), text(scope), text(&root), SqliteValue::Integer(position), SqliteValue::Integer(addition.revision.createdAt),
                    text(&addition.revision.originDeviceId), SqliteValue::Integer(addition.revision.sequence), SqliteValue::Integer(addition.delta)])?;
        }
        tx.execute("INSERT OR IGNORE INTO preference_addition_ordered VALUES(?1,?2)", vec![text(path), text(scope)])?;
    }
    tx.execute("INSERT INTO preference_addition_batches VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET generation=excluded.generation",
        vec![text(path), SqliteValue::Integer(generation)])?;
    Ok(())
}
