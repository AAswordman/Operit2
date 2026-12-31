//! Relational preference state. Complete Data snapshots are boundary representations only.
use super::{kernel::OwnerState, Addition, Data, Path, Revision, Snapshot};
use crate::SyncOperationStore::SyncOperationStoreError as Error;
use operit_host_api::{HostResult, RuntimeSqliteTransaction, SqliteRow, SqliteValue};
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
 PRIMARY KEY(path,scope,position)) WITHOUT ROWID;
DROP INDEX IF EXISTS preference_additions_identity;
CREATE TABLE IF NOT EXISTS preference_addition_baselines(
 path TEXT NOT NULL,scope TEXT NOT NULL,origin TEXT NOT NULL,last INTEGER NOT NULL,entries TEXT NOT NULL,
 PRIMARY KEY(path,scope,origin)) WITHOUT ROWID;
CREATE TRIGGER IF NOT EXISTS preference_baseline_delete AFTER DELETE ON transaction_owners BEGIN
 DELETE FROM preference_addition_baselines WHERE path=old.path;
END;
CREATE TABLE IF NOT EXISTS preference_addition_batches(path TEXT PRIMARY KEY,generation INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS preference_addition_ordered(path TEXT NOT NULL,scope TEXT NOT NULL,PRIMARY KEY(path,scope));
CREATE TABLE IF NOT EXISTS preference_aliases(path TEXT NOT NULL,source TEXT NOT NULL,target TEXT NOT NULL,PRIMARY KEY(path,source));
CREATE TABLE IF NOT EXISTS preference_deleted(path TEXT NOT NULL,key TEXT NOT NULL,PRIMARY KEY(path,key));
CREATE TABLE IF NOT EXISTS preference_coverage(path TEXT NOT NULL,id TEXT NOT NULL,PRIMARY KEY(path,id)) WITHOUT ROWID;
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
END;
CREATE TABLE IF NOT EXISTS preference_unapplied(path TEXT NOT NULL,id TEXT NOT NULL,PRIMARY KEY(path,id)) WITHOUT ROWID;
CREATE TRIGGER IF NOT EXISTS preference_unapplied_original_insert AFTER INSERT ON originals
WHEN new.domain='preferences' AND NOT EXISTS(SELECT 1 FROM journal_work WHERE id=new.id) BEGIN
 INSERT INTO preference_unapplied SELECT new.target,new.id WHERE NOT EXISTS(
  SELECT 1 FROM preference_coverage WHERE path=new.target AND id=new.id);
END;
CREATE TRIGGER IF NOT EXISTS preference_unapplied_complete AFTER DELETE ON journal_work BEGIN
 INSERT INTO preference_unapplied SELECT target,id FROM originals WHERE id=old.id AND domain='preferences'
 AND NOT EXISTS(SELECT 1 FROM preference_coverage WHERE path=originals.target AND id=old.id);
END;
CREATE TRIGGER IF NOT EXISTS preference_unapplied_original_delete AFTER DELETE ON originals
WHEN old.domain='preferences' BEGIN
 DELETE FROM preference_unapplied WHERE path=old.target AND id=old.id;
END;
CREATE TRIGGER IF NOT EXISTS preference_unapplied_cover AFTER INSERT ON preference_coverage BEGIN
 DELETE FROM preference_unapplied WHERE path=new.path AND id=new.id;
END;
CREATE TRIGGER IF NOT EXISTS preference_unapplied_uncover AFTER DELETE ON preference_coverage BEGIN
 INSERT INTO preference_unapplied SELECT old.path,old.id FROM applied_originals
  WHERE id=old.id AND target=old.path AND domain='preferences';
END;
-- Seed once, before the marker is published. The triggers keep the same-target index exact.
INSERT OR IGNORE INTO preference_unapplied
 SELECT o.target,o.id FROM (SELECT 1 WHERE NOT EXISTS(
  SELECT 1 FROM journal_meta WHERE key='preference_unapplied_v1')) bootstrap
 CROSS JOIN applied_originals o WHERE o.domain='preferences'
 AND NOT EXISTS(SELECT 1 FROM preference_coverage c WHERE c.path=o.target AND c.id=o.id);
INSERT OR IGNORE INTO journal_meta VALUES('preference_unapplied_v1','1');";

/// Returns whether this owner's legacy JSON has already been imported atomically.
fn normalized(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<bool, Error> {
    Ok(!tx.query("SELECT 1 FROM preference_state_layout WHERE path=?1", vec![text(path)])?.is_empty())
}

/// Reads one revision from primitive SQL columns.
fn revision(row: &SqliteRow, offset: usize) -> HostResult<Revision> {
    Ok(Revision {
        createdAt: row.valueAt(offset)?.asI64()?,
        originDeviceId: row.valueAt(offset + 1)?.asString()?,
        sequence: row.valueAt(offset + 2)?.asI64()?,
    })
}

/// Pack only contributions already represented by an installed initialization. Sharing the
/// scope and origin preserves every possible late reset boundary and same-revision edit order.
pub(super) fn pack_covered(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<(), Error> {
    let eligible = "path=?1 AND EXISTS(SELECT 1 FROM _operit_initialization_coverage
        WHERE id=preference_additions.origin || ':' || preference_additions.sequence)";
    // Merge successive rotations into a single block per field and author. Positions remain
    // absolute so an uncovered suffix never needs to be rewritten or renumbered.
    tx.execute(&format!("WITH incoming AS MATERIALIZED (
            SELECT scope,origin,position,time,sequence,delta FROM preference_additions WHERE {eligible}
        ), combined AS (
            SELECT * FROM incoming UNION ALL
            SELECT b.scope,b.origin,e.value->>0,e.value->>1,e.value->>2,e.value->>3
            FROM preference_addition_baselines b JOIN (SELECT DISTINCT scope,origin FROM incoming) i
              USING(scope,origin) CROSS JOIN json_each(b.entries) e WHERE b.path=?1
        ) INSERT OR REPLACE INTO preference_addition_baselines
        SELECT ?1,scope,origin,max(position),json_group_array(json_array(position,time,sequence,delta))
        FROM combined GROUP BY scope,origin"), vec![text(path)])?;
    tx.execute(&format!("DELETE FROM preference_additions WHERE {eligible}"), vec![text(path)])?;
    Ok(())
}

/// Read all scopes for snapshots, or use exact indexed lookups for an assignment batch.
fn read_additions(tx: &mut dyn RuntimeSqliteTransaction, path: &str, data: &mut Data,
    scopes: Option<&BTreeSet<String>>) -> Result<(), Error> {
    let mut params = vec![text(path)];
    let filter = if let Some(scopes) = scopes {
        if scopes.is_empty() { return Ok(()); }
        params.push(SqliteValue::Text(serde_json::to_string(scopes)?));
        " AND scope IN (SELECT value FROM json_each(?2))"
    } else { "" };
    tx.visitRows(&format!("SELECT scope,time,origin,sequence,delta FROM (
        SELECT scope,position,time,origin,sequence,delta FROM preference_additions WHERE path=?1{filter}
        UNION ALL SELECT scope,e.value->>0,e.value->>1,origin,e.value->>2,e.value->>3
        FROM preference_addition_baselines b CROSS JOIN json_each(b.entries) e WHERE b.path=?1{filter}
    ) ORDER BY scope,position"), params, &mut |row| {
        data.additions.entry(row.valueAt(0)?.asString()?).or_default().push(addition(&row, 1)?);
        Ok(())
    })?;
    for scope in strings(tx, "SELECT scope FROM preference_addition_ordered WHERE path=?1", path)? {
        order_additions(data, &scope);
    }
    Ok(())
}

/// Reads one contribution from primitive SQL columns.
fn addition(row: &SqliteRow, offset: usize) -> HostResult<Addition> {
    Ok(Addition { revision: revision(row, offset)?, delta: row.valueAt(offset + 3)?.asI64()? })
}

/// Orders flagged scopes by revision, retaining position order among equal revisions.
fn order_additions(data: &mut Data, scope: &str) {
    if let Some(additions) = data.additions.get_mut(scope) {
        additions.sort_by(|left, right| left.revision.cmp(&right.revision));
    }
}

/// Seek once per distinct scope, not once per contribution. Decode the stored scope so
/// legacy encodings, nested assignments and record namespaces use the same key semantics.
pub(super) fn load_assigned(tx: &mut dyn RuntimeSqliteTransaction, data: &mut Data,
    roots: &BTreeSet<&str>, prefixes: &BTreeSet<&str>) -> Result<BTreeSet<String>, Error> {
    let path = data.owner.path.clone();
    let mut scopes = BTreeSet::new();
    for table in ["preference_additions", "preference_addition_baselines"] {
        let sql = format!("WITH RECURSIVE keys(scope) AS (
            SELECT min(scope) FROM {table} WHERE path=?1 UNION ALL
            SELECT (SELECT min(scope) FROM {table} WHERE path=?1 AND scope>keys.scope)
            FROM keys WHERE scope IS NOT NULL) SELECT scope FROM keys WHERE scope IS NOT NULL");
        for scope in strings(tx, &sql, &path)? {
            let key = root(&scope)?;
            if roots.contains(key.as_str()) || prefixes.iter().any(|prefix| key.starts_with(*prefix)) {
                scopes.insert(scope);
            }
        }
    }
    read_additions(tx, &path, data, Some(&scopes))?;
    Ok(scopes)
}

/// Materializes a complete owner for the synchronous write-transaction callers.
pub(super) fn load(tx: &mut dyn RuntimeSqliteTransaction, path: &str, additions: bool) -> Result<Option<OwnerState>, Error> {
    let Some((mut owner, normalized)) = load_header(tx, path)? else { return Ok(None); };
    if normalized {
        let data = &mut owner.current.data;
        read_fields(tx, path, data)?;
        if additions {
            read_additions(tx, path, data, None)?;
            owner.current.covered = strings(tx, "SELECT id FROM preference_coverage WHERE path=?1", path)?;
        }
    }
    Ok(Some(owner))
}

/// Loads one read-only snapshot without holding a storage turn across the full history.
pub(super) async fn load_snapshot(
    tx: &mut (dyn RuntimeSqliteTransaction + Send), path: &str, additions: bool,
    host: &dyn operit_host_api::RuntimeStorageHost,
) -> Result<Option<OwnerState>, Error> {
    let Some((body, normalized)) = read_header(tx, path)? else { return Ok(None); };
    let mut owner: OwnerState = if normalized {
        serde_json::from_str(&body)?
    } else {
        crate::RuntimeStorageHost::storageOperation(host, "decode legacy preference owner", move || {
            serde_json::from_str(&body)
        }).await??
    };
    if normalized {
        let data = &mut owner.current.data;
        data.values.extend(read_snapshot_values(tx, path, host).await?);
        read_metadata(tx, path, data)?;
        if additions {
            host.yieldStorageTurn().await?;
            read_snapshot_additions(tx, path, data, host).await?;
            owner.current.covered = read_snapshot_coverage(tx, path, host).await?;
        }
    }
    Ok(Some(owner))
}

/// Reads the owner header or the complete legacy owner before relational migration.
fn load_header(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<Option<(OwnerState, bool)>, Error> {
    read_header(tx, path)?.map(|(body, normalized)| Ok((serde_json::from_str(&body)?, normalized))).transpose()
}

/// Reads the owner header bytes without copying the SQL body.
fn read_header(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<Option<(String, bool)>, Error> {
    let rows = tx.query("SELECT EXISTS(SELECT 1 FROM preference_state_layout WHERE path=?1), state
        FROM transaction_owners WHERE path=?1", vec![text(path)])?;
    let Some(mut row) = rows.into_iter().next() else { return Ok(None); };
    let Some(SqliteValue::Text(body)) = row.values.pop() else {
        return Err(operit_host_api::HostError::new("Invalid preference owner state column").into());
    };
    Ok(Some((body, row.valueAt(0)?.asI64()? != 0)))
}

/// Loads the relational fields shared by partial and complete owner reads.
fn read_fields(tx: &mut dyn RuntimeSqliteTransaction, path: &str, data: &mut Data) -> Result<(), Error> {
    tx.visitRows("SELECT key,value FROM preference_values WHERE path=?1 ORDER BY key", vec![text(path)], &mut |row| {
        let value = decode_value(row.valueAt(1)?)?;
        data.values.insert(row.valueAt(0)?.asString()?, value);
        Ok(())
    })?;
    read_metadata(tx, path, data)
}

/// Decodes a persisted value with the SQL read path's original error type.
fn decode_value(value: &SqliteValue) -> HostResult<serde_json::Value> {
    match value {
        SqliteValue::Text(value) => serde_json::from_str(value).map_err(|error| operit_host_api::HostError::new(error.to_string())),
        _ => Err(operit_host_api::HostError::new("Invalid preference value column")),
    }
}

/// Reads business values in key order from the same pinned snapshot.
async fn read_snapshot_values(tx: &mut (dyn RuntimeSqliteTransaction + Send), path: &str,
    host: &dyn operit_host_api::RuntimeStorageHost) -> Result<BTreeMap<String, serde_json::Value>, Error> {
    let mut values = BTreeMap::<String, serde_json::Value>::new();
    loop {
        let mut params = vec![text(path)];
        let after = if let Some((key, _)) = values.last_key_value() {
            params.push(text(key));
            " AND key>?2"
        } else { "" };
        let rows = tx.query(&format!("SELECT key,value FROM preference_values WHERE path=?1{after}
            ORDER BY key LIMIT {SNAPSHOT_PAGE}"), params)?;
        if rows.is_empty() { break; }
        let count = rows.len();
        values = crate::RuntimeStorageHost::storageOperation(host, "decode preference values", move || {
            for row in rows {
                let value = decode_value(row.valueAt(1)?)?;
                values.insert(row.valueAt(0)?.asString()?, value);
            }
            Ok::<_, operit_host_api::HostError>(values)
        }).await??;
        if count < SNAPSHOT_PAGE { break; }
    }
    Ok(values)
}

/// Reads normalized replay metadata shared by partial and complete owner reads.
fn read_metadata(tx: &mut dyn RuntimeSqliteTransaction, path: &str, data: &mut Data) -> Result<(), Error> {
    for row in tx.query("SELECT scope,time,origin,sequence FROM preference_versions WHERE path=?1", vec![text(path)])? {
        data.versions.insert(row.valueAt(0)?.asString()?, revision(&row, 1)?);
    }
    for row in tx.query("SELECT source,target FROM preference_aliases WHERE path=?1", vec![text(path)])? {
        data.aliases.insert(row.valueAt(0)?.asString()?, row.valueAt(1)?.asString()?);
    }
    data.deleted = strings(tx, "SELECT key FROM preference_deleted WHERE path=?1", path)?;
    Ok(())
}

const SNAPSHOT_PAGE: usize = 512;

/// Reads one baseline block per seek and inserts each entry in absolute position order.
async fn read_snapshot_baselines(
    tx: &mut (dyn RuntimeSqliteTransaction + Send), path: &str,
    host: &dyn operit_host_api::RuntimeStorageHost,
) -> Result<BTreeMap<String, BTreeMap<(i64, usize), Addition>>, Error> {
    let mut packed = BTreeMap::<String, BTreeMap<(i64, usize), Addition>>::new();
    let mut cursor: Option<(String, String)> = None;
    loop {
        let mut params = vec![text(path)];
        let after = if let Some((scope, origin)) = &cursor {
            params.extend([text(scope), text(origin)]);
            " AND (scope,origin)>(?2,?3)"
        } else { "" };
        let rows = tx.query(&format!("SELECT scope,origin,entries FROM preference_addition_baselines
            WHERE path=?1{after} ORDER BY scope,origin LIMIT 1"), params)?;
        let Some(mut row) = rows.into_iter().next() else { break; };
        let scope = row.valueAt(0)?.asString()?;
        let origin = row.valueAt(1)?.asString()?;
        let Some(SqliteValue::Text(entries)) = row.values.pop() else {
            return Err(operit_host_api::HostError::new("Invalid preference baseline entries column").into());
        };
        let mut additions = packed.remove(&scope).unwrap_or_default();
        let next_origin = origin.clone();
        let additions = crate::RuntimeStorageHost::storageOperation(host, "decode preference baseline", move || {
            let entries: Vec<[i64; 4]> = serde_json::from_str(&entries)?;
            for [position, created_at, sequence, delta] in entries {
                // Live rows use zero. Packed rows retain origin and JSON order at equal positions.
                additions.insert((position, additions.len() + 1), Addition {
                    revision: Revision { createdAt: created_at, originDeviceId: origin.clone(), sequence },
                    delta,
                });
            }
            Ok::<_, serde_json::Error>(additions)
        }).await??;
        if !additions.is_empty() { packed.insert(scope.clone(), additions); }
        cursor = Some((scope, next_origin));
        host.yieldStorageTurn().await?;
    }
    Ok(packed)
}

/// Seeks live additions in key order, merging packed and live positions before revision ordering.
async fn read_snapshot_additions(
    tx: &mut (dyn RuntimeSqliteTransaction + Send), path: &str, data: &mut Data,
    host: &dyn operit_host_api::RuntimeStorageHost,
) -> Result<(), Error> {
    let mut packed = read_snapshot_baselines(tx, path, host).await?;
    let mut cursor: Option<(String, i64)> = None;
    loop {
        let mut params = vec![text(path)];
        let after = if let Some((scope, position)) = &cursor {
            params.extend([text(scope), SqliteValue::Integer(*position)]);
            " AND (scope,position)>(?2,?3)"
        } else { "" };
        let rows = tx.query(&format!("SELECT scope,position,time,origin,sequence,delta FROM preference_additions
            WHERE path=?1{after} ORDER BY scope,position LIMIT {SNAPSHOT_PAGE}"), params)?;
        let count = rows.len();
        for row in rows {
            let scope = row.valueAt(0)?.asString()?;
            let position = row.valueAt(1)?.asI64()?;
            let contribution = addition(&row, 2)?;
            if let Some(additions) = packed.get_mut(&scope) {
                additions.insert((position, 0), contribution);
            } else {
                data.additions.entry(scope.clone()).or_default().push(contribution);
            }
            cursor = Some((scope, position));
        }
        if count < SNAPSHOT_PAGE { break; }
        host.yieldStorageTurn().await?;
    }
    let ordered = strings(tx, "SELECT scope FROM preference_addition_ordered WHERE path=?1", path)?;
    let mut additions = std::mem::take(&mut data.additions);
    data.additions = crate::RuntimeStorageHost::storageOperation(host, "assemble preference additions", move || {
        for (scope, positioned) in packed {
            additions.entry(scope).or_default().extend(positioned.into_values());
        }
        for scope in ordered {
            if let Some(entries) = additions.get_mut(&scope) {
                entries.sort_by(|left, right| left.revision.cmp(&right.revision));
            }
        }
        additions
    }).await?;
    Ok(())
}

/// Seeks coverage IDs through the path's primary-key range in bounded pages.
async fn read_snapshot_coverage(
    tx: &mut (dyn RuntimeSqliteTransaction + Send), path: &str,
    host: &dyn operit_host_api::RuntimeStorageHost,
) -> Result<BTreeSet<String>, Error> {
    let mut covered = BTreeSet::<String>::new();
    loop {
        let mut params = vec![text(path)];
        let after = if let Some(id) = covered.last() {
            params.push(text(id));
            " AND id>?2"
        } else { "" };
        let rows = tx.query(&format!("SELECT id FROM preference_coverage WHERE path=?1{after}
            ORDER BY id LIMIT {SNAPSHOT_PAGE}"), params)?;
        let count = rows.len();
        for row in rows { covered.insert(row.valueAt(0)?.asString()?); }
        if count < SNAPSHOT_PAGE { break; }
        host.yieldStorageTurn().await?;
    }
    Ok(covered)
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
pub(super) async fn coverage(tx: &mut (dyn RuntimeSqliteTransaction + Send), path: &str,
    host: &dyn operit_host_api::RuntimeStorageHost) -> Result<BTreeSet<String>, Error> {
    if !normalized(tx, path)? {
        return Ok(load_snapshot(tx, path, true, host).await?.map_or_else(BTreeSet::new, |owner| owner.current.covered));
    }
    read_snapshot_coverage(tx, path, host).await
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
    let removed = previous.difference(current).collect::<Vec<_>>();
    if !removed.is_empty() {
        tx.execute(&format!("DELETE FROM {table} WHERE path=?1 AND {column} IN (SELECT value FROM json_each(?2))"),
            vec![text(path), SqliteValue::Text(serde_json::to_string(&removed)?)])?;
    }
    let added = current.difference(previous).collect::<Vec<_>>();
    if !added.is_empty() {
        tx.execute(&format!("INSERT INTO {table}(path,{column}) SELECT ?1,value FROM json_each(?2)"),
            vec![text(path), SqliteValue::Text(serde_json::to_string(&added)?)])?;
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
    save_delta(tx, owner, append, None, &BTreeSet::new())
}

/// Reuses the committed state when the caller still holds the owner's transaction lock.
pub(super) fn save_delta(
    tx: &mut dyn RuntimeSqliteTransaction, owner: &OwnerState, append: bool, previous: Option<&OwnerState>, replaced: &BTreeSet<String>,
) -> Result<(), Error> {
    let path = &owner.current.data.owner.path;
    let generation = if append {
        let generation = i64::try_from(owner.current.generation).map_err(|_| Error::Message("Preference generation exceeds SQL range".into()))?;
        let applied = tx.query("SELECT generation FROM preference_addition_batches WHERE path=?1", vec![text(path)])?;
        // The generation and all relational rows commit atomically.
        if applied.first().map(|row| row.valueAt(0)?.asI64()).transpose()?.is_some_and(|previous| previous >= generation) {
            return Ok(());
        }
        Some(generation)
    } else { None };
    let loaded = if previous.is_none() && normalized(tx, path)? { load(tx, path, !append)? } else { None };
    let previous = previous.or(loaded.as_ref());
    let empty = Data::empty(owner.current.data.owner.clone());
    let old = previous.map_or(&empty, |owner| &owner.current.data);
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
    if let Some(generation) = generation {
        // The generation guard above covers both deletion and insertion on intent recovery.
        let mut repack = false;
        for scope in replaced {
            repack |= tx.execute("DELETE FROM preference_addition_baselines WHERE path=?1 AND scope=?2",
                vec![text(path), text(scope)])? > 0;
            tx.execute("DELETE FROM preference_additions WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?;
            tx.execute("DELETE FROM preference_addition_ordered WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?;
        }
        append_additions(tx, owner, generation)?;
        if repack { pack_covered(tx, path)?; }
    } else {
        // An assignment can discard all or part of a packed field. Replace affected blocks
        // inside this commit, without touching unrelated fields or the append-only fast path.
        let mut repack = false;
        for scope in old.additions.keys().filter(|scope| old.additions.get(*scope) != data.additions.get(*scope)) {
            if tx.execute("DELETE FROM preference_addition_baselines WHERE path=?1 AND scope=?2",
                vec![text(path), text(scope)])? > 0 {
                repack = true;
                tx.execute("INSERT OR IGNORE INTO preference_addition_ordered VALUES(?1,?2)", vec![text(path), text(scope)])?;
            }
        }
        map_delta(tx, path, "DELETE FROM preference_additions WHERE path=?1 AND scope=?2", &old.additions, &data.additions, |tx, scope, additions| {
            let before = old.additions.get(scope).map(Vec::as_slice).unwrap_or(&[]);
            let root = root(scope)?;
            let ordered = !tx.query("SELECT 1 FROM preference_addition_ordered WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?.is_empty();
            if ordered {
                tx.execute("DELETE FROM preference_additions WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?;
                tx.execute("DELETE FROM preference_addition_ordered WHERE path=?1 AND scope=?2", vec![text(path), text(scope)])?;
            }
            tx.execute("DELETE FROM preference_additions WHERE path=?1 AND scope=?2 AND position>=?3",
                vec![text(path), text(scope), SqliteValue::Integer(additions.len() as i64)])?;
            write_additions(tx, path, scope, &root, 0, additions, if ordered { &[] } else { before })?;
            Ok(())
        })?;
        if repack { pack_covered(tx, path)?; }
    }
    map_delta(tx, path, "DELETE FROM preference_aliases WHERE path=?1 AND source=?2", &old.aliases, &data.aliases, |tx, source, target| {
        tx.execute("INSERT INTO preference_aliases VALUES(?1,?2,?3) ON CONFLICT(path,source) DO UPDATE SET target=excluded.target", vec![text(path), text(source), text(target)])?;
        Ok(())
    })?;
    set_delta(tx, path, "preference_deleted", "key", &old.deleted, &data.deleted)?;
    let empty_coverage = BTreeSet::new();
    if append {
        if !owner.current.covered.is_empty() {
            tx.execute("INSERT OR IGNORE INTO preference_coverage SELECT ?1,value FROM json_each(?2)",
                vec![text(path), SqliteValue::Text(serde_json::to_string(&owner.current.covered)?)])?;
        }
    } else {
        set_delta(tx, path, "preference_coverage", "id", previous.map_or(&empty_coverage, |owner| &owner.current.covered), &owner.current.covered)?;
    }
    tx.execute("INSERT OR IGNORE INTO preference_state_layout VALUES(?1)", vec![text(path)])?;
    Ok(())
}

/// Share bounded writes between checkpoint replacement and ordinary appended increments.
fn write_additions(tx: &mut dyn RuntimeSqliteTransaction, path: &str, scope: &str, root: &str,
    position: i64, additions: &[super::Addition], before: &[super::Addition]) -> Result<(), Error> {
    for (batch, entries) in additions.chunks(128).enumerate() {
        let mut params = vec![text(path), text(scope), text(root)];
        let mut values = Vec::new();
        for (offset, addition) in entries.iter().enumerate() {
            let index = batch * 128 + offset;
            if before.get(index) == Some(addition) { continue; }
            values.push("(?1,?2,?3,?,?,?,?,?)");
            params.extend([SqliteValue::Integer(position + index as i64),
                SqliteValue::Integer(addition.revision.createdAt), text(&addition.revision.originDeviceId),
                SqliteValue::Integer(addition.revision.sequence), SqliteValue::Integer(addition.delta)]);
        }
        if values.is_empty() { continue; }
        let mut sql = format!("INSERT INTO preference_additions VALUES {}", values.join(","));
        if !before.is_empty() {
            sql.push_str(" ON CONFLICT(path,scope,position) DO UPDATE SET root=excluded.root,time=excluded.time,
                origin=excluded.origin,sequence=excluded.sequence,delta=excluded.delta");
        }
        tx.execute(&sql, params)?;
    }
    Ok(())
}

/// Appends a new increment batch once, without loading or rewriting older contributions.
fn append_additions(tx: &mut dyn RuntimeSqliteTransaction, owner: &OwnerState, generation: i64) -> Result<(), Error> {
    let path = &owner.current.data.owner.path;
    for (scope, additions) in &owner.current.data.additions {
        let root = root(scope)?;
        let rows = tx.query("SELECT COALESCE(MAX(position)+1,0) FROM (
            SELECT MAX(position) AS position FROM preference_additions WHERE path=?1 AND scope=?2
            UNION ALL SELECT MAX(last) FROM preference_addition_baselines WHERE path=?1 AND scope=?2)", vec![text(path), text(scope)])?;
        let position = rows[0].valueAt(0)?.asI64()?;
        let last_offset = i64::try_from(additions.len().saturating_sub(1))
            .map_err(|_| Error::Message("Preference increment count exceeds SQL range".into()))?;
        position.checked_add(last_offset).ok_or_else(|| Error::Message("Preference increment position overflow".into()))?;
        write_additions(tx, path, scope, &root, position, additions, &[])?;
        tx.execute("INSERT OR IGNORE INTO preference_addition_ordered VALUES(?1,?2)", vec![text(path), text(scope)])?;
    }
    tx.execute("INSERT INTO preference_addition_batches VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET generation=excluded.generation",
        vec![text(path), SqliteValue::Integer(generation)])?;
    Ok(())
}
