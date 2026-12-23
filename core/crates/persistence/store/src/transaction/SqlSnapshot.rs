//! Disk-backed logical SQL snapshots. Only a row and fixed I/O buffers enter the Rust heap.
use std::{collections::BTreeMap, sync::Arc};
use operit_host_api::{HostError, HostResult, RuntimeSqliteConnection, RuntimeSqliteHost, RuntimeStorageHost, SqliteValue};
use serde::{Serialize, Serializer, ser::{SerializeMap, SerializeSeq}};
use serde_json::Value;
use crate::{SqliteStore::{SqliteStore, SqliteTransaction, SqliteStoreError, SqliteRowGet}, RuntimeFileSyncStore::RuntimeFileSyncStore};
use super::{Cell, Data, Result, sql_identifier};

fn fail(error: impl std::fmt::Display) -> SqliteStoreError { SqliteStoreError::Message(error.to_string()) }
fn host_error(error: impl std::fmt::Display) -> HostError { HostError::new(error.to_string()) }
const INSERT_ROW: &str = "INSERT INTO rows(name,value) VALUES(?1,?2)
    ON CONFLICT(name,value) DO UPDATE SET copies=copies+1";
struct StagingHost(Arc<dyn RuntimeStorageHost>);
impl RuntimeSqliteHost for StagingHost {
    fn runtimeStorage(&self) -> Option<Arc<dyn RuntimeStorageHost>> { Some(self.0.clone()) }
    fn openSqliteDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> { self.0.openTransactionDatabase(path) }
}

/// Retains one encoded row within the synchronization decoder budget.
struct RowBuffer(Vec<u8>);
impl std::io::Write for RowBuffer {
    /// Rejects oversized JSON before extending the row buffer.
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > (8*1024*1024usize).saturating_sub(self.0.len()) {
            return Err(std::io::Error::other("SQL record exceeds the bounded synchronization decoder budget"));
        }
        std::io::Write::write(&mut self.0, bytes)
    }
    /// Row bytes are already retained in memory.
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

/// Raw partition hashes from the same staged rows that produced the CAS token.
pub type Partitions = BTreeMap<String, BTreeMap<u8, String>>;

/// Only identical raw partitions are reusable: local IDs and replay columns matter here.
#[derive(Debug, Serialize, serde::Deserialize)]
pub struct Reuse {
    shared: BTreeMap<String, std::collections::BTreeSet<u8>>,
    root: String,
}

impl super::Snapshot {
    /// Reads the bounded raw index without exposing row identities or values.
    pub fn sql_partitions(&self) -> Result<Partitions> {
        let sql = self.data.sql.as_ref().ok_or("Missing SQL snapshot")?;
        super::sql_state::snapshot(self, false)?;
        sql.store().transaction(|tx| {
            sql.columns.keys().map(|name| {
                let buckets = super::sql_state::partitions(tx, 0, name).map_err(fail)?;
                let hashes = buckets.into_iter().map(|(id, summary)| (id, summary.hash)).collect();
                Ok((name.clone(), hashes))
            }).collect()
        }).map_err(|e| e.to_string())
    }

    /// Keeps the complete schema and only the rows the other replica cannot supply.
    pub fn retain_changed_partitions(&mut self, peer: &Partitions) -> Result<Reuse> {
        let mut shared = BTreeMap::new();
        for (name, buckets) in self.sql_partitions()? {
            let Some(other) = peer.get(&name) else { continue };
            let common = buckets.into_iter().filter_map(|(id, hash)|
                (other.get(&id) == Some(&hash)).then_some(id)).collect();
            shared.insert(name, common);
        }
        let reuse = Reuse { shared, root: super::sql_state::snapshot(self, false)?.hash };
        let source = self.data.sql.as_ref().ok_or("Missing SQL snapshot")?;
        let mut delta = SqlSnapshot::new(source.storage.clone())?;
        delta.columns = source.columns.clone();
        reuse.copy_rows(source, &delta, false)?;
        self.data.sql = Some(Arc::new(delta));
        Ok(reuse)
    }
}

impl Reuse {
    /// Copies canonical encoded rows directly between private stages, retaining multiplicity.
    fn copy_rows(&self, from: &SqlSnapshot, to: &SqlSnapshot, shared: bool) -> Result<()> {
        use sha2::{Digest, Sha256};
        to.store().transaction(|tx| {
            from.store().visitRows("SELECT name,value,copies FROM rows", vec![], &mut |row| {
                let name = row.valueAt(0)?.asString()?;
                let value = row.valueAt(1)?.asString()?;
                let matched = self.shared.get(&name).is_some_and(|ids| ids.contains(&Sha256::digest(value.as_bytes())[0]));
                if matched == shared {
                    tx.execute("INSERT INTO rows(name,value,copies) VALUES(?1,?2,?3)", vec![
                        SqliteValue::Text(name), SqliteValue::Text(value), row.valueAt(2)?.clone(),
                    ]).map_err(host_error)?;
                }
                Ok(())
            })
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
        self.copy_rows(local, delta, true)?;
        if super::sql_state::snapshot(source, false)?.hash != self.root {
            return Err("SQL correction differs from the exported raw state".into());
        }
        Ok(())
    }
}

pub struct SqlSnapshot {
    store: Option<SqliteStore>,
    pub(crate) storage: Arc<dyn RuntimeStorageHost>,
    path: String,
    pub(crate) columns: BTreeMap<String, Vec<String>>,
}
impl std::fmt::Debug for SqlSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("SqlSnapshot").field("path", &self.path).finish() }
}
impl Drop for SqlSnapshot {
    fn drop(&mut self) {
        drop(self.store.take());
        let _ = self.storage.delete(&self.path, false);
    }
}
impl SqlSnapshot {
    /// Opens a private database whose logical table names cannot collide with snapshot bookkeeping.
    fn staging(storage: Arc<dyn RuntimeStorageHost>) -> Result<Self> {
        let path = format!("runtime/sync/staging/{}.sqlite", uuid::Uuid::new_v4());
        let store = SqliteStore::openWithHost(Arc::new(StagingHost(storage.clone())), &path).map_err(|e|e.to_string())?;
        let snapshot = Self { store:Some(store), storage, path, columns:BTreeMap::new() };
        snapshot.store().executeBatch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-2048; PRAGMA temp_store=FILE;").map_err(|e|e.to_string())?;
        Ok(snapshot)
    }
    /// Creates the typed row carrier used by bounded snapshot readers and writers.
    pub(crate) fn new(storage: Arc<dyn RuntimeStorageHost>) -> Result<Self> {
        let snapshot = Self::staging(storage)?;
        // Store the row in canonical sort order without copying its payload into a second B-tree.
        // Raw snapshots preserve multiplicity; the content projection is already defined as distinct.
        snapshot.store().executeBatch("CREATE TABLE rows(name TEXT NOT NULL,value TEXT NOT NULL,copies INTEGER NOT NULL DEFAULT 1,
                PRIMARY KEY(name,value)) WITHOUT ROWID;").map_err(|e|e.to_string())?;
        Ok(snapshot)
    }
    pub(crate) fn store(&self) -> &SqliteStore { self.store.as_ref().expect("live snapshot") }
    pub(crate) fn from_values(storage:Arc<dyn RuntimeStorageHost>,values:&BTreeMap<String,Value>)->Result<Arc<Self>> {
        let mut snapshot=Self::new(storage)?;
        for (name,table) in values {
            let columns:Vec<String>=serde::Deserialize::deserialize(&table["columns"]).map_err(|e|e.to_string())?;
            for row in table["rows"].as_array().ok_or("Missing SQL snapshot rows")? {
                let row:Vec<Cell>=serde::Deserialize::deserialize(row).map_err(|e|e.to_string())?;
                snapshot.insert(name,&row)?;
            }
            snapshot.columns.insert(name.clone(),columns);
        }
        Ok(Arc::new(snapshot))
    }
    pub(crate) fn capture(storage: Arc<dyn RuntimeStorageHost>, tx: &mut SqliteTransaction<'_>, tables: &[&str]) -> std::result::Result<Arc<Self>,SqliteStoreError> {
        let mut snapshot = Self::new(storage).map_err(fail)?;
        for name in tables {
            snapshot.columns.insert((*name).into(), tx.queryRows(&format!("PRAGMA table_info({})",sql_identifier(name)),vec![])?.iter()
                .map(|row|row.get("name")).collect::<std::result::Result<_,_>>()?);
        }
        snapshot.store().transaction(|stage| {
            for (name,columns) in &snapshot.columns {
                if columns.is_empty() { continue; }
                tx.visitRows(&format!("SELECT {} FROM {}", columns.iter().map(|v|sql_identifier(v)).collect::<Vec<_>>().join(","),sql_identifier(name)), vec![], &mut |row| {
                    let cells=row.values.into_iter().map(Cell::from).collect::<Vec<_>>();
                    let mut value = RowBuffer(Vec::new());
                    serde_json::to_writer(&mut value, &cells).map_err(host_error)?;
                    let value = String::from_utf8(value.0).map_err(host_error)?;
                    stage.execute(INSERT_ROW,vec![SqliteValue::Text(name.clone()),SqliteValue::Text(value)]).map_err(host_error)?;
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        Ok(Arc::new(snapshot))
    }
    pub(crate) fn has_rows(&self) -> Result<bool> { self.store().queryOne("SELECT 1 FROM rows LIMIT 1",vec![]).map(|v|v.is_some()).map_err(|e|e.to_string()) }
    /// Migrates a private typed SQL view while retaining the verified original bytes unchanged.
    pub(crate) fn migrate(&self, tables: &[&str], migrate: impl FnOnce(&mut SqliteTransaction<'_>) -> std::result::Result<(), SqliteStoreError>) -> Result<Arc<Self>> {
        let stage = Self::staging(self.storage.clone())?;
        stage.store().transaction(|tx| {
            for (name, columns) in &self.columns {
                tx.execute(&format!("CREATE TABLE {}({})", sql_identifier(name),
                    columns.iter().map(|column| sql_identifier(column)).collect::<Vec<_>>().join(",")), vec![])?;
            }
            let names = self.columns.keys().cloned().collect::<Vec<_>>();
            self.install(tx, &names)?;
            migrate(tx)?;
            Self::capture(self.storage.clone(), tx, tables)
        }).map_err(|error| error.to_string())
    }
    pub(crate) fn insert(&self, name: &str, cells: &[Cell]) -> Result<()> {
        self.store().execute(INSERT_ROW,vec![SqliteValue::Text(name.into()),SqliteValue::Text(serde_json::to_string(&cells).map_err(|e|e.to_string())?)]).map_err(|e|e.to_string())?;
        Ok(())
    }
    pub(crate) fn visit(&self, name: &str, visitor: &mut dyn FnMut(Vec<Cell>) -> Result<()>) -> Result<()> {
        let sql = "SELECT value,copies FROM rows WHERE name=?1 ORDER BY value";
        self.store().visitRows(sql,vec![SqliteValue::Text(name.into())],&mut |row| {
            let value: String = row.get(0).map_err(host_error)?;
            let copies: i64 = row.get(1).map_err(host_error)?;
            for _ in 0..copies {
                visitor(serde_json::from_str(&value).map_err(host_error)?).map_err(host_error)?;
            }
            Ok(())
        }).map_err(|e|e.to_string())
    }
    pub(crate) fn install(&self, tx: &mut SqliteTransaction<'_>, names: &[String]) -> std::result::Result<(),SqliteStoreError> {
        if names.len() != self.columns.len() { return Err(fail("Unexpected SQL snapshot tables")); }
        tx.execute("PRAGMA defer_foreign_keys=ON",vec![])?;
        for name in names.iter().rev() { tx.execute(&format!("DELETE FROM {}",sql_identifier(name)),vec![])?; }
        for name in names {
            let columns = self.columns.get(name).ok_or_else(||fail("Missing SQL snapshot table"))?;
            let expected = tx.queryRows(&format!("PRAGMA table_info({})",sql_identifier(name)),vec![])?.iter()
                .map(|row|row.get::<_,String>("name")).collect::<std::result::Result<Vec<_>,_>>()?;
            if columns != &expected { return Err(fail("SQL snapshot schema mismatch")); }
            let prefix = format!("INSERT INTO {}({}) VALUES ",sql_identifier(name),columns.iter().map(|v|sql_identifier(v)).collect::<Vec<_>>().join(","));
            let placeholders = format!("({})", vec!["?"; columns.len()].join(","));
            let max_rows = (900 / columns.len().max(1)).clamp(1, 64);
            let mut params = Vec::new();
            let mut count = 0;
            let mut bytes = 0;
            let insert = |tx: &mut SqliteTransaction<'_>, params: &mut Vec<SqliteValue>, count: usize| -> Result<()> {
                if count > 0 {
                    tx.execute(&format!("{prefix}{}", vec![placeholders.as_str(); count].join(",")), std::mem::take(params)).map_err(|e|e.to_string())?;
                }
                Ok(())
            };
            self.visit(name,&mut |row| {
                if row.len() != columns.len() { return Err("SQL snapshot schema mismatch".into()); }
                let row_bytes = row.iter().map(|cell| match cell {
                    Cell::Text(value) => value.len(), Cell::Blob(value) => value.len(), _ => 8,
                }).sum::<usize>();
                if count > 0 && (count == max_rows || bytes + row_bytes > 256 * 1024) {
                    insert(tx, &mut params, count)?;
                    count = 0;
                    bytes = 0;
                }
                params.extend(row.into_iter().map(SqliteValue::from));
                count += 1;
                bytes += row_bytes;
                Ok(())
            }).map_err(fail)?;
            insert(tx, &mut params, count).map_err(fail)?;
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
        let mut map = serializer.serialize_map(Some(self.columns.len()))?;
        for (name,columns) in self.columns {
            map.serialize_entry(name,&LogicalTable { columns,rows:Rows { snapshot:self.snapshot,name } })?;
        }
        map.end()
    }
}
#[derive(Serialize)]
struct LogicalTable<'a> { columns:&'a Vec<String>, rows:Rows<'a> }
struct Rows<'a> { snapshot:&'a SqlSnapshot,name:&'a str }
impl Serialize for Rows<'_> {
    fn serialize<S:Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let sql = "SELECT value,copies FROM rows WHERE name=?1 ORDER BY value";
        self.snapshot.store().visitRows(sql,vec![SqliteValue::Text(self.name.into())],&mut |row| {
            let value: String = row.get(0).map_err(host_error)?;
            let copies: i64 = row.get(1).map_err(host_error)?;
            // Rows were validated and canonically encoded when entering this snapshot.
            let encoded: &serde_json::value::RawValue = serde_json::from_str(&value).map_err(host_error)?;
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
    #[test]
    fn correction_reuses_exact_partitions_and_verifies_the_complete_authority() {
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
        let correction = CorrectionFile { snapshot: source, content: None, definition: None, base: None, reuse: Some(reuse) };
        let blob = files.storeJsonBlob(&correction).unwrap();
        drop(correction);
        assert!(blob.size < 2048);
        for (base, valid) in [(&local, true), (&authority, true), (&snapshot("b", 1), false)] {
            let (mut file, sql) = files.readStagedJson::<CorrectionFile>(&blob, &["snapshot"]).unwrap();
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

    /// Multi-statement installation preserves typed cells and canonical snapshot bytes.
    #[test]
    fn batched_install_preserves_typed_rows_across_parameter_boundaries() {
        let root = std::env::temp_dir().join(format!("operit-sql-install-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspace")));
        let rows = (0..130).map(|index| vec![Cell::Integer(index),
            Cell::Text(format!("中文\n\"{index}")), Cell::Blob(vec![0, 127, 255])]).collect::<Vec<_>>();
        let source = SqlSnapshot::from_values(storage.clone(), &BTreeMap::from([("records".into(),
            serde_json::json!({"columns":["id","value","bytes"],"rows":rows}))])).unwrap();
        let database = SqliteStore::openWithHost(Arc::new(StagingHost(storage.clone())), "runtime/test.sqlite").unwrap();
        database.executeBatch("CREATE TABLE records(id INTEGER PRIMARY KEY,value TEXT,bytes BLOB)").unwrap();
        database.transaction(|tx| source.install(tx, &["records".into()])).unwrap();
        let restored = database.transaction(|tx| SqlSnapshot::capture(storage.clone(), tx, &["records"])).unwrap();
        assert_eq!(serde_json::to_vec(&source.values()).unwrap(), serde_json::to_vec(&restored.values()).unwrap());
        drop(restored);
        drop(source);
        drop(database);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Encoded SQL rows retain the historical wire bytes, ordering and duplicate rows.
    #[test]
    fn encoded_rows_preserve_canonical_bytes_and_multiplicity() {
        let root = std::env::temp_dir().join(format!("operit-sql-row-wire-{}",uuid::Uuid::new_v4()));
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"),root.join("workspace")));
        let row = vec![Cell::Null,Cell::Integer(i64::MIN),Cell::Real((-0.0f64).to_bits()),
            Cell::Text("中文\n\t\\\"".into()),Cell::Blob(vec![0,127,255])];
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
struct Payload<'a> { initialization:&'a super::compaction::Initialization,encrypted:bool }
impl Serialize for Payload<'_> {
    fn serialize<S:Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        let mut map=serializer.serialize_map(Some(4))?;
        map.serialize_entry("encrypted",&self.encrypted)?;
        map.serialize_entry("initialization",&Initializer(self.initialization))?;
        map.serialize_entry("schemaVersion",&self.initialization.data.owner.format)?;
        map.serialize_entry("storagePath",&self.initialization.data.owner.path)?;
        map.end()
    }
}
pub(crate) fn operation(initialization:&super::compaction::Initialization,domain:&str,encrypted:bool) -> Result<crate::SyncOperationStore::SyncOperation> {
    use crate::SyncOperationStore::{SyncOperation,SyncOperationSemantics};
    let origin=format!("~init:{}",super::digest(&(domain,Payload { initialization,encrypted }))?);
    let mut header=SyncOperation { opId:format!("{origin}:1"),originDeviceId:origin,sequence:1,domain:domain.into(),
        entityType:"initialization".into(),entityId:initialization.data.owner.path.clone(),operation:"initialize".into(),semantics:SyncOperationSemantics::Transaction,
        payload:Value::Null,createdAt:initialization.data.revision.as_ref().map_or(0,|r|r.createdAt),schemaVersion:1 };
    let original=header.with_payload(Payload { initialization,encrypted });
    if super::serialized_digest(&original)?.1<=32*1024 { return serde_json::from_value(serde_json::to_value(&original).map_err(|e|e.to_string())?).map_err(|e|e.to_string()); }
    let reference=initialization.data.sql.as_ref().ok_or("Missing staged SQL data")?.files().storeJsonBlob(&original)?;
    header.payload=serde_json::json!({"transactionBlob":reference});
    Ok(header)
}

use serde::de::{self, DeserializeSeed, Visitor, MapAccess, SeqAccess};
use std::{cell::Cell as Counter, rc::Rc, io::{Read, self}};

/// Counts parser consumption after buffered I/O; record streams have no aggregate size limit.
struct ParseBudget<R> { inner:R, row:Rc<Counter<Option<usize>>>, metadata:usize }
impl<R:Read> Read for ParseBudget<R> {
    /// Keeps envelope bytes and individual records within their separate budgets.
    fn read(&mut self, bytes:&mut [u8]) -> io::Result<usize> {
        if bytes.is_empty() { return Ok(0); }
        let remaining=self.row.get().unwrap_or(self.metadata);
        if remaining==0 {
            if self.inner.read(&mut bytes[..1])? == 0 { return Ok(0); }
            return Err(io::Error::other("Synchronization record or metadata exceeds the bounded decoder budget"));
        }
        let capacity=bytes.len().min(remaining);
        let n=self.inner.read(&mut bytes[..capacity])?;
        if self.row.get().is_some() { self.row.set(Some(remaining-n)); } else { self.metadata-=n; }
        Ok(n)
    }
}
struct JsonSeed<'a> { snapshot:&'a mut SqlSnapshot,path:&'a [&'a str],budget:Rc<Counter<Option<usize>>> }
impl<'de> DeserializeSeed<'de> for JsonSeed<'_> {
    type Value=Value;
    /// Streams only the fields selected by the caller's wire envelope.
    fn deserialize<D:de::Deserializer<'de>>(self, deserializer:D) -> std::result::Result<Value,D::Error> {
        deserializer.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for JsonSeed<'_> {
    type Value=Value;
    fn expecting(&self,f:&mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("JSON synchronization metadata") }
    /// Leaves unrelated metadata to Serde, including nested plugin fields with matching names.
    fn visit_map<A:MapAccess<'de>>(self,mut map:A)->std::result::Result<Value,A::Error>{
        let mut values=serde_json::Map::new();
        while let Some(key)=map.next_key::<String>()? {
            if self.path.is_empty() {
                if self.snapshot.columns.contains_key(&key){return Err(de::Error::custom("Duplicate SQL table"));}
                let columns=map.next_value_seed(TableSeed { snapshot:self.snapshot,name:&key,budget:self.budget.clone() })?;
                self.snapshot.columns.insert(key,columns);
                continue;
            }
            let value=if let Some(path)=self.path.strip_prefix(&[key.as_str()]) {
                map.next_value_seed(JsonSeed { snapshot:self.snapshot,path,budget:self.budget.clone() })?
            } else if self.path == ["data","values"] && key == "covered" {
                let mut ids=Vec::new();
                map.next_value_seed(RecordsSeed { budget:self.budget.clone(),limit:4096,record:std::marker::PhantomData,
                    consume:|id:String|{ids.push(Value::String(id));Ok(())} })?;
                Value::Array(ids)
            } else { map.next_value()? };
            if values.insert(key,value).is_some(){return Err(de::Error::custom("Duplicate JSON field"));}
        }
        Ok(Value::Object(values))
    }
}
struct TableSeed<'a>{snapshot:&'a SqlSnapshot,name:&'a str,budget:Rc<Counter<Option<usize>>>}
impl<'de> DeserializeSeed<'de> for TableSeed<'_>{
    type Value=Vec<String>;
    fn deserialize<D:de::Deserializer<'de>>(self,d:D)->std::result::Result<Self::Value,D::Error>{d.deserialize_map(self)}
}
impl<'de> Visitor<'de> for TableSeed<'_>{
    type Value=Vec<String>;
    fn expecting(&self,f:&mut std::fmt::Formatter)->std::fmt::Result{f.write_str("SQL columns and rows")}
    fn visit_map<A:MapAccess<'de>>(self,mut map:A)->std::result::Result<Self::Value,A::Error>{
        let mut columns=None; let mut rows=false;
        while let Some(key)=map.next_key::<String>()?{match key.as_str(){
            "columns" if columns.is_none()=>columns=Some(map.next_value()?),
            "rows" if !rows=>{map.next_value_seed(RecordsSeed { budget:self.budget.clone(),limit:8*1024*1024,record:std::marker::PhantomData,
                consume:|row:Vec<Cell>|self.snapshot.insert(self.name,&row) })?;rows=true;},
            _=>return Err(de::Error::custom("Unexpected SQL table field")),
        }}
        if !rows{return Err(de::Error::custom("Missing SQL rows"));}
        columns.ok_or_else(||de::Error::custom("Missing SQL columns"))
    }
}
struct RecordsSeed<T,F>{budget:Rc<Counter<Option<usize>>>,limit:usize,consume:F,record:std::marker::PhantomData<T>}
impl<'de,T:de::Deserialize<'de>,F:FnMut(T)->Result<()>> DeserializeSeed<'de> for RecordsSeed<T,F>{
    type Value=();
    /// Decodes one bounded array without charging its length to the envelope.
    fn deserialize<D:de::Deserializer<'de>>(self,d:D)->std::result::Result<(),D::Error>{d.deserialize_seq(self)}
}
impl<'de,T:de::Deserialize<'de>,F:FnMut(T)->Result<()>> Visitor<'de> for RecordsSeed<T,F>{
    type Value=();
    fn expecting(&self,f:&mut std::fmt::Formatter)->std::fmt::Result{f.write_str("bounded synchronization records")}
    /// Rows are staged immediately; coverage IDs retain their existing JSON representation.
    fn visit_seq<A:SeqAccess<'de>>(mut self,mut seq:A)->std::result::Result<(),A::Error>{
        let mut separator=0;
        loop{
            self.budget.set(Some(self.limit + separator));
            let record=seq.next_element::<T>();
            self.budget.set(None);
            let Some(record)=record? else{break;};
            (self.consume)(record).map_err(de::Error::custom)?;
            separator=1;
        }
        Ok(())
    }
}
/// Verifies the complete blob before publishing its private SQL staging database.
pub(crate) fn read_staged<T:de::DeserializeOwned>(storage:Arc<dyn RuntimeStorageHost>,path:&str,reference:&crate::RuntimeFileSyncStore::RuntimeFileSyncReference,root:&[&str])->Result<(T,Arc<SqlSnapshot>)>{
    let mut snapshot=SqlSnapshot::new(storage.clone())?;
    // This private temporary database is discarded on every decoding error.
    // One transaction avoids a filesystem commit for each decoded row.
    snapshot.store().executeBatch("BEGIN").map_err(|e|e.to_string())?;
    let budget=Rc::new(Counter::new(None));
    let reader=crate::SyncBlobIo::reader(storage.as_ref(),path,reference);
    let mut bounded=ParseBudget { inner:std::io::BufReader::with_capacity(64*1024,reader),row:budget.clone(),metadata:16*1024*1024 };
    let path=root.iter().copied().chain(["data","values"]).collect::<Vec<_>>();
    let mut deserializer=serde_json::Deserializer::from_reader(&mut bounded);
    let value=JsonSeed { snapshot:&mut snapshot,path:&path,budget }.deserialize(&mut deserializer).map_err(|e|e.to_string())?;
    deserializer.end().map_err(|e|e.to_string())?;
    drop(deserializer);
    crate::SyncBlobIo::verify_reader(bounded.inner.into_inner(),reference)?;
    let value=serde_json::from_value(value).map_err(|e|e.to_string())?;
    snapshot.store().executeBatch("COMMIT").map_err(|e|e.to_string())?;
    Ok((value,Arc::new(snapshot)))
}
pub(crate) fn validate_initialization(wire:&crate::SyncOperationStore::SyncOperation,mut original:crate::SyncOperationStore::SyncOperation,sql:Arc<SqlSnapshot>)->Result<super::compaction::Initialization>{
    let reference=RuntimeFileSyncStore::requiredBlob(wire)?.ok_or("Missing initialization blob")?;
    let payload=std::mem::replace(&mut original.payload,wire.payload.clone());
    if original!=*wire{return Err("Initialization blob differs from its envelope".into());}
    let mut initialization=<super::compaction::Initialization as serde::Deserialize>::deserialize(&payload["initialization"]).map_err(|e|e.to_string())?;
    let encrypted=payload["encrypted"].as_bool().ok_or("Missing initialization encryption flag")?;
    // Rehash the canonical stream below; this also rejects unknown or reordered metadata.
    drop(payload);
    initialization.data.sql=Some(sql);
    let origin=format!("~init:{}",super::digest(&(&wire.domain,Payload { initialization:&initialization,encrypted }))?);
    if wire.originDeviceId!=origin || wire.opId!=format!("{origin}:1") || wire.sequence!=1 || wire.schemaVersion!=1
        || wire.createdAt!=initialization.data.revision.as_ref().map_or(0,|r|r.createdAt)
        || wire.entityId!=initialization.data.owner.path || wire.semantics!=crate::SyncOperationStore::SyncOperationSemantics::Transaction
        || super::digest(&wire.with_payload(Payload { initialization:&initialization,encrypted }))?!=reference.contentHash {
        return Err("Invalid initialization transaction identity".into());
    }
    Ok(initialization)
}

struct ColumnReader<'a>{tx:&'a mut dyn operit_host_api::RuntimeSqliteTransaction,table:&'static str,column:&'static str,row:i64,offset:usize,length:usize}
impl Read for ColumnReader<'_>{
    fn read(&mut self,bytes:&mut [u8])->io::Result<usize>{
        let length=bytes.len().min(64*1024).min(self.length.saturating_sub(self.offset));
        if length==0{return Ok(0);}
        let data=self.tx.readColumnRange(self.table,self.column,self.row,self.offset,length).map_err(io::Error::other)?;
        if data.is_empty() || data.len()>length {return Err(io::Error::new(io::ErrorKind::UnexpectedEof,"Invalid SQLite column range"));}
        bytes[..data.len()].copy_from_slice(&data);self.offset+=data.len();Ok(data.len())
    }
}
fn store_column(files:&RuntimeFileSyncStore,tx:&mut SqliteTransaction<'_>,table:&'static str,column:&'static str,row:i64,expected:Option<&str>)->std::result::Result<crate::RuntimeFileSyncStore::RuntimeFileSyncReference,SqliteStoreError>{
    use sha2::{Digest,Sha256};
    let length=tx.raw().columnSize(table,column,row)?;
    let mut reader=ColumnReader { tx:tx.raw(),table,column,row,offset:0,length };
    let mut hash=Sha256::new();let mut bytes=vec![0;64*1024];
    loop {let n=reader.read(&mut bytes)?;if n==0{break;}hash.update(&bytes[..n]);}
    let content_hash=format!("{:x}",hash.finalize());
    if expected.is_some_and(|v|!v.is_empty() && v!=content_hash){return Err(fail("Stored SQL initializer fingerprint differs"));}
    let reference=crate::RuntimeFileSyncStore::RuntimeFileSyncReference {contentHash:content_hash,size:i64::try_from(length).map_err(fail)?};
    reader.offset=0;files.storeStream(&reference,&mut reader).map_err(fail)?;
    Ok(reference)
}
/// One-time migration reads old giant TEXT cells through SQLite's incremental BLOB API.
pub(crate) fn migrate_initialization(store:&SqliteStore)->std::result::Result<(),SqliteStoreError>{
    let Some(storage)=&store.storage else{return Ok(());};
    let files=RuntimeFileSyncStore::new(storage.clone(),"runtime/sync");
    store.transaction(|tx|{
        let row=tx.queryOne("SELECT i.id,c.fingerprint FROM _operit_transaction_initialization i LEFT JOIN _operit_initialization_metadata m ON m.id=i.id LEFT JOIN _operit_compacted c ON c.id=i.operation_id WHERE m.id IS NULL LIMIT 1",vec![])?;
        let Some(row)=row else{return Ok(());};
        let fingerprint=match row.values.get(1){Some(SqliteValue::Text(value))=>Some(value.as_str()),_=>None};
        let reference=store_column(&files,tx,"_operit_transaction_initialization","original",row.get(0)?,fingerprint)?;
        let (original,sql)=files.readStagedJson::<crate::SyncOperationStore::SyncOperation>(&reference,&["payload","initialization"]).map_err(fail)?;
        let mut wire=original.clone();wire.payload=serde_json::json!({"transactionBlob":reference});
        let initialization=validate_initialization(&wire,original,sql).map_err(fail)?;
        super::compaction::save_initialization(tx,&wire,&initialization.covered,&initialization.data)
    })
}
pub(crate) fn migrate_checkpoint(store:&SqliteStore,tx:&mut SqliteTransaction<'_>,row:i64,domain:&str)->std::result::Result<(),SqliteStoreError>{
    let files=RuntimeFileSyncStore::new(store.storage.clone().ok_or_else(||fail("SQL host cannot stage a checkpoint"))?,"runtime/sync");
    let reference=store_column(&files,tx,"_operit_transaction_checkpoint","snapshot",row,None)?;
    let (mut snapshot,sql)=files.readStagedJson::<super::Snapshot>(&reference,&[]).map_err(fail)?;
    snapshot.data.sql=Some(sql);
    let operation=super::compaction::Initialization::from_snapshot(&snapshot).operation(domain,false).map_err(fail)?;
    super::compaction::save_initialization(tx,&operation,&snapshot.covered,&snapshot.data)
}
