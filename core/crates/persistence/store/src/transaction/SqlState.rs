//! Incremental logical SQL state. Triggers retain changed keys; indexed SHA-256 partitions retain the current logical state.
use std::collections::{BTreeMap, BTreeSet};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use crate::sync::SqlChatSyncStore::scopes;
use crate::Transaction::Revision;
use crate::PluginExtensions::{decodePluginExtensions, encodePluginExtensions};
use crate::SqliteStore::{SqliteRowGet, SqliteStoreError, SqliteTransaction};
use operit_host_api::{HostError, SqliteValue};
use super::{Cell, Owner, Result, Snapshot, sql_identifier};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS _operit_state_layout(id INTEGER PRIMARY KEY CHECK(id=1),schema_version INTEGER NOT NULL,owner TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _operit_state_tables(name TEXT PRIMARY KEY,definition TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _operit_state_dirty(name TEXT NOT NULL,key TEXT NOT NULL,PRIMARY KEY(name,key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS _operit_state_rows(name TEXT NOT NULL,key TEXT NOT NULL,raw TEXT,raw_bytes INTEGER,content TEXT,content_bytes INTEGER,PRIMARY KEY(name,key)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS _operit_state_rows_raw ON _operit_state_rows(name,raw);
CREATE INDEX IF NOT EXISTS _operit_state_rows_content ON _operit_state_rows(name,content);
CREATE TABLE IF NOT EXISTS _operit_state_roots(kind INTEGER NOT NULL,name TEXT NOT NULL,root TEXT,PRIMARY KEY(kind,name)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS _operit_state_nodes(kind INTEGER NOT NULL,name TEXT NOT NULL,id TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(kind,name,id)) WITHOUT ROWID;";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Summary {
    pub hash: String,
    pub rows: u64,
    pub bytes: u64,
}

/// Accumulates sorted row fingerprints into a fixed, bounded set of SHA-256 partitions.
#[derive(Default)]
struct Buckets(BTreeMap<u8, Bucket>);

struct Bucket {
    hash: Sha256,
    rows: u64,
    bytes: u64,
}
impl Buckets {
    /// Hashes ordered row fingerprints and exact multiplicities with unambiguous fixed widths.
    fn push(&mut self, key: &str, bytes: u64, copies: u64, distinct: bool) -> Result<()> {
        let prefix = u8::from_str_radix(&key[..2], 16).map_err(|e| e.to_string())?;
        let count = if distinct { 1 } else { copies };
        let bucket = self.0.entry(prefix).or_insert_with(|| Bucket {
            hash: Sha256::new_with_prefix(b"sql-state-partition-v2"), rows: 0, bytes: 0,
        });
        bucket.hash.update(key.as_bytes());
        bucket.hash.update(count.to_be_bytes());
        bucket.rows = bucket.rows.checked_add(count).ok_or("SQL state row count overflow")?;
        bucket.bytes = bytes.checked_mul(count).and_then(|size| bucket.bytes.checked_add(size))
            .ok_or("SQL state size overflow")?;
        Ok(())
    }

    /// Finalizes only bounded metadata, with no business records retained in memory.
    fn finish(self) -> BTreeMap<u8, Summary> {
        self.0.into_iter().map(|(prefix, bucket)| (prefix, Summary {
            hash: format!("{:x}", bucket.hash.finalize()), rows: bucket.rows, bytes: bucket.bytes,
        })).collect()
    }
}

/// Hashes bounded index metadata using its typed JSON representation.
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value).map_err(|e| e.to_string())?)))
}

/// Converts a storage diagnostic at the SQL transaction boundary.
fn error(value: impl std::fmt::Display) -> SqliteStoreError { SqliteStoreError::Message(value.to_string()) }

/// Binds an index key as SQLite text.
fn text(value: &str) -> SqliteValue { SqliteValue::Text(value.into()) }

/// Binds the partition identities, exact logical multiplicities and byte sizes to one table root.
fn summarize(buckets: &BTreeMap<u8, Summary>) -> Result<Summary> {
    let mut result = Summary { hash: hash(&("sql-state-table-v2", buckets))?, rows: 0, bytes: 0 };
    for bucket in buckets.values() {
        result.rows = result.rows.checked_add(bucket.rows).ok_or("SQL state row count overflow")?;
        result.bytes = result.bytes.checked_add(bucket.bytes).ok_or("SQL state size overflow")?;
    }
    Ok(result)
}

/// Reads the complete, bounded table root without visiting its records or partitions.
fn table_summary(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str) -> Result<Summary> {
    let row = tx.queryOne("SELECT root FROM _operit_state_roots WHERE kind=?1 AND name=?2",
        vec![SqliteValue::Integer(kind), text(name)]).map_err(|e| e.to_string())?
        .ok_or("Missing SQL state root")?;
    serde_json::from_str(&row.get::<_, String>(0).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Shares the exact partition identities used for both table roots and file corrections.
pub(super) fn partitions(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str) -> Result<BTreeMap<u8, Summary>> {
    tx.queryRows("SELECT id,value FROM _operit_state_nodes WHERE kind=?1 AND name=?2 ORDER BY id",
        vec![SqliteValue::Integer(kind), text(name)]).map_err(|e| e.to_string())?.into_iter().map(|row| {
        let prefix = u8::from_str_radix(&row.get::<_, String>(0).map_err(|e| e.to_string())?, 16).map_err(|e| e.to_string())?;
        let summary = serde_json::from_str(&row.get::<_, String>(1).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        Ok((prefix, summary))
    }).collect()
}

/// Publishes a table root from at most 256 partition summaries inside the owner's transaction.
fn publish_root(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str) -> Result<()> {
    let buckets = partitions(tx, kind, name)?;
    tx.execute("INSERT INTO _operit_state_roots VALUES(?1,?2,?3) ON CONFLICT(kind,name) DO UPDATE SET root=excluded.root",
        vec![SqliteValue::Integer(kind), text(name), text(&serde_json::to_string(&summarize(&buckets)?).map_err(|e| e.to_string())?)])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Replaces one partition summary, deleting empty partitions immediately.
fn save_bucket(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str, prefix: u8, summary: Option<&Summary>) -> Result<()> {
    let mut params = vec![SqliteValue::Integer(kind), text(name), text(&format!("{prefix:02x}"))];
    if let Some(summary) = summary {
        params.push(text(&serde_json::to_string(summary).map_err(|e| e.to_string())?));
        tx.execute("INSERT INTO _operit_state_nodes VALUES(?1,?2,?3,?4) ON CONFLICT(kind,name,id) DO UPDATE SET value=excluded.value", params)
            .map_err(|e| e.to_string())?;
    } else {
        tx.execute("DELETE FROM _operit_state_nodes WHERE kind=?1 AND name=?2 AND id=?3", params).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Selects the historical business projection shared by live SQL and exported snapshots.
fn local_columns<'a>(owner: &Owner, name: &str) -> &'a [&'a str] {
    if owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH {
        match name { "messages" => &["messageId"], "message_variants" => &["variantId"],
            "sync_sql_versions" => &["createdAt", "origin", "sequence"], _ => &[] }
    } else {
        match name { "_operit_values" => &["version"], "_operit_versions" => &["created_at", "origin", "sequence"],
            "_operit_merge_map" => &["origin"], _ => &[] }
    }
}

/// Keeps alias equivalence as a graph-wide projection with the existing cycle semantics.
fn aliases(owner: &Owner, name: &str) -> bool {
    owner.path != operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH && name == "_operit_merge_map"
}

/// Identifies chat records whose extension objects may predate canonical storage.
fn chat_extensions(owner: &Owner, name: &str) -> bool {
    owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH
        && matches!(name, "chats" | "messages" | "message_variants")
}

/// Identifies clocks whose business keys depend on the retained deletion scopes.
fn chat_scopes(owner: &Owner, name: &str) -> bool {
    owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH && name == "sync_sql_versions"
}

struct ScopeVersion {
    kind: String,
    chat: String,
    time: i64,
    index: i64,
    revision: Revision,
}
impl ScopeVersion {
    /// Decodes a scope independently of physical SQL column order.
    fn decode(columns: &[String], row: &[Cell]) -> Result<Self> {
        let cell = |name: &str| columns.iter().position(|column| column == name).and_then(|index| row.get(index))
            .ok_or_else(|| format!("Missing SQL scope column: {name}"));
        let text = |name| match cell(name)? { Cell::Text(value) => Ok(value.clone()), _ => Err(format!("Expected scope text: {name}")) };
        let integer = |name| match cell(name)? { Cell::Integer(value) => Ok(*value), _ => Err(format!("Expected scope integer: {name}")) };
        Ok(Self { kind: text("kind")?, chat: text("chatId")?, time: integer("timestamp")?, index: integer("variantIndex")?,
            revision: Revision { createdAt: integer("createdAt")?, originDeviceId: text("origin")?, sequence: integer("sequence")? } })
    }

    /// Uses the same deletion clocks and causal order as business row acceptance.
    fn visible(&self, tx: &mut SqliteTransaction<'_>) -> Result<bool> {
        scopes::content_visible(tx, &self.kind, &self.chat, self.time, self.index, &self.revision).map_err(|e| e.to_string())
    }
}

/// Materializes only small scope clocks into an indexed staging table, never message bodies.
fn stage_scopes(tx: &mut SqliteTransaction<'_>, columns: &[String]) -> Result<()> {
    if tx.queryOne("SELECT 1 FROM sqlite_master WHERE type='table' AND name='sync_sql_versions'", vec![]).map_err(|e| e.to_string())?.is_some() { return Ok(()); }
    tx.execute("CREATE TABLE sync_sql_versions(kind TEXT NOT NULL,chatId TEXT NOT NULL,timestamp INTEGER NOT NULL,variantIndex INTEGER NOT NULL,createdAt INTEGER NOT NULL,origin TEXT NOT NULL,sequence INTEGER NOT NULL,PRIMARY KEY(kind,chatId,timestamp,variantIndex)) WITHOUT ROWID", vec![]).map_err(|e| e.to_string())?;
    let mut last = String::new();
    loop {
        let rows = tx.queryRows("SELECT value FROM rows WHERE name='sync_sql_versions' AND value>?1 ORDER BY value LIMIT 256", vec![text(&last)]).map_err(|e| e.to_string())?;
        if rows.is_empty() { break; }
        for row in rows {
            last = row.get(0).map_err(|e| e.to_string())?;
            let cells: Vec<Cell> = serde_json::from_str(&last).map_err(|e| e.to_string())?;
            let scope = ScopeVersion::decode(columns, &cells)?;
            tx.execute("INSERT INTO sync_sql_versions VALUES(?1,?2,?3,?4,?5,?6,?7)", vec![text(&scope.kind), text(&scope.chat), SqliteValue::Integer(scope.time),
                SqliteValue::Integer(scope.index), SqliteValue::Integer(scope.revision.createdAt), text(&scope.revision.originDeviceId), SqliteValue::Integer(scope.revision.sequence)]).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Shares the raw index only when every cell already has its business representation.
fn needs_projection(owner: &Owner, name: &str) -> bool {
    !local_columns(owner, name).is_empty() || chat_extensions(owner, name)
}

/// Normalizes historical extension objects only for content comparison, preserving raw CAS bytes.
fn project(owner: &Owner, name: &str, columns: &[String], row: &[Cell]) -> Result<Vec<Cell>> {
    if row.len() != columns.len() { return Err("SQL content projection has an invalid row width".into()); }
    let local = local_columns(owner, name);
    let extensions = chat_extensions(owner, name);
    row.iter().zip(columns).filter(|(_, column)| !local.contains(&column.as_str())).map(|(cell, column)| {
        if extensions && column == "pluginExtensions" {
            let Cell::Text(json) = cell else { return Err("Expected pluginExtensions text".into()); };
            return decodePluginExtensions(json).and_then(|values| encodePluginExtensions(&values))
                .map(Cell::Text).map_err(|error| error.to_string());
        }
        Ok(cell.clone())
    }).collect()
}

/// Hashes one current row and measures its exact canonical typed representation.
fn record(row: &[Cell]) -> Result<(String, u64)> {
    super::serialized_digest(&row)
}

/// Combines table roots and schema while preserving the historical logical JSON byte count.
fn combine(columns: &BTreeMap<String, Vec<String>>, tables: &BTreeMap<String, Summary>) -> Result<Summary> {
    let empty = columns.iter().map(|(name, columns)| (name, serde_json::json!({"columns":columns,"rows":[]}))).collect::<BTreeMap<_, _>>();
    let mut result = Summary { hash: hash(&("sql-state-v2", columns, tables))?, rows: 0,
        bytes: serde_json::to_vec(&empty).map_err(|e| e.to_string())?.len() as u64 };
    for summary in tables.values() {
        result.rows = result.rows.checked_add(summary.rows).ok_or("SQL state row count overflow")?;
        result.bytes = result.bytes.checked_add(summary.bytes).and_then(|bytes| bytes.checked_add(summary.rows.saturating_sub(1)))
            .ok_or("SQL state size overflow")?;
    }
    Ok(result)
}

/// Retains bounded fingerprints and multiplicities beside an immutable disk-backed snapshot.
fn write_snapshot_hashes(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str, rows: &[(String, u64, i64)]) -> Result<()> {
    for batch in rows.chunks(128) {
        let params = batch.iter().flat_map(|(hash, bytes, copies)| [SqliteValue::Integer(kind), text(name), text(hash),
            SqliteValue::Integer(*bytes as i64), SqliteValue::Integer(*copies)]).collect();
        tx.execute(&format!("INSERT INTO _operit_state_snapshot VALUES {} ON CONFLICT(kind,name,hash) DO UPDATE SET copies=copies+excluded.copies",
            vec!["(?,?,?,?,?)"; batch.len()].join(",")), params).map_err(|e|e.to_string())?;
    }
    Ok(())
}

/// Hashes snapshot rows in bounded pages; raw tables share their tree with the business projection.
fn staged(sql: &super::sql_snapshot::SqlSnapshot, owner: &Owner, projected: bool) -> Result<Summary> {
    sql.store().transaction(|tx| {
        for statement in SCHEMA.split(';').filter(|sql| !sql.trim().is_empty()) { tx.execute(statement, vec![])?; }
        tx.execute("CREATE TABLE IF NOT EXISTS _operit_state_snapshot(kind INTEGER NOT NULL,name TEXT NOT NULL,hash TEXT NOT NULL,bytes INTEGER NOT NULL,copies INTEGER NOT NULL,PRIMARY KEY(kind,name,hash)) WITHOUT ROWID", vec![])?;
        if projected {
            for (name, columns) in &sql.columns {
                if chat_scopes(owner, name) { stage_scopes(tx, columns).map_err(error)?; }
            }
        }
        let mut schema = BTreeMap::new();
        let mut summaries = BTreeMap::new();
        for (name, columns) in &sql.columns {
            if projected && columns.is_empty() { return Err(error(format!("Missing synchronized SQL table: {name}"))); }
            let local = local_columns(owner, name);
            let kind = i64::from(projected && needs_projection(owner, name));
            if tx.queryOne("SELECT 1 FROM _operit_state_roots WHERE kind=?1 AND name=?2", vec![SqliteValue::Integer(kind), text(name)])?.is_none() {
                if kind == 1 && aliases(owner, name) {
                    // Alias meaning depends on the complete equivalence graph, independently of payload size.
                    let mut rows = Vec::new();
                    tx.visitRows("SELECT value,copies FROM rows WHERE name=?1", vec![text(name)], &mut |row| {
                        let encoded: String = row.get(0).map_err(|e|HostError::new(e.to_string()))?;
                        let copies: i64 = row.get(1).map_err(|e|HostError::new(e.to_string()))?;
                        let value: Value = serde_json::from_str(&encoded).map_err(|e|HostError::new(e.to_string()))?;
                        for _ in 0..copies { rows.push(value.clone()); }
                        Ok(())
                    })?;
                    let value = super::project_sql_alias_closure(&serde_json::json!({"columns":columns,"rows":rows}), local, "remote_key", "canonical_key").map_err(error)?;
                    let mut hashes = Vec::new();
                    for row in value["rows"].as_array().ok_or_else(||error("Missing alias rows"))? {
                        let row: Vec<Cell> = serde_json::from_value(row.clone()).map_err(error)?;
                        let (hash, bytes) = record(&row).map_err(error)?;
                        hashes.push((hash, bytes, 1));
                        if hashes.len() == 128 { write_snapshot_hashes(tx, kind, name, &hashes).map_err(error)?; hashes.clear(); }
                    }
                    write_snapshot_hashes(tx, kind, name, &hashes).map_err(error)?;
                } else {
                    let mut last = String::new();
                    loop {
                        let mut hashes = Vec::new();
                        let boundary = last.clone();
                        let mut scope_rows = Vec::new();
                        tx.visitRows("SELECT value,copies FROM rows WHERE name=?1 AND value>?2 ORDER BY value LIMIT 256", vec![text(name), text(&boundary)], &mut |row| {
                            let encoded: String = row.get(0).map_err(|e|HostError::new(e.to_string()))?;
                            let copies: i64 = row.get(1).map_err(|e|HostError::new(e.to_string()))?;
                            if kind == 1 && chat_scopes(owner, name) {
                                scope_rows.push((serde_json::from_str::<Vec<Cell>>(&encoded).map_err(|e|HostError::new(e.to_string()))?, copies));
                                last = encoded;
                                return Ok(());
                            }
                            let (hash, bytes) = if kind == 0 { (format!("{:x}",Sha256::digest(encoded.as_bytes())),encoded.len() as u64) }
                                else {
                                    let cells: Vec<Cell> = serde_json::from_str(&encoded).map_err(|e|HostError::new(e.to_string()))?;
                                    record(&project(owner, name, columns, &cells).map_err(HostError::new)?).map_err(HostError::new)?
                                };
                            hashes.push((hash,bytes,copies));
                            last = encoded;
                            Ok(())
                        })?;
                        for (cells, copies) in scope_rows {
                            if ScopeVersion::decode(columns, &cells).and_then(|scope| scope.visible(tx)).map_err(error)? {
                                let (hash, bytes) = record(&project(owner, name, columns, &cells).map_err(error)?).map_err(error)?;
                                hashes.push((hash, bytes, copies));
                            }
                        }
                        if last == boundary { break; }
                        write_snapshot_hashes(tx, kind, name, &hashes).map_err(error)?;
                    }
                }
                let query = format!("SELECT hash,bytes,copies FROM _operit_state_snapshot WHERE kind={kind} AND name=?1 AND hash>?2 ORDER BY hash LIMIT 256");
                build_buckets(tx, kind, name, kind == 1, &query).map_err(error)?;
            }
            let summary = table_summary(tx, kind, name).map_err(error)?;
            summaries.insert(name.clone(), summary);
            schema.insert(name.clone(), columns.iter().filter(|column| !projected || !local.contains(&column.as_str())).cloned().collect());
        }
        combine(&schema, &summaries).map_err(error)
    }).map_err(|e|e.to_string())
}

/// Computes the same deterministic summary for a transferred snapshot without changing its immutable encoding.
pub(crate) fn snapshot(snapshot: &Snapshot, projected: bool) -> Result<Summary> {
    if let Some(sql) = &snapshot.data.sql { return staged(sql, &snapshot.data.owner, projected); }
    let columns = snapshot.data.values.iter().map(|(name, value)| serde_json::from_value(value["columns"].clone())
        .map(|columns| (name.clone(), columns)).map_err(|e| e.to_string())).collect::<Result<BTreeMap<String, Vec<String>>>>()?;
    let mut deletions = BTreeMap::<String, Vec<ScopeVersion>>::new();
    if projected {
        for (name, columns) in &columns {
            if !chat_scopes(&snapshot.data.owner, name) { continue; }
            for row in snapshot.data.values[name]["rows"].as_array().ok_or("Missing SQL scope rows")? {
                let cells: Vec<Cell> = serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
                let scope = ScopeVersion::decode(columns, &cells)?;
                if scope.kind.starts_with("delete:") { deletions.entry(scope.chat.clone()).or_default().push(scope); }
            }
        }
    }
    let mut schema = BTreeMap::new();
    let mut tables = BTreeMap::new();
    for (name, columns) in columns {
        if projected && columns.is_empty() { return Err(format!("Missing synchronized SQL table: {name}")); }
        let distinct = projected && needs_projection(&snapshot.data.owner, &name);
        let mut records = BTreeMap::<String, (u64, u64)>::new();
        let mut append = |row: Vec<Cell>| -> Result<()> {
            if projected && chat_scopes(&snapshot.data.owner, &name) {
                let scope = ScopeVersion::decode(&columns, &row)?;
                if matches!(scope.kind.as_str(), "chats" | "messages" | "message_variants") &&
                    deletions.get(&scope.chat).is_some_and(|rows| rows.iter().any(|deletion| {
                        deletion.kind == "delete:chats" || (scopes::deletion_covers(&scope.kind, scope.time, scope.index,
                            &deletion.kind, deletion.time, deletion.index) && super::newer(&deletion.revision, &scope.revision))
                    })) { return Ok(()); }
            }
            let row = if projected { project(&snapshot.data.owner, &name, &columns, &row)? } else { row };
            let (key, bytes) = record(&row)?;
            records.entry(key).or_insert((bytes, 0)).1 += 1;
            Ok(())
        };
        if projected && aliases(&snapshot.data.owner, &name) {
            let value = snapshot.data.values[&name].clone();
            let value = super::project_sql_alias_closure(&value, local_columns(&snapshot.data.owner, &name), "remote_key", "canonical_key")?;
            for row in value["rows"].as_array().ok_or("Missing SQL alias rows")? {
                let row: Vec<Cell> = serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
                let (key, bytes) = record(&row)?;
                records.entry(key).or_insert((bytes, 0)).1 += 1;
            }
        } else {
            for row in snapshot.data.values[&name]["rows"].as_array().ok_or("Missing SQL snapshot rows")? {
                append(serde_json::from_value(row.clone()).map_err(|e| e.to_string())?)?;
            }
        }
        schema.insert(name.clone(), columns.into_iter().filter(|column| !projected || !local_columns(&snapshot.data.owner, &name).contains(&column.as_str())).collect());
        let mut buckets = Buckets::default();
        for (key, (bytes, copies)) in records { buckets.push(&key, bytes, copies, distinct)?; }
        tables.insert(name, summarize(&buckets.finish())?);
    }
    combine(&schema, &tables)
}

#[derive(Clone)]
struct Table {
    name: String,
    columns: Vec<String>,
    keys: Vec<String>,
}
impl Table {
    /// Encodes only the declared primitive primary key, identically in initialization and triggers.
    fn key_sql(&self, qualifier: &str) -> String {
        format!("json_array({})", self.keys.iter().map(|key| format!("{qualifier}{}", sql_identifier(key))).collect::<Vec<_>>().join(","))
    }
}

/// Loads only schema metadata and orders composite primary keys by their declared position.
fn tables(tx: &mut SqliteTransaction<'_>, names: &[&str]) -> Result<Vec<Table>> {
    names.iter().map(|name| {
        let info = tx.queryRows(&format!("PRAGMA table_info({})", sql_identifier(name)), vec![]).map_err(|e| e.to_string())?;
        let mut keys = BTreeMap::new();
        let mut columns = Vec::new();
        for row in info {
            let column: String = row.get("name").map_err(|e| e.to_string())?;
            let position: i64 = row.get("pk").map_err(|e| e.to_string())?;
            if position > 0 { keys.insert(position, column.clone()); }
            columns.push(column);
        }
        Ok(Table { name: (*name).into(), columns, keys: keys.into_values().collect() })
    }).collect()
}

/// Installs transactional key tracking and builds old databases once from their current records.
fn prepare(tx: &mut SqliteTransaction<'_>, owner: &Owner, names: &[&str]) -> Result<Vec<Table>> {
    for sql in SCHEMA.split(';').filter(|sql| !sql.trim().is_empty()) { tx.execute(sql, vec![]).map_err(|e| e.to_string())?; }
    let version: i64 = tx.queryOne("PRAGMA schema_version", vec![]).map_err(|e| e.to_string())?.ok_or("Missing SQL schema version")?.get(0).map_err(|e| e.to_string())?;
    let layout = if names.iter().any(|name| chat_scopes(owner, name)) { 4 } else if names.iter().any(|name| chat_extensions(owner, name)) { 3 } else { 2 };
    let owner_json = serde_json::to_string(&(layout, owner, names)).map_err(|e| e.to_string())?;
    let current = tx.queryOne("SELECT 1 FROM _operit_state_layout WHERE schema_version=?1 AND owner=?2", vec![SqliteValue::Integer(version), text(&owner_json)]).map_err(|e| e.to_string())?.is_some();
    let tables = tables(tx, names)?;
    if current { return Ok(tables); }
    let mut previous = tx.queryRows("SELECT name,definition FROM _operit_state_tables", vec![]).map_err(|e|e.to_string())?.into_iter()
        .map(|row| Ok((row.get::<_,String>(0).map_err(|e|e.to_string())?, row.get::<_,String>(1).map_err(|e|e.to_string())?))).collect::<Result<BTreeMap<_,_>>>()?;
    for table in &tables {
        let declaration: String = tx.queryOne("SELECT sql FROM sqlite_master WHERE type='table' AND name=?1", vec![text(&table.name)])
            .map_err(|e|e.to_string())?.ok_or("Missing synchronized SQL table")?.get(0).map_err(|e|e.to_string())?;
        let index = if chat_scopes(owner, &table.name) { "sql-state-v4" } else if chat_extensions(owner, &table.name) { "sql-state-v3" } else { "sql-state-v2" };
        let definition = hash(&(index, owner, &table.columns, &table.keys, declaration))?;
        let tracked: i64 = tx.queryOne("SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name IN (?1,?2,?3)",
            ["insert", "delete", "update"].map(|suffix| text(&format!("_operit_state_{}_{suffix}", table.name))).to_vec())
            .map_err(|e|e.to_string())?.ok_or("Missing trigger count")?.get(0).map_err(|e|e.to_string())?;
        if previous.remove(&table.name).as_ref() == Some(&definition) && tracked == 3 { continue; }
        for (suffix, action, qualifiers) in [("insert", "INSERT", &["NEW."][..]), ("delete", "DELETE", &["OLD."][..]), ("update", "UPDATE", &["OLD.", "NEW."][..])] {
            let trigger = sql_identifier(&format!("_operit_state_{}_{suffix}", table.name));
            tx.execute(&format!("DROP TRIGGER IF EXISTS {trigger}"), vec![]).map_err(|e| e.to_string())?;
            let body = qualifiers.iter().map(|qualifier| {
                let mut body = format!("INSERT INTO _operit_state_dirty VALUES('{}',{}) ON CONFLICT(name,key) DO NOTHING;", table.name.replace('\'', "''"), table.key_sql(qualifier));
                if chat_scopes(owner, &table.name) { body.push_str(&scopes::content_dirty_sql(qualifier)); }
                body
            }).collect::<String>();
            tx.execute(&format!("CREATE TRIGGER {trigger} AFTER {action} ON {} BEGIN {body} END", sql_identifier(&table.name)), vec![]).map_err(|e| e.to_string())?;
        }
        refresh_table(tx, owner, table, true)?;
        tx.execute("INSERT INTO _operit_state_tables VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET definition=excluded.definition",
            vec![text(&table.name), text(&definition)]).map_err(|e|e.to_string())?;
    }
    for name in previous.keys() {
        for suffix in ["insert", "delete", "update"] {
            tx.execute(&format!("DROP TRIGGER IF EXISTS {}", sql_identifier(&format!("_operit_state_{name}_{suffix}"))), vec![]).map_err(|e|e.to_string())?;
        }
        for (table, column) in [("_operit_state_dirty", "name"), ("_operit_state_rows", "name"), ("_operit_state_nodes", "name"), ("_operit_state_roots", "name"), ("_operit_state_tables", "name")] {
            tx.execute(&format!("DELETE FROM {table} WHERE {column}=?1"), vec![text(name)]).map_err(|e|e.to_string())?;
        }
    }
    let version: i64 = tx.queryOne("PRAGMA schema_version", vec![]).map_err(|e| e.to_string())?.ok_or("Missing SQL schema version")?.get(0).map_err(|e| e.to_string())?;
    tx.execute("INSERT INTO _operit_state_layout VALUES(1,?1,?2) ON CONFLICT(id) DO UPDATE SET schema_version=excluded.schema_version,owner=excluded.owner",
        vec![SqliteValue::Integer(version), text(&owner_json)]).map_err(|e| e.to_string())?;
    Ok(tables)
}

/// Updates a row's current fingerprints and adjusts reference counts for both projections.
fn update_row(tx: &mut SqliteTransaction<'_>, owner: &Owner, table: &Table, key: &str, row: Option<&[Cell]>,
    dirty: &mut [BTreeSet<u8>; 2]) -> Result<()> {
    let previous = tx.queryOne("SELECT raw,raw_bytes,content,content_bytes FROM _operit_state_rows WHERE name=?1 AND key=?2", vec![text(&table.name), text(key)]).map_err(|e| e.to_string())?;
    let raw = row.map(record).transpose()?;
    let visible = match row {
        Some(row) if chat_scopes(owner, &table.name) => ScopeVersion::decode(&table.columns, row)?.visible(tx)?,
        _ => true,
    };
    let content = if !visible || !needs_projection(owner, &table.name) || aliases(owner, &table.name) { None }
        else { row.map(|row| project(owner, &table.name, &table.columns, row).and_then(|row| record(&row))).transpose()? };
    for (kind, next) in [&raw, &content].into_iter().enumerate() {
        let old: Option<(String, u64)> = previous.as_ref().map(|row| {
            let hash: Option<String> = row.get(kind * 2).map_err(|e| e.to_string())?;
            let bytes: Option<i64> = row.get(kind * 2 + 1).map_err(|e| e.to_string())?;
            hash.zip(bytes).map(|(hash, bytes)| u64::try_from(bytes).map(|bytes| (hash, bytes)).map_err(|e| e.to_string())).transpose()
        }).transpose()?.flatten();
        if old.as_ref() == next.as_ref() { continue; }
        for (hash, _) in old.iter().chain(next.iter()) {
            dirty[kind].insert(u8::from_str_radix(&hash[..2], 16).map_err(|e| e.to_string())?);
        }
    }
    if row.is_some() {
        let values = [raw, content].into_iter().flat_map(|value| match value {
            Some((hash, bytes)) => [text(&hash), SqliteValue::Integer(bytes as i64)], None => [SqliteValue::Null, SqliteValue::Null],
        });
        tx.execute("INSERT INTO _operit_state_rows VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(name,key) DO UPDATE SET raw=excluded.raw,raw_bytes=excluded.raw_bytes,content=excluded.content,content_bytes=excluded.content_bytes",
            [text(&table.name), text(key)].into_iter().chain(values).collect()).map_err(|e| e.to_string())?;
    } else { tx.execute("DELETE FROM _operit_state_rows WHERE name=?1 AND key=?2", vec![text(&table.name), text(key)]).map_err(|e| e.to_string())?; }
    Ok(())
}

/// Publishes a bounded group of fingerprint records without retaining business values.
fn write_records(tx: &mut SqliteTransaction<'_>, records: Vec<Vec<SqliteValue>>) -> Result<()> {
    for batch in records.chunks(128) {
        tx.execute(&format!("INSERT INTO _operit_state_rows VALUES {}", vec!["(?,?,?,?,?,?)"; batch.len()].join(",")),
            batch.iter().flatten().cloned().collect()).map_err(|e|e.to_string())?;
    }
    Ok(())
}

/// Builds all partitions in one fingerprint-ordered pass, retaining at most 256 hash states.
fn build_buckets(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str, distinct: bool, query: &str) -> Result<()> {
    let mut last = String::new();
    let mut buckets = Buckets::default();
    loop {
        let rows = tx.queryRows(query, vec![text(name), text(&last)]).map_err(|e| e.to_string())?;
        if rows.is_empty() { break; }
        for row in rows {
            let key: String = row.get(0).map_err(|e| e.to_string())?;
            let bytes = u64::try_from(row.get::<_, i64>(1).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let copies = u64::try_from(row.get::<_, i64>(2).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            buckets.push(&key, bytes, copies, distinct)?;
            last = key;
        }
    }
    for (prefix, summary) in buckets.finish() { save_bucket(tx, kind, name, prefix, Some(&summary))?; }
    publish_root(tx, kind, name)
}

/// Rehashes only the indexed partitions containing inserted, updated or removed row fingerprints.
fn refresh_buckets(tx: &mut SqliteTransaction<'_>, name: &str, dirty: &[BTreeSet<u8>; 2]) -> Result<()> {
    for (kind, prefixes) in dirty.iter().enumerate() {
        if prefixes.is_empty() { continue; }
        let (column, size) = if kind == 0 { ("raw", "raw_bytes") } else { ("content", "content_bytes") };
        for prefix in prefixes {
            let lower = format!("{prefix:02x}");
            let upper = if *prefix == 255 { "g".to_owned() } else { format!("{:02x}", prefix + 1) };
            let mut last = String::new();
            let mut buckets = Buckets::default();
            loop {
                let rows = tx.queryRows(&format!("SELECT {column},MAX({size}),count(*) FROM _operit_state_rows WHERE name=?1 AND {column}>=?2 AND {column}<?3 AND {column}>?4 GROUP BY {column} ORDER BY {column} LIMIT 256"),
                    vec![text(name), text(&lower), text(&upper), text(&last)]).map_err(|e| e.to_string())?;
                if rows.is_empty() { break; }
                for row in rows {
                    let key: String = row.get(0).map_err(|e| e.to_string())?;
                    let bytes = u64::try_from(row.get::<_, i64>(1).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                    let copies = u64::try_from(row.get::<_, i64>(2).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                    buckets.push(&key, bytes, copies, kind == 1)?;
                    last = key;
                }
            }
            let summary = buckets.finish().remove(prefix);
            save_bucket(tx, kind as i64, name, *prefix, summary.as_ref())?;
        }
        publish_root(tx, kind as i64, name)?;
    }
    Ok(())
}

/// Streams old records in primary-key pages and builds a bounded current-state index once.
fn rebuild_table(tx: &mut SqliteTransaction<'_>, owner: &Owner, table: &Table) -> Result<()> {
    tx.execute("DELETE FROM _operit_state_rows WHERE name=?1", vec![text(&table.name)]).map_err(|e|e.to_string())?;
    tx.execute("DELETE FROM _operit_state_nodes WHERE name=?1", vec![text(&table.name)]).map_err(|e|e.to_string())?;
    let keys = table.keys.iter().map(|key| sql_identifier(key)).collect::<Vec<_>>().join(",");
    let select = format!("SELECT {},{} FROM {}", table.key_sql(""), table.columns.iter().map(|column| sql_identifier(column)).collect::<Vec<_>>().join(","), sql_identifier(&table.name));
    let key_positions = table.keys.iter().map(|key| table.columns.iter().position(|column| column == key).expect("primary key column") + 1).collect::<Vec<_>>();
    let mut boundary: Option<Vec<SqliteValue>> = None;
    let mut alias_rows = Vec::new();
    loop {
        let query = match &boundary {
            Some(_) => format!("{select} WHERE ({keys}) > ({}) ORDER BY {keys} LIMIT 256", vec!["?"; table.keys.len()].join(",")),
            None => format!("{select} ORDER BY {keys} LIMIT 256"),
        };
        let mut fingerprints = Vec::new();
        let mut scope_rows = Vec::new();
        let params = boundary.take().unwrap_or_default();
        tx.visitRows(&query, params, &mut |row| {
            let key: String = row.get(0).map_err(|e|HostError::new(e.to_string()))?;
            boundary = Some(key_positions.iter().map(|index| row.values[*index].clone()).collect());
            let cells = row.values.into_iter().skip(1).map(Cell::from).collect::<Vec<_>>();
            let raw = record(&cells).map_err(HostError::new)?;
            let content = if chat_scopes(owner, &table.name) { scope_rows.push((fingerprints.len(), cells)); None }
                else if aliases(owner, &table.name) { alias_rows.push(cells); None }
                else if !needs_projection(owner, &table.name) { None }
                else { Some(project(owner, &table.name, &table.columns, &cells).and_then(|row| record(&row)).map_err(HostError::new)?) };
            fingerprints.push(vec![text(&table.name), text(&key), text(&raw.0), SqliteValue::Integer(raw.1 as i64),
                content.as_ref().map_or(SqliteValue::Null, |(hash, _)| text(hash)), content.as_ref().map_or(SqliteValue::Null, |(_, bytes)| SqliteValue::Integer(*bytes as i64))]);
            Ok(())
        }).map_err(|e|e.to_string())?;
        if fingerprints.is_empty() { break; }
        for (index, cells) in scope_rows {
            if ScopeVersion::decode(&table.columns, &cells)?.visible(tx)? {
                let (hash, bytes) = record(&project(owner, &table.name, &table.columns, &cells)?)?;
                fingerprints[index][4] = text(&hash);
                fingerprints[index][5] = SqliteValue::Integer(bytes as i64);
            }
        }
        write_records(tx, fingerprints)?;
    }
    if aliases(owner, &table.name) {
        let value = serde_json::json!({"columns":table.columns,"rows":alias_rows});
        let value = super::project_sql_alias_closure(&value, local_columns(owner, &table.name), "remote_key", "canonical_key")?;
        let mut records = Vec::new();
        for (index, row) in value["rows"].as_array().ok_or("Missing alias rows")?.iter().enumerate() {
            let row: Vec<Cell> = serde_json::from_value(row.clone()).map_err(|e|e.to_string())?;
            let (hash, bytes) = record(&row)?;
            records.push(vec![text(&table.name), text(&format!("alias:{index}")), SqliteValue::Null, SqliteValue::Null, text(&hash), SqliteValue::Integer(bytes as i64)]);
            if records.len() == 128 { write_records(tx, std::mem::take(&mut records))?; }
        }
        if !records.is_empty() { write_records(tx, records)?; }
    }
    for (kind, column, size) in [(0, "raw", "raw_bytes"), (1, "content", "content_bytes")] {
        if kind == 1 && !needs_projection(owner, &table.name) { continue; }
        let query = format!("SELECT {column},MAX({size}),count(*) FROM _operit_state_rows WHERE name=?1 AND {column}>?2 GROUP BY {column} ORDER BY {column} LIMIT 256");
        build_buckets(tx, kind, &table.name, kind == 1, &query)?;
    }
    tx.execute("DELETE FROM _operit_state_dirty WHERE name=?1", vec![text(&table.name)]).map_err(|e|e.to_string())?;
    Ok(())
}

/// Refreshes changed primary keys with indexed lookups; alias graphs retain graph-wide normalization.
fn refresh_table(tx: &mut SqliteTransaction<'_>, owner: &Owner, table: &Table, initialize: bool) -> Result<()> {
    if initialize || aliases(owner, &table.name) { return rebuild_table(tx, owner, table); }
    let mut buckets = [BTreeSet::new(), BTreeSet::new()];
    let query = format!("SELECT {} FROM {} WHERE {}", table.columns.iter().map(|column| sql_identifier(column)).collect::<Vec<_>>().join(","), sql_identifier(&table.name),
        table.keys.iter().map(|column| format!("{} IS ?", sql_identifier(column))).collect::<Vec<_>>().join(" AND "));
    loop {
        let dirty = tx.queryRows("SELECT key FROM _operit_state_dirty WHERE name=?1 ORDER BY key LIMIT 256", vec![text(&table.name)]).map_err(|e| e.to_string())?;
        if dirty.is_empty() { break; }
        let mut completed = vec![text(&table.name)];
        for dirty in dirty {
            let key: String = dirty.get(0).map_err(|e| e.to_string())?;
            let values: Vec<Value> = serde_json::from_str(&key).map_err(|e| e.to_string())?;
            let params = values.into_iter().map(|value| match value {
                Value::String(value) => Ok(SqliteValue::Text(value)), Value::Null => Ok(SqliteValue::Null),
                Value::Number(value) => value.as_i64().map(SqliteValue::Integer).ok_or("Invalid SQL state primary key"),
                _ => Err("Invalid SQL state primary key"),
            }).collect::<std::result::Result<Vec<_>, _>>()?;
            let row = tx.queryOne(&query, params).map_err(|e| e.to_string())?.map(|row| row.values.into_iter().map(Cell::from).collect::<Vec<_>>());
            update_row(tx, owner, table, &key, row.as_deref(), &mut buckets)?;
            completed.push(text(&key));
        }
        tx.execute(&format!("DELETE FROM _operit_state_dirty WHERE name=? AND key IN ({})", vec!["?"; completed.len() - 1].join(",")), completed).map_err(|e|e.to_string())?;
    }
    refresh_buckets(tx, &table.name, &buckets)
}

/// Reads current raw and business roots after refreshing only transactionally recorded changes.
pub(crate) fn current(tx: &mut SqliteTransaction<'_>, owner: &Owner, names: &[&str]) -> Result<[Summary; 2]> {
    let tables = prepare(tx, owner, names)?;
    let dirty = tx.queryRows("SELECT DISTINCT name FROM _operit_state_dirty", vec![]).map_err(|e| e.to_string())?.iter()
        .map(|row| row.get::<_, String>(0).map_err(|e| e.to_string())).collect::<Result<BTreeSet<_>>>()?;
    for table in &tables { if dirty.contains(&table.name) { refresh_table(tx, owner, table, false)?; } }
    let mut summaries = [BTreeMap::new(), BTreeMap::new()];
    let mut columns = [BTreeMap::new(), BTreeMap::new()];
    for table in tables {
        for kind in 0..2 {
            let stored_kind = if needs_projection(owner, &table.name) { kind as i64 } else { 0 };
            let summary = table_summary(tx, stored_kind, &table.name)?;
            summaries[kind].insert(table.name.clone(), summary);
            columns[kind].insert(table.name.clone(), table.columns.iter().filter(|column| kind == 0 || !local_columns(owner, &table.name).contains(&column.as_str())).cloned().collect());
        }
    }
    Ok([combine(&columns[0], &summaries[0])?, combine(&columns[1], &summaries[1])?])
}

/// Supplies owner validation with schema declarations, without reading business records.
pub(crate) fn schema(tx: &mut SqliteTransaction<'_>, names: &[&str]) -> Result<BTreeMap<String, Value>> {
    let mut result = BTreeMap::new();
    for table in tables(tx, names)? {
        let mut value = serde_json::json!({"columns":table.columns,"primaryKey":table.keys});
        if table.name == "_operit_tables" {
            let rows = tx.queryRows("SELECT name,definition FROM _operit_tables", vec![]).map_err(|e|e.to_string())?.into_iter()
                .map(|row| row.values.into_iter().map(Cell::from).collect::<Vec<_>>()).collect::<Vec<_>>();
            value["rows"] = serde_json::to_value(rows).map_err(|e|e.to_string())?;
        }
        result.insert(table.name, value);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use crate::SqliteStore::SqliteStore;

    /// Summarizes sorted fingerprints with the same multiplicity law used by live and staged SQL.
    fn record_summary(order: &[usize], distinct: bool) -> Summary {
        let mut records = BTreeMap::<String, (u64, u64)>::new();
        for index in order {
            let (key, bytes) = record(&[Cell::Integer(*index as i64)]).unwrap();
            records.entry(key).or_insert((bytes, 0)).1 += 1;
        }
        let mut buckets = Buckets::default();
        for (key, (bytes, copies)) in records { buckets.push(&key, bytes, copies, distinct).unwrap(); }
        summarize(&buckets.finish()).unwrap()
    }

    /// Partition boundaries and arrival order cannot change the logical multiset summary.
    #[test]
    fn partitions_are_canonical_and_preserve_multiplicity() {
        let order = (0..600).collect::<Vec<_>>();
        assert_eq!(record_summary(&order, false), record_summary(&order.iter().rev().copied().collect::<Vec<_>>(), false));
        assert_eq!(record_summary(&[7, 7], true), record_summary(&[7], true));
        assert_ne!(record_summary(&[7, 7], false), record_summary(&[7], false));
    }

    struct Fixture {
        root: std::path::PathBuf,
        host: Arc<NativeRuntimeStorageHost>,
        store: SqliteStore,
        owner: Owner,
    }
    impl Fixture {
        /// Creates real Host-backed SQLite records with all supported cell types.
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("operit-sql-state-{}", uuid::Uuid::new_v4()));
            let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspace")));
            let store = SqliteStore::openWithHost(host.clone(), "runtime/records.sqlite").unwrap();
            store.executeBatch("CREATE TABLE records(id TEXT PRIMARY KEY NOT NULL,value TEXT UNIQUE,amount REAL,body BLOB)").unwrap();
            store.transaction(|tx| {
                for index in 0..600 {
                    tx.execute("INSERT INTO records VALUES(?1,?2,?3,?4)", vec![text(&index.to_string()), text(&format!("value-{index}")), SqliteValue::Real(0.25), SqliteValue::Blob(vec![0, 127, 255])])?;
                }
                Ok(())
            }).unwrap();
            let owner = Owner { backend: super::super::Backend::Sql, path: "runtime/records.sqlite".into(), format: 1, layout: 1 };
            Self { root, host, store, owner }
        }

        /// Reads the maintained state through the production transaction boundary.
        fn summary(&self) -> [Summary; 2] {
            self.store.transaction(|tx| current(tx, &self.owner, &["records"]).map_err(error)).unwrap()
        }

        /// Independently reconstructs the transferable snapshot and verifies both state definitions.
        fn verify(&self) {
            let actual = self.summary();
            let sql = self.store.transaction(|tx| super::super::sql_snapshot::SqlSnapshot::capture(self.host.clone(), tx, &["records"])).unwrap();
            let mut data = super::super::Data::empty(self.owner.clone());
            data.sql = Some(sql);
            let source = Snapshot { node: "device".into(), data, covered: BTreeSet::new(), generation: 0, damage: None };
            assert_eq!(actual[0], snapshot(&source, false).unwrap());
            assert_eq!(actual[1], snapshot(&source, true).unwrap());
            let encoded = serde_json::to_vec(&source.data).unwrap();
            let values: Value = serde_json::from_slice(&encoded).unwrap();
            assert_eq!(actual[0].bytes, serde_json::to_vec(&values["values"]).unwrap().len() as u64);
        }
    }
    impl Drop for Fixture {
        /// Releases only this fixture's unique temporary profile when process handles permit it.
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
    }

    /// Direct SQL writes, primary-key changes, deletes and rollback preserve the exact current state.
    #[test]
    fn sql_tracking_refreshes_only_changed_records_and_reopens() {
        let f = Fixture::new();
        let initial = f.summary();
        let partitions: i64 = f.store.queryOne("SELECT count(*) FROM _operit_state_nodes",vec![]).unwrap().unwrap().get(0).unwrap();
        assert!(partitions <= 256, "summary storage is bounded independently of row count");
        f.store.executeBatch("CREATE TABLE observed_state_writes(key TEXT);
            CREATE TRIGGER observe_state_update AFTER UPDATE ON _operit_state_rows BEGIN INSERT INTO observed_state_writes VALUES(new.key); END;").unwrap();
        // Install the fixture's instrumentation before measuring incremental work.
        f.verify();
        f.store.execute("DELETE FROM observed_state_writes", vec![]).unwrap();
        f.store.execute("UPDATE records SET value='changed' WHERE id='17'", vec![]).unwrap();
        f.verify();
        let changed: i64 = f.store.queryOne("SELECT count(*) FROM observed_state_writes", vec![]).unwrap().unwrap().get(0).unwrap();
        assert_eq!(changed, 1);
        assert_ne!(f.summary(), initial);
        let before: i64 = f.store.queryOne("SELECT total_changes()", vec![]).unwrap().unwrap().get(0).unwrap();
        f.summary();
        let after: i64 = f.store.queryOne("SELECT total_changes()", vec![]).unwrap().unwrap().get(0).unwrap();
        assert_eq!(before, after, "unchanged state performs no index writes");
        let committed = f.summary();
        let result: std::result::Result<(), SqliteStoreError> = f.store.transaction(|tx| {
            tx.execute("UPDATE records SET id='moved',value='rolled back' WHERE id='17'", vec![])?;
            current(tx, &f.owner, &["records"]).map_err(error)?;
            Err(error("rollback"))
        });
        assert!(result.is_err());
        assert_eq!(f.summary(), committed);
        f.store.execute("UPDATE records SET id='moved' WHERE id='17'", vec![]).unwrap();
        f.store.execute("DELETE FROM records WHERE id='18'", vec![]).unwrap();
        f.verify();
        f.store.execute("INSERT OR REPLACE INTO records VALUES('replacement','value-19',1.0,NULL)", vec![]).unwrap();
        f.verify();
        let reopened = SqliteStore::openWithHost(Arc::new(NativeRuntimeStorageHost::new(f.root.join("runtime"), f.root.join("workspace"))), "runtime/records.sqlite").unwrap();
        assert_eq!(reopened.transaction(|tx| current(tx, &f.owner, &["records"]).map_err(error)).unwrap(), f.summary());
        f.store.execute("ALTER TABLE records ADD COLUMN extra INTEGER", vec![]).unwrap();
        f.verify();
    }

    /// Projected duplicates retain their logical record until the final physical row is removed.
    #[test]
    fn projected_partition_preserves_duplicate_reference_counts() {
        let mut f = Fixture::new();
        f.owner.path = operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into();
        f.store.executeBatch("CREATE TABLE messages(messageId TEXT PRIMARY KEY,value TEXT);
            INSERT INTO messages VALUES('a','same'),('b','same')").unwrap();
        let read = || f.store.transaction(|tx| current(tx,&f.owner,&["messages"]).map_err(error)).unwrap();
        let initial = read();
        assert_eq!(initial[0].rows,2);
        assert_eq!(initial[1].rows,1);
        f.store.execute("DELETE FROM messages WHERE messageId='a'",vec![]).unwrap();
        let remaining = read();
        assert_ne!(remaining[0],initial[0]);
        assert_eq!(remaining[1],initial[1]);
        f.store.execute("DELETE FROM messages WHERE messageId='b'",vec![]).unwrap();
        assert_eq!(read()[1].rows,0);
    }
}
