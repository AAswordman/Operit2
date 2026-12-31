//! Incremental logical SQL state. Triggers retain changed keys; indexed SHA-256 partitions retain the current logical state.
use std::{collections::{BTreeMap, BTreeSet}, sync::Arc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use crate::sync::SqlChatSyncStore::scopes;
use crate::Transaction::Revision;
use crate::PluginExtensions::{decodePluginExtensions, encodePluginExtensions};
use crate::SqliteStore::{SqliteRowGet, SqliteStoreError, SqliteTransaction};
use operit_host_api::{HostError, RuntimeSqliteConnection, SqliteValue};
use super::{Cell, Owner, Result, Snapshot, sql_identifier};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS _operit_state_layout(id INTEGER PRIMARY KEY CHECK(id=1),schema_version INTEGER NOT NULL,owner TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _operit_state_tables(name TEXT PRIMARY KEY,definition TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _operit_state_dirty(name TEXT NOT NULL,key TEXT NOT NULL,PRIMARY KEY(name,key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS _operit_state_dirty_buckets(name TEXT NOT NULL,kind INTEGER NOT NULL,prefix INTEGER NOT NULL,
    PRIMARY KEY(name,kind,prefix)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS _operit_state_rows(name TEXT NOT NULL,key TEXT NOT NULL,raw TEXT,raw_bytes INTEGER,content TEXT,content_bytes INTEGER,PRIMARY KEY(name,key)) WITHOUT ROWID;";

const SUMMARY_SCHEMA: &str = "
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
fn publish_root(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str, buckets: &BTreeMap<u8, Summary>) -> Result<()> {
    tx.execute("INSERT INTO _operit_state_roots VALUES(?1,?2,?3) ON CONFLICT(kind,name) DO UPDATE SET root=excluded.root",
        vec![SqliteValue::Integer(kind), text(name), text(&serde_json::to_string(&summarize(buckets)?).map_err(|e| e.to_string())?)])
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
fn stage_scopes(tx: &mut SqliteTransaction<'_>, source: &mut dyn RuntimeSqliteConnection, columns: &[String]) -> Result<()> {
    tx.execute("CREATE TABLE sync_sql_versions(kind TEXT NOT NULL,chatId TEXT NOT NULL,timestamp INTEGER NOT NULL,variantIndex INTEGER NOT NULL,createdAt INTEGER NOT NULL,origin TEXT NOT NULL,sequence INTEGER NOT NULL,PRIMARY KEY(kind,chatId,timestamp,variantIndex)) WITHOUT ROWID", vec![]).map_err(|e| e.to_string())?;
    let mut last = String::new();
    loop {
        let rows = source.query("SELECT value FROM rows WHERE name='sync_sql_versions' AND value>?1 ORDER BY value LIMIT 256", vec![text(&last)]).map_err(|e| e.to_string())?;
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
            return canonical_extensions(cell).map(Cell::Text);
        }
        Ok(cell.clone())
    }).collect()
}

/// Normalizes a plugin extension cell using the persisted extension format.
fn canonical_extensions(cell: &Cell) -> Result<String> {
    let Cell::Text(json) = cell else { return Err("Expected pluginExtensions text".into()); };
    decodePluginExtensions(json).and_then(|values| encodePluginExtensions(&values)).map_err(|error| error.to_string())
}

type Fingerprint = (String, u64);

/// Hashes one current row and measures its exact canonical typed representation.
fn record(row: &[Cell]) -> Result<Fingerprint> {
    super::serialized_digest(&row)
}

#[derive(Clone, Copy)]
enum ProjectedColumn { Shared, Local, Extensions }

/// Share one serialized cell between the raw and projected row fingerprints.
#[derive(Default)]
struct RowEncoder(Vec<u8>);

impl RowEncoder {
    /// Encode shared cells once and exclude local columns from the business digest.
    fn encode(&mut self, row: &[Cell], projection: Option<&[ProjectedColumn]>) -> Result<(Fingerprint, Option<Fingerprint>)> {
        let Some(columns) = projection else { return Ok((record(row)?, None)); };
        if row.len() != columns.len() { return Err("SQL content projection has an invalid row width".into()); }
        let mut raw = (Sha256::new().chain_update(b"["), 1u64);
        let mut content = raw.clone();
        let append = |(hash, size): &mut (Sha256, u64), bytes: &[u8]| {
            if *size > 1 { hash.update(b","); *size += 1; }
            hash.update(bytes);
            *size += bytes.len() as u64;
        };
        for (cell, column) in row.iter().zip(columns) {
            self.0.clear();
            serde_json::to_writer(&mut self.0, cell).map_err(|e| e.to_string())?;
            append(&mut raw, &self.0);
            if matches!(column, ProjectedColumn::Local) { continue; }
            if matches!(column, ProjectedColumn::Extensions) && !matches!(cell, Cell::Text(json) if json == "{}") {
                self.0.clear();
                serde_json::to_writer(&mut self.0, &Cell::Text(canonical_extensions(cell)?)).map_err(|e| e.to_string())?;
            }
            append(&mut content, &self.0);
        }
        let finish = |(hash, size): (Sha256, u64)| (format!("{:x}", hash.chain_update(b"]").finalize()), size + 1);
        Ok((finish(raw), Some(finish(content))))
    }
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
pub(super) fn staged(sql: &super::sql_snapshot::SqlSnapshot, owner: &Owner, projected: bool) -> Result<Arc<super::sql_snapshot::StateIndex>> {
    let projection = if !projected {
        0
    } else if owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH {
        1
    } else {
        2
    };
    let slot = &sql.indexes[projection];
    if let Some(index) = slot.load_full() { return Ok(index); }
    let mut source = sql.open_rows()?;
    // Index the immutable carrier in a separate, exclusively owned database.
    let (_index, mut writer) = super::sql_snapshot::SqlSnapshot::staging(sql.storage.clone())?;
    let index = SqliteTransaction::run(writer.as_mut(), |tx| {
        for statement in SUMMARY_SCHEMA.split(';').filter(|sql| !sql.trim().is_empty()) { tx.execute(statement, vec![])?; }
        tx.execute("CREATE TABLE IF NOT EXISTS _operit_state_snapshot(kind INTEGER NOT NULL,name TEXT NOT NULL,hash TEXT NOT NULL,bytes INTEGER NOT NULL,copies INTEGER NOT NULL,PRIMARY KEY(kind,name,hash)) WITHOUT ROWID", vec![])?;
        if projected {
            for (name, columns) in &sql.columns {
                if chat_scopes(owner, name) { stage_scopes(tx, source.as_mut(), columns).map_err(error)?; }
            }
        }
        let mut schema = BTreeMap::new();
        let mut summaries = BTreeMap::new();
        let mut raw_partitions = BTreeMap::new();
        for (name, columns) in &sql.columns {
            if projected && columns.is_empty() { return Err(error(format!("Missing synchronized SQL table: {name}"))); }
            let local = local_columns(owner, name);
            let kind = i64::from(projected && needs_projection(owner, name));
            if kind == 1 && aliases(owner, name) {
                // Alias meaning depends on the complete equivalence graph, independently of payload size.
                let mut rows = Vec::new();
                source.visitRows("SELECT value,copies FROM rows WHERE name=?1", vec![text(name)], &mut |row| {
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
                    source.visitRows("SELECT value,copies FROM rows WHERE name=?1 AND value>?2 ORDER BY value LIMIT 256", vec![text(name), text(&boundary)], &mut |row| {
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
            let summary = table_summary(tx, kind, name).map_err(error)?;
            summaries.insert(name.clone(), summary);
            if !projected {
                let hashes = partitions(tx, kind, name).map_err(error)?.into_iter()
                    .map(|(id, summary)| (id, summary.hash)).collect();
                raw_partitions.insert(name.clone(), hashes);
            }
            schema.insert(name.clone(), columns.iter().filter(|column| !projected || !local.contains(&column.as_str())).cloned().collect());
        }
        Ok(Arc::new(super::sql_snapshot::StateIndex {
            summary: combine(&schema, &summaries).map_err(error)?,
            partitions: raw_partitions,
        }))
    }).map_err(|error| error.to_string())?;
    slot.store(Some(index.clone()));
    Ok(index)
}

/// Computes the same deterministic summary for a transferred snapshot without changing its immutable encoding.
pub(crate) fn snapshot(snapshot: &Snapshot, projected: bool) -> Result<Summary> {
    if let Some(sql) = &snapshot.data.sql { return staged(sql, &snapshot.data.owner, projected).map(|index| index.summary.clone()); }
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
pub(super) struct Table {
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

/// Removes per-key tracking so the next state read rebuilds from committed rows after a full replacement.
pub(super) fn invalidate_table(tx: &mut SqliteTransaction<'_>, name: &str) -> Result<()> {
    for suffix in ["insert", "delete", "update"] {
        let trigger = sql_identifier(&format!("_operit_state_{name}_{suffix}"));
        tx.execute(&format!("DROP TRIGGER IF EXISTS main.{trigger}"), vec![]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Supply rows in destination column order from either a snapshot or a live decoder.
pub(super) type ReadTable<'a> = dyn FnMut(&str, &[String], &mut dyn FnMut(Vec<Cell>) -> Result<()>) -> Result<()> + 'a;

/// Installs transactional key tracking and builds old databases once from their current records.
pub(super) fn prepare(tx: &mut SqliteTransaction<'_>, owner: &Owner, names: &[&str], mut install: Option<&mut ReadTable<'_>>) -> Result<Vec<Table>> {
    for sql in [SCHEMA, SUMMARY_SCHEMA].into_iter().flat_map(|schema| schema.split(';')).filter(|sql| !sql.trim().is_empty()) {
        tx.execute(sql, vec![]).map_err(|e| e.to_string())?;
    }
    let version: i64 = tx.queryOne("PRAGMA schema_version", vec![]).map_err(|e| e.to_string())?.ok_or("Missing SQL schema version")?.get(0).map_err(|e| e.to_string())?;
    let owner_json = serde_json::to_string(&(5, owner, names)).map_err(|e| e.to_string())?;
    let current = tx.queryOne("SELECT 1 FROM _operit_state_layout WHERE schema_version=?1 AND owner=?2", vec![SqliteValue::Integer(version), text(&owner_json)]).map_err(|e| e.to_string())?.is_some();
    let mut tables = tables(tx, names)?;
    // The wire uses name order. Deferred foreign keys allow children before parents.
    if install.is_some() { tables.sort_by(|a, b| a.name.cmp(&b.name)); }
    if current && install.is_none() { return Ok(tables); }
    // A full replacement removes all tracking triggers. Let SQLite build the hash indexes
    // in sorted order once instead of updating random leaves on every inserted record.
    if tx.queryOne("SELECT 1 FROM sqlite_master WHERE type='trigger' AND name GLOB '_operit_state_*_insert' LIMIT 1", vec![])
        .map_err(|e| e.to_string())?.is_none() {
        for index in ["_operit_state_rows_raw_size", "_operit_state_rows_content_size"] {
            tx.execute(&format!("DROP INDEX IF EXISTS {index}"), vec![]).map_err(|e| e.to_string())?;
        }
    }
    let mut rebuilt = Vec::new();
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
        if previous.remove(&table.name).as_ref() == Some(&definition) && tracked == 3 && install.is_none() { continue; }
        tx.execute("DELETE FROM _operit_state_dirty_buckets WHERE name=?1", vec![text(&table.name)]).map_err(|e| e.to_string())?;
        // Bootstrap live chat databases from keys only. The same triggers track edits
        // while successive transactions build the row fingerprints.
        if install.is_none() && owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH {
            for index in ["_operit_state_rows", "_operit_state_nodes", "_operit_state_dirty"] {
                tx.execute(&format!("DELETE FROM {index} WHERE name=?1"), vec![text(&table.name)]).map_err(|e| e.to_string())?;
            }
            for kind in 0..=i64::from(needs_projection(owner, &table.name)) {
                publish_root(tx, kind, &table.name, &BTreeMap::new())?;
            }
            tx.execute(&format!("INSERT INTO _operit_state_dirty SELECT ?1,{} FROM {}",
                table.key_sql(""), sql_identifier(&table.name)), vec![text(&table.name)]).map_err(|e| e.to_string())?;
        } else {
            rebuild_records(tx, owner, table, install.as_deref_mut())?;
            rebuilt.push(table);
        }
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
        tx.execute("INSERT INTO _operit_state_tables VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET definition=excluded.definition",
            vec![text(&table.name), text(&definition)]).map_err(|e|e.to_string())?;
    }
    for name in previous.keys() {
        invalidate_table(tx, name)?;
        for (table, column) in [("_operit_state_dirty", "name"), ("_operit_state_dirty_buckets", "name"), ("_operit_state_rows", "name"), ("_operit_state_nodes", "name"), ("_operit_state_roots", "name"), ("_operit_state_tables", "name")] {
            tx.execute(&format!("DELETE FROM {table} WHERE {column}=?1"), vec![text(name)]).map_err(|e|e.to_string())?;
        }
    }
    // Cover the grouped scans and omit rows that have no fingerprint for the projection.
    for sql in [
        "DROP INDEX IF EXISTS _operit_state_rows_raw",
        "DROP INDEX IF EXISTS _operit_state_rows_content",
        "CREATE INDEX IF NOT EXISTS _operit_state_rows_raw_size ON _operit_state_rows(name,raw,raw_bytes) WHERE raw IS NOT NULL",
        "CREATE INDEX IF NOT EXISTS _operit_state_rows_content_size ON _operit_state_rows(name,content,content_bytes) WHERE content IS NOT NULL",
    ] {
        tx.execute(sql, vec![]).map_err(|e| e.to_string())?;
    }
    for table in rebuilt { publish_table(tx, owner, table)?; }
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
        let values = [raw, content].into_iter().flat_map(fingerprint_values);
        tx.execute("INSERT INTO _operit_state_rows VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(name,key) DO UPDATE SET raw=excluded.raw,raw_bytes=excluded.raw_bytes,content=excluded.content,content_bytes=excluded.content_bytes",
            [text(&table.name), text(key)].into_iter().chain(values).collect()).map_err(|e| e.to_string())?;
    } else { tx.execute("DELETE FROM _operit_state_rows WHERE name=?1 AND key=?2", vec![text(&table.name), text(key)]).map_err(|e| e.to_string())?; }
    Ok(())
}

const RECORD_BATCH: usize = 192;
type IndexedRow = [SqliteValue; 5];

/// Reuse a prepared insert for each fingerprint in the enclosing rebuild transaction.
fn write_records(tx: &mut SqliteTransaction<'_>, name: &str, records: &mut Vec<IndexedRow>) -> Result<()> {
    for record in records.drain(..) {
        tx.execute("INSERT INTO _operit_state_rows VALUES(?1,?2,?3,?4,?5,?6)",
            std::iter::once(text(name)).chain(record).collect()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Binds an optional fingerprint and its exact byte count.
fn fingerprint_values(value: Option<Fingerprint>) -> [SqliteValue; 2] {
    match value {
        Some((hash, bytes)) => [SqliteValue::Text(hash), SqliteValue::Integer(bytes as i64)],
        None => [SqliteValue::Null, SqliteValue::Null],
    }
}

/// Packs one primary key and both fingerprints into the batch.
fn indexed_row(key: String, raw: Option<Fingerprint>, content: Option<Fingerprint>) -> IndexedRow {
    let [raw, raw_bytes] = fingerprint_values(raw);
    let [content, content_bytes] = fingerprint_values(content);
    [SqliteValue::Text(key), raw, raw_bytes, content, content_bytes]
}

/// Builds all partitions in one fingerprint-ordered pass, retaining at most 256 hash states.
fn build_buckets(tx: &mut SqliteTransaction<'_>, kind: i64, name: &str, distinct: bool, query: &str) -> Result<()> {
    let mut last = String::new();
    let mut buckets = Buckets::default();
    loop {
        let rows = tx.queryRows(query, vec![text(name), SqliteValue::Text(std::mem::take(&mut last))]).map_err(|e| e.to_string())?;
        if rows.is_empty() { break; }
        for row in rows {
            let mut values = row.values.into_iter();
            let (Some(SqliteValue::Text(key)), Some(SqliteValue::Integer(bytes)), Some(SqliteValue::Integer(copies))) =
                (values.next(), values.next(), values.next()) else { return Err("Invalid SQL state fingerprint row".into()); };
            let bytes = u64::try_from(bytes).map_err(|e| e.to_string())?;
            let copies = u64::try_from(copies).map_err(|e| e.to_string())?;
            buckets.push(&key, bytes, copies, distinct)?;
            last = key;
        }
    }
    let buckets = buckets.finish();
    let nodes = buckets.iter().collect::<Vec<_>>();
    for batch in nodes.chunks(128) {
        let mut params = Vec::with_capacity(batch.len() * 4);
        for (prefix, summary) in batch {
            params.extend([SqliteValue::Integer(kind), text(name), text(&format!("{prefix:02x}")),
                text(&serde_json::to_string(summary).map_err(|e| e.to_string())?)]);
        }
        tx.execute(&format!("INSERT INTO _operit_state_nodes VALUES {} ON CONFLICT(kind,name,id) DO UPDATE SET value=excluded.value",
            vec!["(?,?,?,?)"; batch.len()].join(",")), params).map_err(|e| e.to_string())?;
    }
    publish_root(tx, kind, name, &buckets)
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
        if tx.queryOne("SELECT 1 FROM _operit_state_dirty_buckets WHERE name=?1 AND kind=?2 LIMIT 1",
            vec![text(name), SqliteValue::Integer(kind as i64)]).map_err(|e| e.to_string())?.is_some() { continue; }
        let all_buckets = partitions(tx, kind as i64, name)?;
        publish_root(tx, kind as i64, name, &all_buckets)?;
    }
    Ok(())
}

/// Streams old records in primary-key pages and builds a bounded current-state index once.
fn rebuild_records(tx: &mut SqliteTransaction<'_>, owner: &Owner, table: &Table, install: Option<&mut ReadTable<'_>>) -> Result<()> {
    tx.execute("DELETE FROM _operit_state_rows WHERE name=?1", vec![text(&table.name)]).map_err(|e|e.to_string())?;
    tx.execute("DELETE FROM _operit_state_nodes WHERE name=?1", vec![text(&table.name)]).map_err(|e|e.to_string())?;
    let keys = table.keys.iter().map(|key| sql_identifier(key)).collect::<Vec<_>>().join(",");
    let select = format!("SELECT {},{} FROM {}", table.key_sql(""), table.columns.iter().map(|column| sql_identifier(column)).collect::<Vec<_>>().join(","), sql_identifier(&table.name));
    let key_positions = table.keys.iter().map(|key| table.columns.iter().position(|column| column == key).expect("primary key column") + 1).collect::<Vec<_>>();
    let first = format!("{select} ORDER BY {keys} LIMIT {RECORD_BATCH}");
    let next = format!("{select} WHERE ({keys}) > ({}) ORDER BY {keys} LIMIT {RECORD_BATCH}", vec!["?"; table.keys.len()].join(","));
    let name = &table.name;
    let alias = aliases(owner, name);
    let scope = chat_scopes(owner, name);
    let projected = needs_projection(owner, name);
    let projection = (projected && !alias).then(|| {
        let local = local_columns(owner, name);
        let extensions = chat_extensions(owner, name);
        table.columns.iter().map(|column| {
            if local.contains(&column.as_str()) { ProjectedColumn::Local }
            else if extensions && column == "pluginExtensions" { ProjectedColumn::Extensions }
            else { ProjectedColumn::Shared }
        }).collect::<Vec<_>>()
    });
    let mut encoder = RowEncoder::default();
    let mut cells = Vec::with_capacity(table.columns.len());
    let mut records = Vec::with_capacity(RECORD_BATCH);
    let mut boundary = None;
    let mut alias_rows = Vec::new();
    // Read the new chat row while its page is hot, before any index insert changes
    // last_insert_rowid(). Plain INSERT avoids SQLite's per-statement RETURNING journal.
    if let Some(read) = install {
        let insert = super::sql_snapshot::insert_sql(name, &table.columns);
        let inserted = format!("{select} WHERE rowid=last_insert_rowid()");
        read(name, &table.columns, &mut |row| {
            if row.len() != table.columns.len() { return Err("SQL snapshot schema mismatch".into()); }
            let params = row.into_iter().map(SqliteValue::from).collect();
            if tx.execute(&insert, params).map_err(|e| e.to_string())? != 1 { return Err("Missing inserted SQL row".into()); }
            if scope { return Ok(()); } // Visibility depends on the complete clock table.
            let row = tx.queryOne(&inserted, vec![]).map_err(|e| e.to_string())?.ok_or("Missing inserted SQL row")?;
            let key = row.get(0).map_err(|e| e.to_string())?;
            cells.extend(row.values.into_iter().skip(1).map(Cell::from));
            let (raw, content) = encoder.encode(&cells, projection.as_deref())?;
            cells.clear();
            records.push(indexed_row(key, Some(raw), content));
            if records.len() == RECORD_BATCH { write_records(tx, name, &mut records)?; }
            Ok(())
        })?;
        if !scope { return write_records(tx, name, &mut records); }
    }
    loop {
        let (query, params) = match boundary.take() {
            Some(params) => (&next, params),
            None => (&first, Vec::new()),
        };
        let mut scope_rows = Vec::new();
        let mut seen = 0;
        tx.visitRows(query, params, &mut |row| {
            seen += 1;
            if seen == RECORD_BATCH {
                boundary = Some(key_positions.iter().map(|index| row.values[*index].clone()).collect());
            }
            let mut values = row.values.into_iter();
            let Some(SqliteValue::Text(key)) = values.next() else { return Err(HostError::new("Expected SQL state key text")); };
            let values = values.map(Cell::from);
            if scope {
                scope_rows.push((key, values.collect::<Vec<_>>()));
            } else if alias {
                let row = values.collect::<Vec<_>>();
                let (raw, _) = encoder.encode(&row, None).map_err(HostError::new)?;
                records.push(indexed_row(key, Some(raw), None));
                alias_rows.push(row);
            } else {
                cells.extend(values);
                let (raw, content) = encoder.encode(&cells, projection.as_deref()).map_err(HostError::new)?;
                cells.clear();
                records.push(indexed_row(key, Some(raw), content));
            }
            Ok(())
        }).map_err(|e| e.to_string())?;
        for (key, cells) in scope_rows {
            let visible = ScopeVersion::decode(&table.columns, &cells)?.visible(tx)?;
            let (raw, content) = encoder.encode(&cells, if visible { projection.as_deref() } else { None })?;
            records.push(indexed_row(key, Some(raw), content));
        }
        write_records(tx, name, &mut records)?;
        if seen < RECORD_BATCH { break; }
    }
    if alias {
        let value = serde_json::json!({"columns":table.columns,"rows":alias_rows});
        let value = super::project_sql_alias_closure(&value, local_columns(owner, name), "remote_key", "canonical_key")?;
        for (index, row) in value["rows"].as_array().ok_or("Missing alias rows")?.iter().enumerate() {
            let row: Vec<Cell> = serde_json::from_value(row.clone()).map_err(|e|e.to_string())?;
            let (hash, _) = encoder.encode(&row, None)?;
            records.push(indexed_row(format!("alias:{index}"), None, Some(hash)));
            if records.len() == RECORD_BATCH { write_records(tx, name, &mut records)?; }
        }
        write_records(tx, name, &mut records)?;
    }
    Ok(())
}

/// Publish both roots from the finished covering indexes in the same transaction as the rows.
fn publish_table(tx: &mut SqliteTransaction<'_>, owner: &Owner, table: &Table) -> Result<()> {
    let name = &table.name;
    let projected = needs_projection(owner, name);
    for (kind, column, size) in [(0, "raw", "raw_bytes"), (1, "content", "content_bytes")] {
        if kind == 1 && !projected { continue; }
        // These pages read only fingerprints from the covering indexes.
        let query = format!("SELECT {column},MAX({size}),count(*) FROM _operit_state_rows WHERE name=?1 AND {column}>?2 GROUP BY {column} ORDER BY {column} LIMIT 1024");
        build_buckets(tx, kind, name, kind == 1, &query)?;
    }
    tx.execute("DELETE FROM _operit_state_dirty WHERE name=?1", vec![text(&table.name)]).map_err(|e|e.to_string())?;
    Ok(())
}

/// Refreshes changed primary keys with indexed lookups; alias graphs retain graph-wide normalization.
fn refresh_table(tx: &mut SqliteTransaction<'_>, owner: &Owner, table: &Table, keys: &[String]) -> Result<()> {
    if aliases(owner, &table.name) {
        rebuild_records(tx, owner, table, None)?;
        return publish_table(tx, owner, table);
    }
    let mut buckets = [BTreeSet::new(), BTreeSet::new()];
    let query = format!("SELECT {} FROM {} WHERE {}", table.columns.iter().map(|column| sql_identifier(column)).collect::<Vec<_>>().join(","), sql_identifier(&table.name),
        table.keys.iter().map(|column| format!("{} IS ?", sql_identifier(column))).collect::<Vec<_>>().join(" AND "));
    let mut completed = vec![text(&table.name)];
    for key in keys {
        let values: Vec<Value> = serde_json::from_str(key).map_err(|e| e.to_string())?;
        let params = values.into_iter().map(|value| match value {
            Value::String(value) => Ok(SqliteValue::Text(value)), Value::Null => Ok(SqliteValue::Null),
            Value::Number(value) => value.as_i64().map(SqliteValue::Integer).ok_or("Invalid SQL state primary key"),
            _ => Err("Invalid SQL state primary key"),
        }).collect::<std::result::Result<Vec<_>, _>>()?;
        let row = tx.queryOne(&query, params).map_err(|e| e.to_string())?.map(|row| row.values.into_iter().map(Cell::from).collect::<Vec<_>>());
        update_row(tx, owner, table, key, row.as_deref(), &mut buckets)?;
        completed.push(text(key));
    }
    tx.execute(&format!("DELETE FROM _operit_state_dirty WHERE name=? AND key IN ({})", vec!["?"; completed.len() - 1].join(",")), completed).map_err(|e|e.to_string())?;
    // Persist invalidations with the row changes. An interrupted refresh can never
    // lose a bucket, and a large edit rehashes each affected partition only once.
    for (kind, prefixes) in buckets.iter().enumerate() {
        if prefixes.is_empty() { continue; }
        let params = prefixes.iter().map(|prefix| SqliteValue::Integer(*prefix as i64));
        tx.execute(&format!("INSERT OR IGNORE INTO _operit_state_dirty_buckets VALUES {}",
            vec!["(?1,?2,?)"; prefixes.len()].join(",")),
            [text(&table.name), SqliteValue::Integer(kind as i64)].into_iter().chain(params).collect()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Advance one batch of tracked keys or partitions. Only a clean index can supply a manifest.
fn refresh_step(tx: &mut SqliteTransaction<'_>, owner: &Owner, tables: &[Table]) -> Result<bool> {
    let mut keys = BTreeMap::<String, Vec<String>>::new();
    for row in tx.queryRows("SELECT name,key FROM _operit_state_dirty ORDER BY name,key LIMIT 128", vec![]).map_err(|e| e.to_string())? {
        let name: String = row.get(0).map_err(|e| e.to_string())?;
        keys.entry(name).or_default().push(row.get(1).map_err(|e| e.to_string())?);
    }
    for (name, batch) in keys {
        let table = tables.iter().find(|table| table.name == name).ok_or("Unknown dirty SQL table")?;
        refresh_table(tx, owner, table, &batch)?;
    }
    if tx.queryOne("SELECT 1 FROM _operit_state_dirty LIMIT 1", vec![]).map_err(|e| e.to_string())?.is_some() {
        return Ok(false);
    }
    let rows = tx.queryRows("SELECT name,kind,prefix FROM _operit_state_dirty_buckets ORDER BY name,kind,prefix LIMIT 16",
        vec![]).map_err(|e| e.to_string())?;
    if rows.is_empty() { return Ok(true); }
    let mut dirty = BTreeMap::<String, [BTreeSet<u8>; 2]>::new();
    for row in rows {
        let name: String = row.get(0).map_err(|e| e.to_string())?;
        let kind: i64 = row.get(1).map_err(|e| e.to_string())?;
        let prefix: i64 = row.get(2).map_err(|e| e.to_string())?;
        dirty.entry(name).or_default().get_mut(kind as usize).ok_or("Invalid SQL projection")?
            .insert(u8::try_from(prefix).map_err(|e| e.to_string())?);
    }
    tx.execute("DELETE FROM _operit_state_dirty_buckets WHERE (name,kind,prefix) IN
        (SELECT name,kind,prefix FROM _operit_state_dirty_buckets ORDER BY name,kind,prefix LIMIT 16)", vec![]).map_err(|e| e.to_string())?;
    for (name, buckets) in dirty { refresh_buckets(tx, &name, &buckets)?; }
    Ok(tx.queryOne("SELECT 1 FROM _operit_state_dirty_buckets LIMIT 1", vec![]).map_err(|e| e.to_string())?.is_none())
}

/// Preserve only the first image of each key changed after a chat correction.
/// A new key records absence, so later edits cannot leak into the sealed snapshot.
pub(super) fn freeze(tx: &mut SqliteTransaction<'_>, names: &[&str]) -> Result<()> {
    for table in tables(tx, names)? {
        let live = sql_identifier(&table.name);
        let saved = sql_identifier(&format!("_operit_frozen_{}", table.name));
        let columns = table.columns.iter().map(|c| sql_identifier(c)).collect::<Vec<_>>();
        let old = table.key_sql("OLD.");
        let new = table.key_sql("NEW.");
        // Untyped columns preserve SQLite storage classes, including blobs and real values.
        tx.execute(&format!("CREATE TABLE {saved}(_key TEXT PRIMARY KEY,_present INTEGER,{}) WITHOUT ROWID",
            columns.join(",")), vec![]).map_err(|e| e.to_string())?;
        let save = format!("INSERT INTO {saved} SELECT {old},1,OLD.{} WHERE NOT EXISTS
            (SELECT 1 FROM {saved} WHERE _key={old});", columns.join(",OLD."));
        let absent = format!("INSERT INTO {saved}(_key,_present) SELECT {new},0 WHERE NOT EXISTS
            (SELECT 1 FROM {saved} WHERE _key={new});");
        for (action, body) in [("DELETE", save.clone()), ("INSERT", absent.clone()), ("UPDATE", format!("{save}{absent}"))] {
            let trigger = sql_identifier(&format!("_operit_frozen_{}_{action}", table.name));
            tx.execute(&format!("CREATE TRIGGER {trigger} AFTER {action} ON {live} BEGIN {body} END"), vec![])
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Release the old row images atomically with the replacement baseline.
pub(super) fn thaw(tx: &mut SqliteTransaction<'_>, names: &[&str]) -> std::result::Result<(), SqliteStoreError> {
    for name in names {
        for action in ["INSERT", "UPDATE", "DELETE"] {
            let trigger = sql_identifier(&format!("_operit_frozen_{name}_{action}"));
            tx.execute(&format!("DROP TRIGGER IF EXISTS {trigger}"), vec![])?;
        }
        let saved = sql_identifier(&format!("_operit_frozen_{name}"));
        tx.execute(&format!("DROP TABLE IF EXISTS {saved}"), vec![])?;
    }
    Ok(())
}

/// Read unchanged live keys and the pre-edit images of changed keys only at export.
pub(super) fn frozen_queries(tx: &mut SqliteTransaction<'_>, names: &[&str]) -> Result<BTreeMap<String, String>> {
    Ok(tables(tx, names)?.into_iter().map(|table| {
        let live = sql_identifier(&table.name);
        let saved = sql_identifier(&format!("_operit_frozen_{}", table.name));
        let key = table.key_sql("live.");
        let columns = table.columns.iter().map(|c| sql_identifier(c)).collect::<Vec<_>>().join(",");
        let query = format!("SELECT {columns} FROM {live} AS live WHERE NOT EXISTS
            (SELECT 1 FROM {saved} WHERE _key={key}) UNION ALL SELECT {columns} FROM {saved} WHERE _present=1");
        (table.name, query)
    }).collect())
}

/// Read only the raw partition summaries already maintained by the live state index.
pub(super) fn indexed_partitions(tx: &mut SqliteTransaction<'_>, names: &[&str]) -> Result<super::sql_snapshot::Partitions> {
    names.iter().map(|name| {
        let hashes = partitions(tx, 0, name)?.into_iter().map(|(id, summary)| (id, summary.hash)).collect();
        Ok((name.to_string(), hashes))
    }).collect()
}

/// Restrict lookups to the indexed hash ranges absent from the common set.
fn changed_keys(tx: &mut SqliteTransaction<'_>, table: &Table, reuse: &super::sql_snapshot::Reuse) -> Result<BTreeMap<String, String>> {
    let name = &table.name;
    let mut keys = BTreeMap::new();
    for prefix in partitions(tx, 0, name)?.into_keys() {
        if reuse.shared.get(name).is_some_and(|ids| ids.contains(&prefix)) { continue; }
        let lower = format!("{prefix:02x}");
        let upper = format!("{lower}g");
        tx.visitRows("SELECT raw,key FROM _operit_state_rows WHERE name=?1 AND raw>=?2 AND raw<?3",
            vec![text(name), text(&lower), text(&upper)], &mut |row| {
                keys.insert(row.valueAt(0)?.asString()?, row.valueAt(1)?.asString()?);
                Ok(())
            }).map_err(|e| e.to_string())?;
    }
    Ok(keys)
}

impl Table {
    /// Match the exact typed primary key encoded by the tracking triggers.
    fn key_predicate(&self) -> String {
        self.keys.iter().enumerate().map(|(i, key)| {
            format!("{} IS json_extract(?1,'$[{i}]')", sql_identifier(key))
        }).collect::<Vec<_>>().join(" AND ")
    }
}

/// Export just the rows whose raw partitions differ, preserving canonical wire order.
pub(super) fn capture_delta(tx: &mut SqliteTransaction<'_>, names: &[&str], reuse: &super::sql_snapshot::Reuse,
    delta: &mut super::sql_snapshot::SqlSnapshot, stage: &mut SqliteTransaction<'_>) -> Result<()> {
    for table in tables(tx, names)? {
        let select = format!("SELECT * FROM {} WHERE {}", sql_identifier(&table.name), table.key_predicate());
        for key in changed_keys(tx, &table, reuse)?.into_values() {
            let row = tx.queryOne(&select, vec![text(&key)]).map_err(|e| e.to_string())?.ok_or("Missing indexed chat row")?;
            let cells = row.values.into_iter().map(Cell::from).collect::<Vec<_>>();
            super::sql_snapshot::SqlSnapshot::insert(stage, &table.name, &cells).map_err(|error| error.to_string())?;
        }
        delta.columns.insert(table.name, table.columns);
    }
    Ok(())
}

/// Keep identical rows even inside a changed partition. Chat parents must survive updates
/// because deleting them would cascade to unchanged messages and parts.
pub(super) fn patch_chat(tx: &mut SqliteTransaction<'_>, names: &[&str], reuse: &super::sql_snapshot::Reuse,
    delta: &super::sql_snapshot::SqlSnapshot) -> Result<()> {
    if delta.columns.len() != names.len() { return Err("Unexpected chat correction tables".into()); }
    let mut reader = Some(delta.open_rows()?);
    for table in tables(tx, names)? {
        let name = &table.name;
        if delta.columns.get(name) != Some(&table.columns) { return Err("Chat correction schema differs".into()); }
        let mut obsolete = changed_keys(tx, &table, reuse)?;
        let mut incoming = BTreeSet::new();
        let connection = reader.as_deref_mut().ok_or("Missing chat correction row reader")?;
        super::sql_snapshot::SqlSnapshot::visit_encoded_from(connection, name, |value, copies| {
            let hash = format!("{:x}", Sha256::digest(value.as_bytes()));
            if copies != 1 || !incoming.insert(hash) { return Err(HostError::new("Duplicate chat correction row")); }
            Ok(())
        }).map_err(|e| e.to_string())?;
        obsolete.retain(|hash, _| !incoming.remove(hash));
        let delete = format!("DELETE FROM {} WHERE {}", sql_identifier(name), table.key_predicate());
        let mut insert = super::sql_snapshot::insert_sql(name, &table.columns);
        if name == "chats" {
            let updates = table.columns.iter().filter(|column| !table.keys.contains(column)).map(|column| {
                let field = sql_identifier(column);
                format!("{field}=excluded.{field}")
            }).collect::<Vec<_>>();
            insert.push_str(&format!(" ON CONFLICT(id) DO UPDATE SET {}", updates.join(",")));
        } else {
            // Remove obsolete unique keys before inserting a reordered sequence.
            for key in obsolete.values() { tx.execute(&delete, vec![text(key)]).map_err(|e| e.to_string())?; }
        }
        delta.visit_from(&mut reader, name, &mut |row| {
            if !incoming.remove(&record(&row)?.0) { return Ok(()); }
            tx.execute(&insert, row.into_iter().map(SqliteValue::from).collect()).map_err(|e| e.to_string())?;
            Ok(())
        })?;
        if name == "chats" {
            for key in obsolete.values() {
                // An upsert marks its key dirty. Only absent parents are actually deleted.
                tx.execute(&format!("{delete} AND NOT EXISTS (SELECT 1 FROM _operit_state_dirty WHERE name='chats' AND key=?1)"),
                    vec![text(key)]).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

/// Reads current raw and business roots after refreshing only transactionally recorded changes.
pub(crate) fn current(tx: &mut SqliteTransaction<'_>, owner: &Owner, names: &[&str]) -> Result<[Summary; 2]> {
    let tables = prepare(tx, owner, names, None)?;
    while !refresh_step(tx, owner, &tables)? {}
    summaries(tx, owner, tables)
}

/// Release the owner connection between batches. The final read shares the metadata transaction.
pub(crate) fn manifest_step(tx: &mut SqliteTransaction<'_>, owner: &Owner, names: &[&str]) -> Result<Option<[Summary; 2]>> {
    let tables = prepare(tx, owner, names, None)?;
    if !refresh_step(tx, owner, &tables)? { return Ok(None); }
    summaries(tx, owner, tables).map(Some)
}

/// Combine the roots after the last pending partition has been published.
fn summaries(tx: &mut SqliteTransaction<'_>, owner: &Owner, tables: Vec<Table>) -> Result<[Summary; 2]> {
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

    /// Checks streamed raw and projected fingerprints against the existing typed JSON encoding.
    #[test]
    fn shared_row_encoding_matches_existing_typed_json() {
        let owner = Owner { backend: super::super::Backend::Sql, path: operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into(), format: 1, layout: 1 };
        let columns = ["messageId", "body", "pluginExtensions", "amount", "blob", "optional"].map(str::to_owned);
        use ProjectedColumn::{Extensions, Local, Shared};
        let projection = [Local, Shared, Extensions, Shared, Shared, Shared];
        let mut encoder = RowEncoder::default();
        let mut row = [Cell::Integer(-42), Cell::Text("雪\n\"\\\u{0000}".repeat(4096)), Cell::Text("{}".into()),
            Cell::Real((-0.0f64).to_bits()), Cell::Blob(vec![0, 127, 255]), Cell::Null];
        for extensions in ["{}", r#"{ "plugin": {"z":1,"a":"雪"} }"#] {
            row[2] = Cell::Text(extensions.into());
            let raw = record(&row).unwrap();
            let content = record(&project(&owner, "messages", &columns, &row).unwrap()).unwrap();
            assert_eq!(encoder.encode(&row, Some(&projection)).unwrap(), (raw.clone(), Some(content)));
            assert_eq!(encoder.encode(&row, None).unwrap(), (raw, None));
        }
    }

    struct Fixture {
        root: std::path::PathBuf,
        host: Arc<NativeRuntimeStorageHost>,
        store: SqliteStore,
        owner: Owner,
    }
    impl Fixture {
        /// Creates real Host-backed SQLite records with all supported cell types.
        async fn new() -> Self {
            let root = std::env::temp_dir().join(format!("operit-sql-state-{}", uuid::Uuid::new_v4()));
            let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspace")));
            let store = SqliteStore::openWithHost(host.clone(), "runtime/records.sqlite").unwrap();
            store.executeBatch("CREATE TABLE records(id TEXT PRIMARY KEY NOT NULL,value TEXT UNIQUE,amount REAL,body BLOB)").await.unwrap();
            store.transaction(|tx| {
                for index in 0..600 {
                    tx.execute("INSERT INTO records VALUES(?1,?2,?3,?4)", vec![text(&index.to_string()), text(&format!("value-{index}")), SqliteValue::Real(0.25), SqliteValue::Blob(vec![0, 127, 255])])?;
                }
                Ok(())
            }).await.unwrap();
            let owner = Owner { backend: super::super::Backend::Sql, path: "runtime/records.sqlite".into(), format: 1, layout: 1 };
            Self { root, host, store, owner }
        }

        /// Reads the maintained state through the production transaction boundary.
        async fn summary(&self) -> [Summary; 2] {
            self.store.transaction(|tx| current(tx, &self.owner, &["records"]).map_err(error)).await.unwrap()
        }

        /// Independently reconstructs the transferable snapshot and verifies both state definitions.
        async fn verify(&self) {
            let actual = self.summary().await;
            let sql = self.store.transaction(|tx| super::super::sql_snapshot::SqlSnapshot::capture(self.host.clone(), tx, &["records"])).await.unwrap();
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
    #[tokio::test]
    async fn sql_tracking_refreshes_only_changed_records_and_reopens() {
        let f = Fixture::new().await;
        let initial = f.summary().await;
        let partitions: i64 = f.store.queryOne("SELECT count(*) FROM _operit_state_nodes",vec![]).await.unwrap().unwrap().get(0).unwrap();
        assert!(partitions <= 256, "summary storage is bounded independently of row count");
        f.store.executeBatch("CREATE TABLE observed_state_writes(key TEXT);
            CREATE TRIGGER observe_state_update AFTER UPDATE ON _operit_state_rows BEGIN INSERT INTO observed_state_writes VALUES(new.key); END;").await.unwrap();
        // Install the fixture's instrumentation before measuring incremental work.
        f.verify().await;
        f.store.execute("DELETE FROM observed_state_writes", vec![]).await.unwrap();
        f.store.execute("UPDATE records SET value='changed' WHERE id='17'", vec![]).await.unwrap();
        f.verify().await;
        let changed: i64 = f.store.queryOne("SELECT count(*) FROM observed_state_writes", vec![]).await.unwrap().unwrap().get(0).unwrap();
        assert_eq!(changed, 1);
        assert_ne!(f.summary().await, initial);
        let before: i64 = f.store.queryOne("SELECT total_changes()", vec![]).await.unwrap().unwrap().get(0).unwrap();
        f.summary().await;
        let after: i64 = f.store.queryOne("SELECT total_changes()", vec![]).await.unwrap().unwrap().get(0).unwrap();
        assert_eq!(before, after, "unchanged state performs no index writes");
        let committed = f.summary().await;
        let result: std::result::Result<(), SqliteStoreError> = f.store.transaction(|tx| {
            tx.execute("UPDATE records SET id='moved',value='rolled back' WHERE id='17'", vec![])?;
            current(tx, &f.owner, &["records"]).map_err(error)?;
            Err(error("rollback"))
        }).await;
        assert!(result.is_err());
        assert_eq!(f.summary().await, committed);
        f.store.execute("UPDATE records SET id='moved' WHERE id='17'", vec![]).await.unwrap();
        f.store.execute("DELETE FROM records WHERE id='18'", vec![]).await.unwrap();
        f.verify().await;
        f.store.execute("INSERT OR REPLACE INTO records VALUES('replacement','value-19',1.0,NULL)", vec![]).await.unwrap();
        f.verify().await;
        let reopened = SqliteStore::openWithHost(Arc::new(NativeRuntimeStorageHost::new(f.root.join("runtime"), f.root.join("workspace"))), "runtime/records.sqlite").unwrap();
        assert_eq!(reopened.transaction(|tx| current(tx, &f.owner, &["records"]).map_err(error)).await.unwrap(), f.summary().await);
        f.store.execute("ALTER TABLE records ADD COLUMN extra INTEGER", vec![]).await.unwrap();
        f.verify().await;
    }

    /// Projected duplicates retain their logical record until the final physical row is removed.
    #[tokio::test]
    async fn projected_partition_preserves_duplicate_reference_counts() {
        let mut f = Fixture::new().await;
        f.owner.path = operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into();
        f.store.executeBatch("CREATE TABLE messages(messageId TEXT PRIMARY KEY,value TEXT);
            INSERT INTO messages VALUES('a','same'),('b','same')").await.unwrap();
        let read = async || f.store.transaction(|tx| current(tx,&f.owner,&["messages"]).map_err(error)).await.unwrap();
        let initial = read().await;
        assert_eq!(initial[0].rows,2);
        assert_eq!(initial[1].rows,1);
        f.store.execute("DELETE FROM messages WHERE messageId='a'",vec![]).await.unwrap();
        let remaining = read().await;
        assert_ne!(remaining[0],initial[0]);
        assert_eq!(remaining[1],initial[1]);
        f.store.execute("DELETE FROM messages WHERE messageId='b'",vec![]).await.unwrap();
        assert_eq!(read().await[1].rows,0);
    }
}
