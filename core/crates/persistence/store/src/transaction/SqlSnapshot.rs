//! Disk-backed logical SQL snapshots with bounded row and I/O buffers.
use std::{borrow::Borrow, cell::RefCell, collections::BTreeMap, sync::Arc};
use arc_swap::ArcSwapOption;
use operit_util::in_flight::{Claim, InFlight};
use operit_host_api::{HostError, HostResult, RuntimeSqliteConnection, RuntimeStorageHost, SqliteValue};
#[cfg(test)]
use operit_host_api::RuntimeSqliteHost;
use serde::{Serialize, Serializer, ser::{SerializeMap, SerializeSeq}};
use serde_json::Value;
use sha2::{Digest, Sha256};
use crate::{SqliteStore::{SqliteStore, SqliteTransaction, SqliteStoreError, SqliteRowGet}, RuntimeFileSyncStore::{RuntimeFileSyncStore, TransactionBlobs}};
use crate::RuntimeStorageHost::storageOperation;
use super::{Cell, Data, Result, compaction::Initialization, sql_identifier};

fn fail(error: impl std::fmt::Display) -> SqliteStoreError { SqliteStoreError::Message(error.to_string()) }
fn host_error(error: impl std::fmt::Display) -> HostError { HostError::new(error.to_string()) }
const INSERT_ROW: &str = "INSERT INTO rows(name,value) VALUES(?1,?2)
    ON CONFLICT(name,value) DO UPDATE SET copies=copies+1";
#[cfg(test)]
struct StagingHost(Arc<dyn RuntimeStorageHost>);
#[cfg(test)]
impl RuntimeSqliteHost for StagingHost {
    fn runtimeStorage(&self) -> Option<Arc<dyn RuntimeStorageHost>> { Some(self.0.clone()) }
    fn openSqliteDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> { self.0.openTransactionDatabase(path) }
}

pub(super) const MAX_ROW_BYTES: usize = 8 * 1024 * 1024;

/// Retains one encoded row within the synchronization decoder budget.
struct RowBuffer(Vec<u8>);
impl std::io::Write for RowBuffer {
    /// Rejects oversized JSON before extending the row buffer.
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_ROW_BYTES.saturating_sub(self.0.len()) {
            return Err(std::io::Error::other("SQL record exceeds the bounded synchronization decoder budget"));
        }
        std::io::Write::write(&mut self.0, bytes)
    }
    /// Row bytes are already retained in memory.
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

/// Stream typed cells through the canonical serializer without allocating a second row.
pub(super) fn encode_row(values: Vec<SqliteValue>) -> std::io::Result<String> {
    let mut row = RowBuffer(Vec::with_capacity(256));
    serde_json::Serializer::new(&mut row).collect_seq(values.into_iter().map(Cell::from))?;
    String::from_utf8(row.0).map_err(std::io::Error::other)
}

/// Read the positional column order shared by snapshot capture, block encoding and installation.
pub(super) fn column_names(tx: &mut SqliteTransaction<'_>, name: &str) -> std::result::Result<Vec<String>, SqliteStoreError> {
    tx.queryRows(&format!("PRAGMA table_info({})", sql_identifier(name)), vec![])?
        .iter().map(|row| row.get("name")).collect()
}

/// Raw partition hashes from the same staged rows that produced the CAS token.
pub type Partitions = BTreeMap<String, BTreeMap<u8, String>>;

/// Only identical raw partitions are reusable: local IDs and replay columns matter here.
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct Reuse {
    pub(super) shared: BTreeMap<String, std::collections::BTreeSet<u8>>,
    pub(super) root: String,
}

impl super::Snapshot {
    /// Reads the bounded raw index without exposing row identities or values.
    pub fn sql_partitions(&self) -> Result<Partitions> {
        let sql = self.data.sql.as_ref().ok_or("Missing SQL snapshot")?;
        Ok(super::sql_state::staged(sql, &self.data.owner, false)?.partitions.clone())
    }

    /// Keeps the complete schema and only the rows the other replica cannot supply.
    pub fn retain_changed_partitions(&mut self, peer: &Partitions) -> Result<Reuse> {
        let source = self.data.sql.as_ref().ok_or("Missing SQL snapshot")?;
        let index = super::sql_state::staged(source, &self.data.owner, false)?;
        let reuse = Reuse::between(index.partitions.clone(), peer, index.summary.hash.clone());
        let (mut delta, mut writer) = SqlSnapshot::new(source.storage.clone())?;
        delta.columns = source.columns.clone();
        reuse.copy_rows(source, writer.as_mut(), false)?;
        drop(writer);
        self.data.sql = Some(Arc::new(delta));
        Ok(reuse)
    }
}

impl Reuse {
    /// Compare raw partitions without fetching any corresponding business rows.
    pub(super) fn between(local: Partitions, peer: &Partitions, root: String) -> Self {
        let shared = local.into_iter().map(|(name, buckets)| {
            let common = buckets.into_iter().filter_map(|(id, hash)| {
                (peer.get(&name)?.get(&id) == Some(&hash)).then_some(id)
            }).collect();
            (name, common)
        }).collect();
        Self { shared, root }
    }

    /// Copies canonical encoded rows directly between private stages, retaining multiplicity.
    fn copy_rows(&self, from: &SqlSnapshot, to: &mut dyn RuntimeSqliteConnection, shared: bool) -> Result<()> {
        use sha2::{Digest, Sha256};
        let mut source = from.open_rows()?;
        SqliteTransaction::run(to, |tx| {
            Ok(source.visitRows("SELECT name,value,copies FROM rows", vec![], &mut |row| {
                let name = row.valueAt(0)?.asString()?;
                let value = row.valueAt(1)?.asString()?;
                let matched = self.shared.get(&name).is_some_and(|ids| ids.contains(&Sha256::digest(value.as_bytes())[0]));
                if matched == shared {
                    tx.execute("INSERT INTO rows(name,value,copies) VALUES(?1,?2,?3)", vec![
                        SqliteValue::Text(name), SqliteValue::Text(value), row.valueAt(2)?.clone(),
                    ]).map_err(host_error)?;
                }
                Ok(())
            })?)
        }).map_err(|e| e.to_string())
    }

    /// Reconstructs the complete authority before ranking, sealing or touching live tables.
    pub(crate) fn complete(self, source: &mut super::Snapshot, current: &super::Snapshot) -> Result<()> {
        let local = current.data.sql.as_ref().ok_or("Missing SQL repair base")?;
        // The exporting peer seals the same correction without rebuilding its own rows.
        if super::sql_state::snapshot(current, false)?.hash == self.root {
            source.data.sql = Some(local.clone());
            return Ok(());
        }
        let delta = source.data.sql.as_mut().and_then(Arc::get_mut).ok_or("Expected private SQL correction stage")?;
        delta.indexes = Default::default();
        {
            let mut writer = delta.open_rows()?;
            self.copy_rows(local, writer.as_mut(), true)?;
        }
        if super::sql_state::snapshot(source, false)?.hash != self.root {
            return Err("SQL correction differs from the exported raw state".into());
        }
        Ok(())
    }
}

/// The rows array of a verified initializer stays in its immutable transfer file.
struct TableRange {
    offset: u64,
    length: u64,
    digest: [u8; 32],
}

/// A sealed carrier can reuse its bounded summaries across serialization and CAS checks.
#[derive(Debug)]
pub(super) struct StateIndex {
    pub summary: super::sql_state::Summary,
    pub partitions: Partitions,
}

static ACTIVE_SNAPSHOTS: std::sync::LazyLock<InFlight> = std::sync::LazyLock::new(InFlight::default);

/// Private SQL scratch files have no resume data. Each live owner claims its UUID before creation.
pub fn cleanup_staging(host: &dyn RuntimeStorageHost) -> HostResult<()> {
    prune_staging(host, operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH)
}

/// A cleanup claim excludes both active snapshots and concurrent sweeps of the same file.
pub(super) fn prune_staging(host: &dyn RuntimeStorageHost, root: &str) -> HostResult<()> {
    let directory = format!("{root}/staging");
    for entry in host.list(&directory)? {
        let Some((parent, name)) = entry.path.rsplit_once('/') else { continue };
        let Some(id) = name.strip_suffix(".sqlite") else { continue };
        if entry.isDirectory || parent != directory || id.len() != 36 || uuid::Uuid::parse_str(id).is_err() { continue; }
        let Ok(_claim) = ACTIVE_SNAPSHOTS.claim(&entry.path) else { continue };
        host.delete(&entry.path, false)?;
    }
    Ok(())
}

/// Owns the backing file and bounded indexes for a staged SQL snapshot.
pub struct SqlSnapshot {
    staging_claim: Option<Claim<'static>>,
    pub(super) indexes: [ArcSwapOption<StateIndex>; 3],
    ranges: BTreeMap<String, TableRange>,
    metadata: Option<String>,
    pub(crate) storage: Arc<dyn RuntimeStorageHost>,
    path: String,
    pub(crate) columns: BTreeMap<String, Vec<String>>,
}
impl std::fmt::Debug for SqlSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("SqlSnapshot").field("path", &self.path).finish() }
}
impl Drop for SqlSnapshot {
    fn drop(&mut self) {
        // Only the private staging database is owned by this snapshot.
        if self.staging_claim.is_some() {
            let _ = self.storage.delete(&self.path, false);
        }
    }
}
/// Build the insert from local schema names only.
pub(super) fn insert_sql(name: &str, columns: &[String]) -> String {
    let fields = columns.iter().map(|v| sql_identifier(v)).collect::<Vec<_>>().join(",");
    let params = vec!["?"; columns.len()].join(",");
    format!("INSERT INTO {}({fields}) VALUES ({params})", sql_identifier(name))
}

impl SqlSnapshot {
    /// Creates a private database and returns its exclusive writer to the caller.
    pub(crate) fn staging(storage: Arc<dyn RuntimeStorageHost>) -> Result<(Self, Box<dyn RuntimeSqliteConnection>)> {
        let path = format!("runtime/sync/staging/{}.sqlite", uuid::Uuid::new_v4());
        let claim = ACTIVE_SNAPSHOTS.claim(&path).map_err(|_| "SQL staging path already in use")?;
        let snapshot = Self { staging_claim: Some(claim), indexes: Default::default(), storage, path, columns: BTreeMap::new(), ranges: BTreeMap::new(), metadata: None };
        let mut writer = snapshot.open_rows()?;
        // Canonical rows are B-tree keys. Larger private pages keep most rows off overflow pages
        // during staging, identity verification and installation, with the same 2 MiB cache.
        writer.executeBatch("PRAGMA page_size=32768; PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-2048; PRAGMA mmap_size=268435456; PRAGMA temp_store=FILE;")
            .map_err(|error| error.to_string())?;
        Ok((snapshot, writer))
    }

    /// Opens a caller-owned connection to a private snapshot database.
    pub(super) fn open_rows(&self) -> Result<Box<dyn RuntimeSqliteConnection>> {
        if self.staging_claim.is_none() { return Err("SQL snapshot rows are in the verified transfer file".into()); }
        self.storage.openTransactionDatabase(&self.path).map_err(|error| error.to_string())
    }

    /// Creates the typed row carrier used by bounded snapshot readers and writers.
    pub(super) fn new(storage: Arc<dyn RuntimeStorageHost>) -> Result<(Self, Box<dyn RuntimeSqliteConnection>)> {
        let (snapshot, mut writer) = Self::staging(storage)?;
        // Store the row in canonical sort order without copying its payload into a second B-tree.
        // Raw snapshots preserve multiplicity; the content projection is already defined as distinct.
        writer.executeBatch("CREATE TABLE rows(name TEXT NOT NULL,value TEXT NOT NULL,copies INTEGER NOT NULL DEFAULT 1,
                PRIMARY KEY(name,value)) WITHOUT ROWID;").map_err(|error| error.to_string())?;
        Ok((snapshot, writer))
    }

    /// Stages typed legacy rows in a single private transaction.
    pub(crate) fn from_values(storage: Arc<dyn RuntimeStorageHost>, values: &BTreeMap<String, Value>) -> Result<Arc<Self>> {
        let (mut snapshot, mut writer) = Self::new(storage)?;
        SqliteTransaction::run(writer.as_mut(), |tx| {
            for (name, table) in values {
                let columns = serde::Deserialize::deserialize(&table["columns"]).map_err(fail)?;
                for row in table["rows"].as_array().ok_or_else(|| fail("Missing SQL snapshot rows"))? {
                    let row: Vec<Cell> = serde::Deserialize::deserialize(row).map_err(fail)?;
                    Self::insert(tx, name, &row)?;
                }
                snapshot.columns.insert(name.clone(), columns);
            }
            Ok(())
        }).map_err(|error| error.to_string())?;
        Ok(Arc::new(snapshot))
    }
    pub(crate) fn capture(storage: Arc<dyn RuntimeStorageHost>, tx: &mut SqliteTransaction<'_>, tables: &[&str]) -> std::result::Result<Arc<Self>,SqliteStoreError> {
        Self::capture_from(storage, tx, tables, |name, columns| {
            let fields = columns.iter().map(|v| sql_identifier(v)).collect::<Vec<_>>().join(",");
            format!("SELECT {fields} FROM {}", sql_identifier(name))
        })
    }

    /// Share canonical row encoding between the live database and a frozen correction.
    pub(super) fn capture_from(storage: Arc<dyn RuntimeStorageHost>, tx: &mut SqliteTransaction<'_>, tables: &[&str],
        select: impl Fn(&str, &[String]) -> String,
    ) -> std::result::Result<Arc<Self>, SqliteStoreError> {
        let (mut snapshot, mut writer) = Self::new(storage).map_err(fail)?;
        for name in tables {
            snapshot.columns.insert((*name).into(), column_names(tx, name)?);
        }
        SqliteTransaction::run(writer.as_mut(), |stage| {
            for (name,columns) in &snapshot.columns {
                if columns.is_empty() { continue; }
                let mut batch = Vec::new();
                let mut bytes = 0;
                let mut flush = |rows: &mut Vec<SqliteValue>| {
                    Self::insert_staged_batch(name, rows, |sql, params| stage.execute(sql, params))
                };
                tx.visitRows(&select(name, columns), vec![], &mut |row| {
                    let value = encode_row(row.values).map_err(host_error)?;
                    if !batch.is_empty() && (batch.len() == 64 || bytes + value.len() > 256 * 1024) {
                        flush(&mut batch).map_err(host_error)?;
                        bytes = 0;
                    }
                    bytes += value.len();
                    batch.push(SqliteValue::Text(value));
                    Ok(())
                })?;
                flush(&mut batch)?;
            }
            Ok(())
        })?;
        Ok(Arc::new(snapshot))
    }
    /// Checks the private staged table without materializing its rows.
    pub(crate) fn has_rows(&self) -> Result<bool> {
        self.open_rows()?.query("SELECT 1 FROM rows LIMIT 1", vec![])
            .map(|rows| !rows.is_empty()).map_err(|error| error.to_string())
    }
    /// Migrates a private typed SQL view while retaining the verified original bytes unchanged.
    pub(crate) fn migrate(&self, tables: &[&str], migrate: impl FnOnce(&mut SqliteTransaction<'_>) -> std::result::Result<(), SqliteStoreError>) -> Result<Arc<Self>> {
        let (_stage, mut writer) = Self::staging(self.storage.clone())?;
        writer.executeBatch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;").map_err(|error| error.to_string())?;
        SqliteTransaction::run(writer.as_mut(), |tx| {
            for (name, columns) in &self.columns {
                tx.execute(&format!("CREATE TABLE {}({})", sql_identifier(name),
                    columns.iter().map(|column| sql_identifier(column)).collect::<Vec<_>>().join(",")), vec![])?;
            }
            let names = self.columns.keys().cloned().collect::<Vec<_>>();
            self.install(tx, &names, None)?;
            migrate(tx)?;
            Self::capture(self.storage.clone(), tx, tables)
        }).map_err(|error| error.to_string())
    }
    /// Inserts a canonical typed row into the private writer, preserving duplicates.
    pub(super) fn insert(tx: &mut SqliteTransaction<'_>, name: &str, cells: &[Cell]) -> std::result::Result<(), SqliteStoreError> {
        tx.execute(INSERT_ROW, vec![SqliteValue::Text(name.into()), SqliteValue::Text(serde_json::to_string(cells).map_err(fail)?)])?;
        Ok(())
    }
    /// Inserts a bounded group of encoded rows with the same duplicate accounting as a single insert.
    fn insert_staged_batch(name: &str, rows: &mut Vec<SqliteValue>,
        execute: impl FnOnce(&str, Vec<SqliteValue>) -> std::result::Result<usize, SqliteStoreError>,
    ) -> std::result::Result<(), SqliteStoreError> {
        if rows.is_empty() { return Ok(()); }
        let values = vec!["(?1,?)"; rows.len()].join(",");
        rows.insert(0, SqliteValue::Text(name.into()));
        execute(&format!("INSERT INTO rows(name,value) VALUES {values}
            ON CONFLICT(name,value) DO UPDATE SET copies=copies+1"), std::mem::take(rows))?;
        Ok(())
    }

    /// Streams encoded rows through the connection owned by this operation.
    pub(super) fn visit_encoded_from(reader: &mut dyn RuntimeSqliteConnection, name: &str,
        mut visit: impl FnMut(&str, i64) -> HostResult<()>,
    ) -> std::result::Result<(), SqliteStoreError> {
        let sql = "SELECT value,copies FROM rows WHERE name=?1 ORDER BY value";
        Ok(reader.visitRows(sql,vec![SqliteValue::Text(name.into())],&mut |row| {
            let SqliteValue::Text(value) = row.valueAt(0)? else {
                return Err(HostError::new("Expected encoded SQL row text"));
            };
            visit(value, row.valueAt(1)?.asI64()?)
        })?)
    }

    /// Decodes each distinct staged row once and delivers its original multiplicity.
    pub(crate) fn visit(&self, name: &str, visitor: &mut dyn FnMut(Vec<Cell>) -> Result<()>) -> Result<()> {
        let mut reader = self.reader()?;
        self.visit_from(&mut reader, name, visitor)
    }

    /// Opens the private row carrier once; verified transfer ranges read directly from the file.
    fn reader(&self) -> Result<Option<Box<dyn RuntimeSqliteConnection>>> {
        self.staging_claim.is_some().then(|| self.open_rows()).transpose()
    }

    /// Reads typed rows from the selected carrier using the operation's existing connection.
    pub(super) fn visit_from(&self, reader: &mut Option<Box<dyn RuntimeSqliteConnection>>, name: &str,
        visitor: &mut dyn FnMut(Vec<Cell>) -> Result<()>,
    ) -> Result<()> {
        let width = self.columns.get(name).ok_or("Missing SQL table")?.len();
        let mut visitor = |row: Vec<Cell>| {
            if row.len() != width { return Err("SQL snapshot schema mismatch".into()); }
            visitor(row)
        };
        if let Some(range) = self.ranges.get(name) {
            let reader = crate::LegacyTransactionImport::JournalReader::new(
                self.storage.as_ref(), &self.path, range.offset, range.length);
            let mut input = StagedInput::new(reader, range.length);
            input.digest = Some(Sha256::new());
            input.records(MAX_ROW_BYTES, |row, _| visitor(row))?;
            if input.offset != range.length || input.finish_digest() != range.digest {
                return Err("SQL initialization rows changed during installation".into());
            }
            return Ok(());
        }
        let reader = reader.as_deref_mut().ok_or("Missing SQL snapshot row reader")?;
        Self::visit_encoded_from(reader, name, |value, copies| {
            if copies <= 0 { return Ok(()); }
            let row: Vec<Cell> = serde_json::from_str(value).map_err(host_error)?;
            for _ in 1..copies { visitor(row.clone()).map_err(host_error)?; }
            visitor(row).map_err(host_error)
        }).map_err(|error| error.to_string())
    }
    /// Bind only the declared snapshot columns in the exact destination order.
    fn visit_table(&self, reader: &mut Option<Box<dyn RuntimeSqliteConnection>>, name: &str, columns: &[String], visitor: &mut dyn FnMut(Vec<Cell>) -> Result<()>) -> Result<()> {
        if self.columns.get(name).map(Vec::as_slice) != Some(columns) { return Err("SQL snapshot schema mismatch".into()); }
        self.visit_from(reader, name, visitor)
    }

    /// Install chat rows and their state index together before replaying local edits.
    pub(crate) fn install(&self, tx: &mut SqliteTransaction<'_>, names: &[String], owner: Option<&super::Owner>) -> std::result::Result<(),SqliteStoreError> {
        if names.len() != self.columns.len() { return Err(fail("Unexpected SQL snapshot tables")); }
        let mut reader = self.reader().map_err(fail)?;
        tx.execute("PRAGMA defer_foreign_keys=ON",vec![])?;
        for name in names { super::sql_state::invalidate_table(tx, name).map_err(fail)?; }
        for name in names.iter().rev() { tx.execute(&format!("DELETE FROM {}",sql_identifier(name)),vec![])?; }
        if let Some(owner) = owner.filter(|o| o.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH) {
            let tables = names.iter().map(String::as_str).collect::<Vec<_>>();
            return super::sql_state::prepare(tx, owner, &tables, Some(&mut |name, columns, visit| {
                self.visit_table(&mut reader, name, columns, visit)
            })).map(|_| ()).map_err(fail);
        }
        for name in names {
            let expected = column_names(tx, name)?;
            let insert = insert_sql(name, &expected);
            self.visit_table(&mut reader, name, &expected, &mut |row| {
                tx.execute(&insert, row.into_iter().map(SqliteValue::from).collect()).map_err(|e|e.to_string())?;
                Ok(())
            }).map_err(fail)?;
        }
        Ok(())
    }
    /// Materialize only schema declarations or a caller-requested small table.
    pub(crate) fn table(&self, name: &str) -> Result<Value> {
        let columns = self.columns.get(name).ok_or("Missing SQL table")?;
        let mut rows = Vec::new();
        self.visit(name,&mut |row| { rows.push(serde_json::to_value(row).map_err(|e|e.to_string())?); Ok(()) })?;
        Ok(serde_json::json!({"columns":columns,"rows":rows}))
    }
    pub(crate) fn values(&self) -> Values<'_> { Values { snapshot:self, columns:&self.columns } }
    pub(crate) fn files(&self) -> RuntimeFileSyncStore { RuntimeFileSyncStore::new(self.storage.clone(),"runtime/sync") }
}

pub(crate) struct Values<'a> { snapshot:&'a SqlSnapshot, columns:&'a BTreeMap<String,Vec<String>> }
impl Serialize for Values<'_> {
    fn serialize<S:Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        let reader = RefCell::new(self.snapshot.reader().map_err(serde::ser::Error::custom)?);
        let mut map = serializer.serialize_map(Some(self.columns.len()))?;
        for (name,columns) in self.columns {
            map.serialize_entry(name,&LogicalTable { columns,rows:Rows { snapshot:self.snapshot,name,reader:&reader } })?;
        }
        map.end()
    }
}
#[derive(Serialize)]
struct LogicalTable<'a> { columns:&'a Vec<String>, rows:Rows<'a> }
struct Rows<'a> { snapshot:&'a SqlSnapshot,name:&'a str,reader:&'a RefCell<Option<Box<dyn RuntimeSqliteConnection>>> }
impl Serialize for Rows<'_> {
    fn serialize<S:Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let mut reader = self.reader.borrow_mut();
        if reader.is_none() {
            // Validate the typed representation against the canonical identity without an
            // intermediate JSON string or a second database containing all of the rows.
            self.snapshot.visit_from(&mut reader, self.name, &mut |row| seq.serialize_element(&row).map_err(|e|e.to_string()))
                .map_err(serde::ser::Error::custom)?;
            return seq.end();
        }
        let conn = reader.as_deref_mut().ok_or_else(|| serde::ser::Error::custom("Missing SQL snapshot row reader"))?;
        SqlSnapshot::visit_encoded_from(conn, self.name, |value, copies| {
            // Rows were validated and canonically encoded when entering this snapshot.
            let encoded: &serde_json::value::RawValue = serde_json::from_str(value).map_err(host_error)?;
            for _ in 0..copies { seq.serialize_element(encoded).map_err(host_error)?; }
            Ok(())
        }).map_err(serde::ser::Error::custom)?;
        seq.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A correction carries changed buckets, not shared rows or deleted records.
    #[tokio::test]
    async fn correction_reuses_exact_partitions_and_verifies_the_complete_authority() {
        use super::super::{Backend, Owner, Snapshot, kernel::CorrectionFile};
        let root = std::env::temp_dir().join(format!("operit-sql-reuse-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspace")));
        let snapshot = |text: &str, extra: i64| {
            let mut data = Data::empty(Owner { backend: Backend::Sql, path: "runtime/test.sqlite".into(), format: 1, layout: 1 });
            let common = vec![Cell::Text(text.repeat(128 * 1024))];
            let tables = BTreeMap::from([
                ("shared".into(), serde_json::json!({"columns":["value"],"rows":[common, common]})),
                ("edits".into(), serde_json::json!({"columns":["id"],"rows":[[Cell::Integer(extra)]]})),
            ]);
            data.sql = Some(SqlSnapshot::from_values(storage.clone(), &tables).unwrap());
            Snapshot { node: "node".into(), data, covered: Default::default(), generation: 0, damage: None }
        };
        let local = snapshot("a", 1);
        let mut source = snapshot("a", 2);
        let token = source.token().unwrap();
        let authority = source.clone();
        let reuse = source.retain_changed_partitions(&local.sql_partitions().unwrap()).unwrap();
        let files = RuntimeFileSyncStore::new(storage.clone(), "runtime/sync");
        let correction = CorrectionFile { snapshot: source, content: None, definition: None, base: None, initialization_encrypted: None, reuse: Some(reuse) };
        let blob = files.storeJsonBlob(correction).await.unwrap();
        assert!(blob.size < 2048);
        for (base, valid) in [(&local, true), (&authority, true), (&snapshot("b", 1), false)] {
            let (mut file, sql) = files.readStagedJson::<CorrectionFile>(&blob, &["snapshot"]).await.unwrap();
            file.snapshot.data.sql = Some(sql);
            let result = file.reuse.unwrap().complete(&mut file.snapshot, base);
            assert_eq!(result.is_ok(), valid, "{result:?}");
            if valid { assert_eq!(file.snapshot.token().unwrap(), token); }
        }
        drop(authority);
        drop(local);
        drop(files);
        drop(storage);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Staging and installation preserve typed cells and duplicates across batch boundaries.
    #[tokio::test]
    async fn batched_install_preserves_typed_rows_across_parameter_boundaries() {
        let root = std::env::temp_dir().join(format!("operit-sql-install-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspace")));
        let mut rows = (0..130).map(|index| vec![Cell::Integer(index),
            Cell::Text(format!("中文\n\"{index}")), Cell::Blob(vec![0, 127, 255])]).collect::<Vec<_>>();
        rows.push(rows[0].clone());
        let tables = BTreeMap::from([("records".into(), serde_json::json!({"columns":["id","value","bytes"],"rows":rows}))]);
        let source = SqlSnapshot::from_values(storage.clone(), &tables).unwrap();
        let files = source.files();
        let reference = files.storeJsonBlob(serde_json::json!({"data":{"values":tables}})).await.unwrap();
        let (_, staged) = files.readStagedJson::<Value>(&reference, &[]).await.unwrap();
        let database = SqliteStore::openWithHost(Arc::new(StagingHost(storage.clone())), "runtime/test.sqlite").unwrap();
        database.executeBatch("CREATE TABLE records(id INTEGER,value TEXT,bytes BLOB)").await.unwrap();
        database.transaction(|tx| staged.install(tx, &["records".into()], None)).await.unwrap();
        let restored = database.transaction(|tx| SqlSnapshot::capture(storage.clone(), tx, &["records"])).await.unwrap();
        assert_eq!(serde_json::to_vec(&source.values()).unwrap(), serde_json::to_vec(&restored.values()).unwrap());
        drop(restored);
        drop(staged);
        drop(source);
        drop(database);
        drop(files);
        drop(storage);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Encoded SQL rows retain the historical wire bytes, ordering and duplicate rows.
    #[test]
    fn encoded_rows_preserve_canonical_bytes_and_multiplicity() {
        let root = std::env::temp_dir().join(format!("operit-sql-row-wire-{}",uuid::Uuid::new_v4()));
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"),root.join("workspace")));
        let row = vec![Cell::Null,Cell::Integer(i64::MIN),Cell::Real((-0.0f64).to_bits()),
            Cell::Text("中文\n\t\\\"".into()),Cell::Blob(vec![0,127,255])];
        let mut cells = row.clone();
        cells.push(Cell::Text((0..=127u8).map(char::from).collect()));
        cells.push(Cell::Text("中文🙂a\"\\\n中文".repeat(32)));
        assert_eq!(encode_row(cells.iter().cloned().map(SqliteValue::from).collect()).unwrap(),
            serde_json::to_string(&cells).unwrap());
        assert!(encode_row(vec![SqliteValue::Text("x".repeat(MAX_ROW_BYTES))]).is_err());
        let table = serde_json::json!({"columns":["null","integer","real","text","blob"],"rows":[row.clone(),row]});
        let snapshot = SqlSnapshot::from_values(storage,&BTreeMap::from([("records".into(),table)])).unwrap();
        let mut rows = Vec::new();
        snapshot.visit("records",&mut |row| { rows.push(row); Ok(()) }).unwrap();
        let historical = BTreeMap::from([("records",super::super::Table { columns:snapshot.columns["records"].clone(),rows })]);
        assert_eq!(serde_json::to_vec(&snapshot.values()).unwrap(),serde_json::to_vec(&historical).unwrap());
        drop(snapshot);
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Both structural Data encoding and the sorted-object encoding used by immutable payloads.
pub(crate) struct DataWire<'a> { pub data:&'a Data, pub canonical:bool }
impl Serialize for DataWire<'_> {
    fn serialize<S:Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        let d=self.data;
        let mut map=serializer.serialize_map(Some(7 + usize::from(d.restoration.is_some())))?;
        let keys=if self.canonical { ["additions","aliases","deleted","owner","restoration","revision","values","versions"] } else { ["owner","values","revision","restoration","deleted","aliases","versions","additions"] };
        for key in keys { match key {
            "owner"=>if self.canonical { map.serialize_entry(key,&super::CanonicalValue(&serde_json::to_value(&d.owner).map_err(serde::ser::Error::custom)?))?; } else { map.serialize_entry(key,&d.owner)?; },
            "values"=>if let Some(sql)=&d.sql { map.serialize_entry(key,&sql.values())?; } else { map.serialize_entry(key,&super::CanonicalValues(&d.values))?; },
            "revision"=>map.serialize_entry(key,&d.revision)?, "deleted"=>map.serialize_entry(key,&d.deleted)?,
            "restoration"=>if let Some(restoration)=&d.restoration { map.serialize_entry(key,restoration)?; },
            "aliases"=>map.serialize_entry(key,&d.aliases)?, "versions"=>map.serialize_entry(key,&d.versions)?,
            _=>map.serialize_entry(key,&d.additions)?,
        } }
        map.end()
    }
}

struct Initializer<'a>(&'a super::compaction::Initialization);
impl Serialize for Initializer<'_> {
    fn serialize<S:Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        let mut map=serializer.serialize_map(None)?;
        map.serialize_entry("covered",&self.0.covered)?;
        map.serialize_entry("data",&DataWire { data:&self.0.data,canonical:true })?;
        if let Some(definition)=&self.0.definition { map.serialize_entry("definition",&super::CanonicalValue(definition))?; }
        map.end()
    }
}
struct Payload<I> { initialization: I, encrypted: bool }
impl<I: Borrow<Initialization>> Serialize for Payload<I> {
    /// Preserves the canonical field order for both borrowed and owned initializers.
    fn serialize<S:Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        let initialization = self.initialization.borrow();
        let mut map=serializer.serialize_map(Some(4))?;
        map.serialize_entry("encrypted",&self.encrypted)?;
        map.serialize_entry("initialization",&Initializer(initialization))?;
        map.serialize_entry("schemaVersion",&initialization.data.owner.format)?;
        map.serialize_entry("storagePath",&initialization.data.owner.path)?;
        map.end()
    }
}
/// Builds the immutable envelope from its canonical payload identity.
pub(super) fn initialization_header(data: &super::Data, domain: &str, origin: String)
    -> crate::SyncOperationStore::SyncOperation {
    use crate::SyncOperationStore::{SyncOperation,SyncOperationSemantics};
    SyncOperation { opId:format!("{origin}:1"),originDeviceId:origin,sequence:1,domain:domain.into(),
        entityType:"initialization".into(),entityId:data.owner.path.clone(),operation:"initialize".into(),semantics:SyncOperationSemantics::Transaction,
        payload:Value::Null,createdAt:data.revision.as_ref().map_or(0,|r|r.createdAt),schemaVersion:1 }
}

use crate::SyncOperationStore::SyncOperation;

enum EncodedInitialization {
    Inline(SyncOperation),
    Blob(SyncOperation, String, u64),
}

/// Computes the original wire identity and inlines small initializers.
fn encode_initialization<I: Borrow<Initialization>>(payload: &Payload<I>, domain: &str) -> Result<EncodedInitialization> {
    let origin = format!("~init:{}", super::digest(&(domain, payload))?);
    let header = initialization_header(&payload.initialization.borrow().data, domain, origin);
    let original = header.with_payload(payload);
    let (hash, size) = super::serialized_digest(&original)?;
    if size <= 32 * 1024 {
        let encoded = serde_json::to_value(&original).map_err(|error| error.to_string())?;
        return serde_json::from_value(encoded).map(EncodedInitialization::Inline).map_err(|error| error.to_string());
    }
    Ok(EncodedInitialization::Blob(header, hash, size))
}

/// Persists a standalone initializer, acquiring the lease only for a blob-backed operation.
pub(super) async fn publish_operation(initialization: Initialization, domain: &str, encrypted: bool) -> Result<SyncOperation> {
    let sql = initialization.data.sql.as_ref().ok_or("Missing staged SQL data")?;
    let files = sql.files();
    let storage = sql.storage.clone();
    let domain = domain.to_owned();
    let (payload, encoded) = storageOperation(storage.as_ref(), "encode SQL initialization", move || -> Result<_> {
        let payload = Payload { initialization, encrypted };
        let encoded = encode_initialization(&payload, &domain)?;
        Ok((payload, encoded))
    }).await.map_err(|e| e.to_string())??;
    match encoded {
        EncodedInitialization::Inline(op) => Ok(op),
        EncodedInitialization::Blob(mut header, hash, size) => {
            let reference = files.storeJsonBlobWithDigest(header.with_payload(payload), hash, size).await?;
            header.payload = serde_json::json!({"transactionBlob": reference});
            Ok(header)
        }
    }
}

/// Encodes an initializer with the lease acquired before entering the owner transaction.
pub(super) fn operation(initialization: &super::compaction::Initialization, domain: &str,
    encrypted: bool, blobs: &mut TransactionBlobs,
) -> Result<SyncOperation> {
    let payload = Payload { initialization, encrypted };
    match encode_initialization(&payload, domain)? {
        EncodedInitialization::Inline(op) => Ok(op),
        EncodedInitialization::Blob(mut header, hash, size) => {
            let reference = blobs.storeJsonBlobWithDigest(&header.with_payload(payload), hash, size)?;
            header.payload = serde_json::json!({"transactionBlob": reference});
            Ok(header)
        }
    }
}

/// Bind a reconstructed partition set to its original identity before publishing it.
pub(crate) async fn publish_initialization(wire: &SyncOperation,
    initialization: Initialization, encrypted: bool, files: &RuntimeFileSyncStore) -> Result<()> {
    let reference = RuntimeFileSyncStore::requiredBlob(wire)?.ok_or("Missing SQL initialization blob")?;
    let wire = wire.with_payload(Value::Null);
    let storage = initialization.data.sql.as_ref().ok_or("Missing staged SQL data")?.storage.clone();
    let original = storageOperation(storage.as_ref(), "verify SQL initialization identity", move || -> Result<_> {
        let payload = Payload { initialization, encrypted };
        let origin = format!("~init:{}", super::digest(&(&wire.domain, &payload))?);
        if !wire.isSqlInitialization() || wire != initialization_header(&payload.initialization.data, &wire.domain, origin) {
            return Err("Invalid initialization transaction identity".into());
        }
        Ok(wire.with_payload(payload))
    }).await.map_err(|e| e.to_string())??;
    files.writeInitializationBlob(original, &reference).await
}

use serde::de::DeserializeOwned;
use std::io::Read;

/// Keep the current record contiguous so Serde can scan strings directly from a slice.
struct StagedInput<R> {
    reader: R,
    bytes: Vec<u8>,
    start: usize,
    end: usize,
    remaining: usize,
    offset: u64,
    digest: Option<Sha256>,
    metadata: Option<Sha256>,
    origin: Option<Sha256>,
}

impl<R: Read> StagedInput<R> {
    /// Bound each read and retain only the record crossing a buffer boundary.
    fn new(reader: R, size: u64) -> Self {
        Self { reader, bytes: vec![0; size.clamp(4096, 1024 * 1024) as usize], start: 0, end: 0,
            remaining: 16 * 1024 * 1024, offset: 0, digest: None, metadata: None, origin: None }
    }

    /// Bind each table's bytes to the original verified file across separate reads.
    fn finish_digest(&mut self) -> [u8; 32] {
        self.digest.take().expect("active SQL table digest").finalize().into()
    }

    /// Retain only the unfinished value across Host range reads.
    fn refill(&mut self) -> Result<bool> {
        let retained = self.end - self.start;
        if self.start > 0 { self.bytes.copy_within(self.start..self.end, 0); }
        self.start = 0;
        self.end = retained;
        if retained == self.bytes.len() {
            self.bytes.resize((retained * 2).min(self.remaining + 1), 0);
        }
        let n = self.reader.read(&mut self.bytes[retained..]).map_err(|e| e.to_string())?;
        self.end += n;
        Ok(n != 0)
    }

    /// Charge the envelope or one array member, including leading whitespace.
    fn consume(&mut self, n: usize) -> Result<()> {
        self.remaining = self.remaining.checked_sub(n)
            .ok_or("Synchronization record or metadata exceeds the bounded decoder budget")?;
        let bytes = &self.bytes[self.start..self.start + n];
        if let Some(hash) = &mut self.origin { hash.update(bytes); }
        if let Some(hash) = self.digest.as_mut().or(self.metadata.as_mut()) { hash.update(bytes); }
        self.offset += n as u64;
        self.start += n;
        Ok(())
    }

    /// Skip only whitespace allowed by JSON.
    fn peek(&mut self) -> Result<Option<u8>> {
        loop {
            if self.start == self.end && !self.refill()? { return Ok(None); }
            let byte = self.bytes[self.start];
            if !matches!(byte, b' ' | b'\n' | b'\r' | b'\t') { return Ok(Some(byte)); }
            if self.origin.is_some() { return Err("Noncanonical initialization whitespace".into()); }
            self.consume(1)?;
        }
    }

    /// Require a structural delimiter without accepting a trailing comma.
    fn expect(&mut self, byte: u8) -> Result<()> {
        if self.peek()? != Some(byte) { return Err(format!("Expected '{}' in SQL snapshot", byte as char)); }
        self.consume(1)
    }

    /// Decode one delimited value. A scalar may continue across the current boundary.
    fn value<T: DeserializeOwned>(&mut self) -> Result<T> {
        loop {
            let available = (self.end - self.start).min(self.remaining + 1);
            let bytes = &self.bytes[self.start..self.start + available];
            let mut stream = serde_json::Deserializer::from_slice(bytes).into_iter::<T>();
            match stream.next() {
                Some(Ok(value)) if stream.byte_offset() < available => {
                    self.consume(stream.byte_offset())?;
                    return Ok(value);
                }
                Some(Err(error)) if !error.is_eof() => return Err(error.to_string()),
                _ => {}
            }
            if available > self.remaining { return Err("Synchronization record or metadata exceeds the bounded decoder budget".into()); }
            if !self.refill()? { return Err("Truncated SQL snapshot".into()); }
        }
    }

    /// Read one object key, leaving the caller to select the value type.
    fn key(&mut self, first: bool) -> Result<Option<String>> {
        if self.peek()? == Some(b'}') { self.consume(1)?; return Ok(None); }
        if !first { self.expect(b',')?; }
        let name = self.value()?;
        self.expect(b':')?;
        Ok(Some(name))
    }

    /// Stage one record at a time without charging the entire array against the envelope.
    fn records<T: DeserializeOwned>(&mut self, limit: usize, mut consume: impl FnMut(T, &[u8]) -> Result<()>) -> Result<()> {
        self.expect(b'[')?;
        let metadata = self.remaining;
        let mut first = true;
        loop {
            self.remaining = limit + usize::from(!first);
            if self.peek()? == Some(b']') { self.consume(1)?; break; }
            if !first { self.expect(b',')?; }
            let start = self.offset;
            let value = self.value()?;
            let length = (self.offset - start) as usize;
            consume(value, &self.bytes[self.start - length..self.start])?;
            first = false;
        }
        self.remaining = metadata;
        Ok(())
    }

    /// Reject duplicate or unexpected fields before exposing a staged table.
    fn table(&mut self, snapshot: &mut SqlSnapshot, name: &str,
        writer: &mut Option<&mut SqliteTransaction<'_>>,
        mut visit: Option<&mut dyn FnMut(Vec<Cell>) -> Result<()>>,
    ) -> Result<Vec<String>> {
        self.expect(b'{')?;
        let mut columns = None;
        let mut rows = false;
        while let Some(key) = self.key(columns.is_none() && !rows)? {
            match key.as_str() {
                "columns" if columns.is_none() => columns = Some(self.value()?),
                "rows" if !rows => {
                    let offset = self.offset;
                    let mut previous = String::new();
                    let mut flush = |rows: &mut Vec<SqliteValue>| {
                        let tx = writer.as_deref_mut().ok_or("Missing private snapshot writer")?;
                        SqlSnapshot::insert_staged_batch(name, rows, |sql, params| tx.execute(sql, params))
                            .map_err(|error| error.to_string())
                    };
                    let mut batch = Vec::new();
                    let mut bytes = 0;
                    // Compare each typed row directly with its input slice. Only the envelope
                    // with empty arrays needs canonical serialization after this pass.
                    let metadata = self.metadata.take();
                    if snapshot.staging_claim.is_none() { self.digest = Some(Sha256::new()); }
                    self.records(MAX_ROW_BYTES, |row: Vec<Cell>, raw| {
                        let value = serde_json::to_string(&row).map_err(|e| e.to_string())?;
                        if metadata.is_some() && (value.as_bytes() != raw || previous > value) {
                            return Err("Noncanonical SQL initialization rows".into());
                        }
                        if let Some(write) = visit.as_mut() {
                            previous = value;
                            return write(row);
                        }
                        if metadata.is_some() { previous.clone_from(&value); }
                        if snapshot.staging_claim.is_some() {
                            if !batch.is_empty() && (batch.len() == 64 || bytes + value.len() > 256 * 1024) {
                                flush(&mut batch)?;
                                bytes = 0;
                            }
                            bytes += value.len();
                            batch.push(SqliteValue::Text(value));
                        }
                        Ok(())
                    })?;
                    self.metadata = metadata.map(|hash| hash.chain_update(b"[]"));
                    if snapshot.staging_claim.is_none() {
                        snapshot.ranges.insert(name.to_owned(), TableRange {
                            offset, length: self.offset - offset, digest: self.finish_digest(),
                        });
                    } else {
                        flush(&mut batch)?;
                    }
                    rows = true;
                }
                _ => return Err("Unexpected SQL table field".into()),
            }
        }
        if !rows { return Err("Missing SQL rows".into()); }
        columns.ok_or_else(|| "Missing SQL columns".into())
    }

    /// Traverse only the declared path. Nested plugin metadata remains ordinary JSON.
    fn object(&mut self, snapshot: &mut SqlSnapshot, path: &[&str],
        target: &mut Option<ChatInstall<'_, '_>>, writer: &mut Option<&mut SqliteTransaction<'_>>,
    ) -> Result<Value> {
        self.expect(b'{')?;
        let mut values = serde_json::Map::new();
        let mut first = true;
        while let Some(key) = self.key(first)? {
            first = false;
            if path.is_empty() {
                if snapshot.columns.contains_key(&key) { return Err("Duplicate SQL table".into()); }
                let columns = self.table(snapshot, &key, writer, None)?;
                snapshot.columns.insert(key, columns);
                continue;
            }
            let value = if let Some(tail) = path.strip_prefix(&[key.as_str()]) {
                if key == "payload" && self.metadata.is_some() {
                    let domain = values.get("domain").ok_or("Missing initialization domain")?;
                    self.origin = Some(Sha256::new().chain_update(b"[").chain_update(domain.to_string()).chain_update(b","));
                    let payload = self.object(snapshot, tail, target, writer)?;
                    let origin = self.origin.take().unwrap().chain_update(b"]").finalize();
                    if values.get("originDeviceId") != Some(&Value::String(format!("~init:{origin:x}"))) {
                        return Err("Invalid initialization transaction identity".into());
                    }
                    payload
                } else if tail.is_empty() && target.as_ref().is_some_and(|chat| {
                    values.get("owner") == Some(&chat.owner)
                }) {
                    // Consume the target only when the current schema can be installed directly.
                    let chat = target.take().expect("matching chat schema");
                    self.install_chat(snapshot, chat)?;
                    Value::Object(serde_json::Map::new())
                } else { self.object(snapshot, tail, target, writer)? }
            } else if path == ["data", "values"] && key == "covered" {
                let mut ids = Vec::new();
                self.records(4096, |id: String, _| { ids.push(Value::String(id)); Ok(()) })?;
                Value::Array(ids)
            } else { self.value()? };
            if values.insert(key, value).is_some() { return Err("Duplicate JSON field".into()); }
        }
        Ok(Value::Object(values))
    }

    /// Stream canonical tables into the transaction that verifies the enclosing blob.
    fn install_chat(&mut self, snapshot: &mut SqlSnapshot, chat: ChatInstall<'_, '_>) -> Result<()> {
        self.expect(b'{')?;
        let ChatInstall { tx, dataset, .. } = chat;
        tx.execute("PRAGMA defer_foreign_keys=ON", vec![]).map_err(|e| e.to_string())?;
        for name in dataset.tables { super::sql_state::invalidate_table(tx, name)?; }
        super::sql_state::prepare(tx, &dataset.owner, dataset.tables, Some(&mut |name, expected, visit| {
            if self.key(snapshot.columns.is_empty())?.as_deref() != Some(name) {
                return Err("Unexpected SQL snapshot table".into());
            }
            let columns = self.table(snapshot, name, &mut None, Some(visit))?;
            if columns != expected { return Err("SQL snapshot schema mismatch".into()); }
            snapshot.columns.insert(name.into(), columns);
            Ok(())
        }))?;
        self.expect(b'}')
    }
}

/// Only a fresh chat database can accept rows before the envelope is complete.
pub(crate) struct ChatInstall<'a, 'db> {
    pub tx: &'a mut SqliteTransaction<'db>,
    pub dataset: &'a super::SqlDataset<'a>,
    pub owner: Value,
}

/// Verify every byte before exposing the private staging transaction.
pub(crate) fn read_staged<T: DeserializeOwned>(storage: Arc<dyn RuntimeStorageHost>, path: &str,
    reference: &crate::RuntimeFileSyncStore::RuntimeFileSyncReference, root: &[&str]) -> Result<(T, Arc<SqlSnapshot>)> {
    let (mut snapshot, mut writer) = SqlSnapshot::new(storage)?;
    let value = SqliteTransaction::run(writer.as_mut(), |tx| {
        read_rows(&mut snapshot, reference, path, root, &mut None, &mut Some(tx)).map_err(fail)
    }).map_err(|error| error.to_string())?;
    Ok((value, Arc::new(snapshot)))
}

/// Install a sealed initializer from the original file. Partition edits still use a writable stage.
pub(crate) fn read_installation(storage: Arc<dyn RuntimeStorageHost>, path: String,
    wire: &crate::SyncOperationStore::SyncOperation, reference: &crate::RuntimeFileSyncStore::RuntimeFileSyncReference,
    target: &mut Option<ChatInstall<'_, '_>>,
) -> Result<super::compaction::Initialization> {
    let mut snapshot = SqlSnapshot { staging_claim: None, indexes: Default::default(), storage, path: path.clone(), columns: BTreeMap::new(), ranges: BTreeMap::new(), metadata: None };
    let original = read_rows(&mut snapshot, reference, &path, &["payload", "initialization"], target, &mut None)?;
    validate_initialization(wire, original, Arc::new(snapshot)).map(|(initialization, _)| initialization)
}

/// Parse metadata and logical tables with one verified, bounded reader.
fn read_rows<T: DeserializeOwned>(snapshot: &mut SqlSnapshot,
    reference: &crate::RuntimeFileSyncStore::RuntimeFileSyncReference, path: &str, root: &[&str],
    target: &mut Option<ChatInstall<'_, '_>>, writer: &mut Option<&mut SqliteTransaction<'_>>,
) -> Result<T> {
    let storage = snapshot.storage.clone();
    let mut input = StagedInput::new(crate::SyncBlobIo::reader(storage.as_ref(), path, reference), reference.size as u64);
    if root == ["payload", "initialization"] { input.metadata = Some(Sha256::new()); }
    let path = root.iter().copied().chain(["data", "values"]).collect::<Vec<_>>();
    let value = input.object(snapshot, &path, target, writer)?;
    if input.peek()?.is_some() { return Err("Trailing data in SQL snapshot".into()); }
    crate::SyncBlobIo::verify_reader(input.reader, reference)?;
    snapshot.metadata = input.metadata.map(|hash| format!("{:x}", hash.finalize()));
    serde_json::from_value(value).map_err(|error| error.to_string())
}
/// Decode the sealed payload without discarding its original encryption flag.
pub(crate) fn validate_initialization(wire:&crate::SyncOperationStore::SyncOperation,original:crate::SyncOperationStore::SyncOperation,sql:Arc<SqlSnapshot>)->Result<(super::compaction::Initialization, bool)>{
    let encrypted = original.payload["encrypted"].as_bool().ok_or("Missing initialization encryption flag")?;
    let mut initialization: super::compaction::Initialization = serde::Deserialize::deserialize(&original.payload["initialization"]).map_err(|e| e.to_string())?;
    drop(original);
    let header = initialization_header(&initialization.data, &wire.domain, wire.originDeviceId.clone());
    if !wire.isSqlInitialization() || header != wire.with_payload(Value::Null) { return Err("Initialization blob differs from its envelope".into()); }
    initialization.data.values = sql.columns.iter().map(|(name, columns)|
        (name.clone(), serde_json::json!({"columns":columns, "rows":[]}))).collect();
    let metadata = sql.metadata.as_deref().ok_or("Missing initialization metadata")?;
    if super::digest(&header.with_payload(Payload { initialization: &initialization, encrypted }))? != metadata {
        return Err("Invalid initialization transaction identity".into());
    }
    initialization.data.values.clear();
    initialization.data.sql=Some(sql);
    Ok((initialization, encrypted))
}

/// Stream the original twice with one SQLite cursor per pass, independent of the copy buffer size.
fn store_column(blobs: &mut TransactionBlobs, tx: &mut SqliteTransaction<'_>, table: &str, column: &str,
    row: i64, expected: Option<&str>) -> std::result::Result<crate::RuntimeFileSyncStore::RuntimeFileSyncReference, SqliteStoreError> {
    use sha2::{Digest, Sha256};
    let size = i64::try_from(tx.raw().columnSize(table, column, row)?).map_err(fail)?;
    let mut hash = Sha256::new();
    {
        let mut reader = tx.raw().openColumnReader(table, column, row)?;
        let mut bytes = vec![0; 64 * 1024];
        loop {
            let n = reader.read(&mut bytes)?;
            if n == 0 { break; }
            hash.update(&bytes[..n]);
        }
    }
    let content_hash = format!("{:x}", hash.finalize());
    if expected.is_some_and(|v| !v.is_empty() && v != content_hash) {
        return Err(fail("Stored SQL initializer fingerprint differs"));
    }
    let reference = crate::RuntimeFileSyncStore::RuntimeFileSyncReference { contentHash: content_hash, size };
    let mut reader = tx.raw().openColumnReader(table, column, row)?;
    blobs.storeStream(&reference, reader.as_mut()).map_err(fail)?;
    Ok(reference)
}
/// One-time migration reads old giant TEXT cells through SQLite's incremental BLOB API.
pub(crate) async fn migrate_initialization(store:&SqliteStore)->std::result::Result<(),SqliteStoreError>{
    const LEGACY: &str = "SELECT i.id,c.fingerprint FROM _operit_transaction_initialization i LEFT JOIN _operit_initialization_metadata m ON m.id=i.id LEFT JOIN _operit_compacted c ON c.id=i.operation_id WHERE m.id IS NULL LIMIT 1";
    let Some(storage)=&store.storage else{return Ok(());};
    if store.queryOne(LEGACY, vec![]).await?.is_none() { return Ok(()); }
    let files=RuntimeFileSyncStore::new(storage.clone(),"runtime/sync");
    let mut blobs = files.lockTransactionBlobs().await.map_err(fail)?;
    store.runConnection("sqlite.transaction", move |connection| {
        // Keep the journal lease in the Host job through SQL commit or rollback.
        SqliteTransaction::run(connection, |tx| {
            let row=tx.queryOne(LEGACY,vec![])?;
            let Some(row)=row else{return Ok(());};
            let fingerprint=match row.values.get(1){Some(SqliteValue::Text(value))=>Some(value.as_str()),_=>None};
            let reference=store_column(&mut blobs,tx,"_operit_transaction_initialization","original",row.get(0)?,fingerprint)?;
            let (original,sql)=blobs.readStagedJson::<crate::SyncOperationStore::SyncOperation>(&reference,&["payload","initialization"]).map_err(fail)?;
            let wire = original.with_payload(serde_json::json!({"transactionBlob":reference}));
            let (initialization, _)=validate_initialization(&wire,original,sql).map_err(fail)?;
            super::compaction::save_initialization(tx,&wire,&initialization.covered,&initialization.data)
        })
    }).await
}
/// Imports a previous checkpoint using the lease acquired before the owner transaction.
pub(super) fn migrate_checkpoint(blobs: &mut TransactionBlobs,tx:&mut SqliteTransaction<'_>,row:i64,domain:&str)->std::result::Result<(),SqliteStoreError>{
    let reference=store_column(blobs,tx,"_operit_transaction_checkpoint","snapshot",row,None)?;
    let (mut snapshot,sql)=blobs.readStagedJson::<super::Snapshot>(&reference,&[]).map_err(fail)?;
    snapshot.data.sql=Some(sql);
    let operation=operation(&super::compaction::Initialization::from_snapshot(&snapshot), domain, false, blobs).map_err(fail)?;
    super::compaction::save_initialization(tx,&operation,&snapshot.covered,&snapshot.data)
}
