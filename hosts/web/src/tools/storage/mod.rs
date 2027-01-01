use js_sys::{Array, Uint8Array};
use operit_host_api::{
    HostResult, HostSecretStore, RuntimeSqliteConnection, RuntimeSqliteHost,
    RuntimeSqliteTransaction, RuntimeStorageEntry, RuntimeStorageHost, RuntimeStorageWriteHost,
    RuntimeStorageWriteSession, SqliteRow, SqliteValue,
};
use std::path::PathBuf;
use wasm_bindgen::prelude::*;

use crate::common::{
    bytes_to_js, call_secret_store, call_sqlite, call_storage, js_bool, js_i64, js_rows, js_string,
    js_usize, read_bool_property, read_i64_property, read_string_property, sqlite_params_to_js,
};

#[derive(Clone, Debug, Default)]
pub struct WebRuntimeStorageHost;

unsafe impl Send for WebRuntimeStorageHost {}
unsafe impl Sync for WebRuntimeStorageHost {}

impl WebRuntimeStorageHost {
    /// Returns the browser runtime data root.
    #[allow(non_snake_case)]
    pub fn defaultRuntimeRoot() -> PathBuf {
        PathBuf::from("runtime")
    }

    /// Returns the browser workspace collection root.
    #[allow(non_snake_case)]
    pub fn defaultWorkspaceRoot() -> PathBuf {
        PathBuf::from("workspaces")
    }

    /// Creates a browser runtime storage host.
    pub fn new() -> Self {
        Self
    }
}

impl RuntimeStorageHost for WebRuntimeStorageHost {
    /// Queue the command on the browser worker owning the OPFS handles.
    fn submitStorageTask(&self, name: &'static str, task: operit_host_api::HostRuntimePooledTask) -> operit_host_api::HostRuntimeTurnFuture {
        use operit_host_api::HostRuntimeTaskSchedulerHost;
        Box::pin(async move {
            let scheduler = crate::WebHostRuntimeTaskSchedulerHost::new();
            scheduler.waitForHostRuntimeDelay(0).await?;
            scheduler.scheduleHostRuntimePooledTask(name, None, task)
        })
    }

    /// Allow queued messages and timers to run before polling the next database page.
    fn yieldStorageTurn(&self) -> operit_host_api::HostRuntimeTurnFuture {
        use operit_host_api::HostRuntimeTaskSchedulerHost;
        crate::WebHostRuntimeTaskSchedulerHost::new().waitForHostRuntimeDelay(0)
    }

    /// Keeps device-local records and private workspaces on the destination.
    fn isSnapshotExcludedPath(&self, path: &str) -> bool {
        use operit_host_api::RuntimeStorageLayout::*;
        path == TERMINAL_PROFILES_PATH || path == RUNTIME_SYNC_LOCAL_DEVICE_ID_PATH
            || [LOCAL_WORKSPACES_DIR_PATH, RUNTIME_LINK_ACCESS_DIR_PATH, RUNTIME_SPACE_DIR_PATH]
                .iter().any(|root| std::path::Path::new(path).starts_with(root))
    }

    fn openWriteSession(&self, path: &str) -> HostResult<Option<Box<dyn operit_host_api::RuntimeStorageWriteSession>>> {
        Ok(Some(operit_host_api::RuntimeStorageWriteHost::createWriteSession(self, path)?))
    }

    fn openTransactionDatabase(&self, path: &str) -> operit_host_api::HostResult<Box<dyn operit_host_api::RuntimeSqliteConnection>> {
        RuntimeSqliteHost::openSqliteDatabase(self, path)
    }

    /// Opens an isolated reader that tracks published browser database images.
    fn openTransactionReader(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        WebRuntimeSqliteConnection::open(path, true)
    }

    fn runtimeRootDir(&self) -> Option<PathBuf> {
        Some(Self::defaultRuntimeRoot())
    }

    fn workspaceRootDir(&self) -> Option<PathBuf> {
        Some(Self::defaultWorkspaceRoot())
    }

    fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        let value = call_storage("readBytes", &[JsValue::from_str(path)])?;
        Ok(Uint8Array::new(&value).to_vec())
    }

    /// Reads one bounded byte range from worker-owned OPFS runtime storage.
    fn readBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
        let offset = i64::try_from(offset).map_err(|_| {
            operit_host_api::HostError::new("runtime storage offset does not fit i64")
        })?;
        let length = i64::try_from(length).map_err(|_| {
            operit_host_api::HostError::new("runtime storage length does not fit i64")
        })?;
        let value = call_storage(
            "readBytesRange",
            &[
                JsValue::from_str(path),
                JsValue::from_f64(offset as f64),
                JsValue::from_f64(length as f64),
            ],
        )?;
        Ok(Uint8Array::new(&value).to_vec())
    }

    fn writeBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        call_storage(
            "writeBytes",
            &[JsValue::from_str(path), bytes_to_js(content)],
        )?;
        Ok(())
    }

    /// The worker flushes the new OPFS record before publishing its index entry.
    /// Reads worker-owned logical file metadata without copying OPFS bytes.
    fn modifiedAt(&self, path: &str) -> HostResult<i64> {
        js_i64(call_storage("modifiedAt", &[JsValue::from_str(path)])?, "runtimeStorage.modifiedAt")
    }
    /// Restores the source timestamp in the worker's persistent file index.
    fn setModifiedAt(&self, path: &str, modifiedAt: i64) -> HostResult<()> {
        call_storage("setModifiedAt", &[JsValue::from_str(path), JsValue::from_f64(modifiedAt as f64)])?;
        Ok(())
    }

    fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.writeBytes(path, content)
    }

    /// Transfers the existing OPFS extent into the published namespace.
    fn publishFile(&self, source: &str, target: &str) -> HostResult<()> {
        call_storage("publishFile", &[source.into(), target.into()])?;
        Ok(())
    }

    /// Appends bytes to worker-owned OPFS runtime storage.
    fn appendBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        call_storage(
            "appendBytes",
            &[JsValue::from_str(path), bytes_to_js(content)],
        )?;
        Ok(())
    }

    /// Flushes the worker-owned OPFS data and index without copying the record.
    fn flushFile(&self, path: &str) -> HostResult<()> {
        call_storage("flushFile", &[JsValue::from_str(path)])?;
        Ok(())
    }

    fn delete(&self, path: &str, recursive: bool) -> HostResult<()> {
        call_storage(
            "delete",
            &[JsValue::from_str(path), JsValue::from_bool(recursive)],
        )?;
        Ok(())
    }

    fn exists(&self, path: &str) -> HostResult<bool> {
        js_bool(
            call_storage("exists", &[JsValue::from_str(path)])?,
            "runtimeStorage.exists",
        )
    }

    fn list(&self, prefix: &str) -> HostResult<Vec<RuntimeStorageEntry>> {
        let value = call_storage("list", &[JsValue::from_str(prefix)])?;
        let array = Array::from(&value);
        let mut entries = Vec::new();
        for index in 0..array.length() {
            let entry = array.get(index);
            entries.push(RuntimeStorageEntry {
                path: read_string_property(&entry, "path")?,
                isDirectory: read_bool_property(&entry, "isDirectory")?,
                size: read_i64_property(&entry, "size")?,
            });
        }
        Ok(entries)
    }
}

/// Writes one Web runtime storage file through a worker-owned OPFS session.
struct WebRuntimeStorageWriteSession {
    sessionId: String,
}

unsafe impl Send for WebRuntimeStorageWriteSession {}

impl RuntimeStorageWriteSession for WebRuntimeStorageWriteSession {
    /// Appends one chunk to the worker-owned pending storage file.
    fn writeChunk(&mut self, chunk: &[u8]) -> HostResult<()> {
        call_storage(
            "writeSessionChunk",
            &[JsValue::from_str(&self.sessionId), bytes_to_js(chunk)],
        )?;
        Ok(())
    }

    /// Publishes the completed worker-owned storage file.
    fn commit(self: Box<Self>) -> HostResult<()> {
        call_storage("commitWriteSession", &[JsValue::from_str(&self.sessionId)])?;
        Ok(())
    }

    /// Discards the incomplete worker-owned storage file.
    fn discard(self: Box<Self>) -> HostResult<()> {
        call_storage("discardWriteSession", &[JsValue::from_str(&self.sessionId)])?;
        Ok(())
    }
}

impl RuntimeStorageWriteHost for WebRuntimeStorageHost {
    /// Creates one worker-owned sequential runtime storage write session.
    fn createWriteSession(&self, path: &str) -> HostResult<Box<dyn RuntimeStorageWriteSession>> {
        let value = call_storage("createWriteSession", &[JsValue::from_str(path)])?;
        Ok(Box::new(WebRuntimeStorageWriteSession {
            sessionId: js_string(value, "runtimeStorage.createWriteSession")?,
        }))
    }
}

impl HostSecretStore for WebRuntimeStorageHost {
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
        let value = call_secret_store("readSecret", &[JsValue::from_str(key)])?;
        if value.is_null() || value.is_undefined() {
            return Ok(None);
        }
        Ok(Some(Uint8Array::new(&value).to_vec()))
    }

    fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()> {
        call_secret_store(
            "writeSecret",
            &[JsValue::from_str(key), bytes_to_js(content)],
        )?;
        Ok(())
    }

    fn deleteSecret(&self, key: &str) -> HostResult<()> {
        call_secret_store("deleteSecret", &[JsValue::from_str(key)])?;
        Ok(())
    }
}

impl RuntimeSqliteHost for WebRuntimeStorageHost {
    fn runtimeStorage(&self)->Option<std::sync::Arc<dyn RuntimeStorageHost>> { Some(std::sync::Arc::new(self.clone())) }
    fn openSqliteDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        WebRuntimeSqliteConnection::open(path, false)
    }

    /// Each sql.js commit publishes a complete database image on this worker.
    fn backupSqliteDatabase(&self, source: &str, destination: &str) -> HostResult<()> {
        let image = call_storage("readBytes", &[JsValue::from_str(source)])?;
        call_storage("writeBytes", &[JsValue::from_str(destination), image])?;
        Ok(())
    }
}

struct WebRuntimeSqliteConnection {
    id: String,
}

impl Drop for WebRuntimeSqliteConnection {
    /// Releases worker-owned SQLite memory when staged snapshot connections leave scope.
    fn drop(&mut self) {
        if let Err(error) = call_sqlite("close", &[JsValue::from_str(&self.id)]) {
            eprintln!("Failed to close browser SQLite connection: {error}");
        }
    }
}

// Connection and transaction calls share the same bridge conversion and bounded query fallback.
macro_rules! sqlite_access {
    ($execute:literal, $query:literal, $rowid:literal) => {
    // Byte-oriented SQL reads preserve old TEXT checkpoints on hosts without SQLite's BLOB API.
    fn columnSize(&mut self, table:&str, column:&str, row:i64)->HostResult<usize> {
        let sql=format!("SELECT length(CAST(\"{}\" AS BLOB)) FROM \"{}\" WHERE rowid=?1",column.replace('"',"\"\""),table.replace('"',"\"\""));
        let rows=self.query(&sql,vec![SqliteValue::Integer(row)])?;
        usize::try_from(rows.first().ok_or_else(||operit_host_api::HostError::new("Missing SQLite column row"))?.valueAt(0)?.asI64()?).map_err(|e|operit_host_api::HostError::new(e.to_string()))
    }
    fn readColumnRange(&mut self, table:&str, column:&str, row:i64, offset:usize, length:usize)->HostResult<Vec<u8>> {
        let start=i64::try_from(offset).ok().and_then(|v|v.checked_add(1)).ok_or_else(||operit_host_api::HostError::new("SQLite column offset exceeds i64"))?;
        let sql=format!("SELECT substr(CAST(\"{}\" AS BLOB),?2,?3) FROM \"{}\" WHERE rowid=?1",column.replace('"',"\"\""),table.replace('"',"\"\""));
        let rows=self.query(&sql,vec![SqliteValue::Integer(row),SqliteValue::Integer(start),SqliteValue::Integer(length.min(64*1024) as i64)])?;
        match rows.into_iter().next().and_then(|row|row.values.into_iter().next()) { Some(SqliteValue::Blob(bytes))=>Ok(bytes),_=>Err(operit_host_api::HostError::new("Missing SQLite column bytes")) }
    }

    fn execute(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<usize> {
        let value = call_sqlite(
            $execute,
            &[
                JsValue::from_str(&self.id),
                JsValue::from_str(sql),
                sqlite_params_to_js(params),
            ],
        )?;
        js_usize(value, $execute)
    }

    fn query(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<Vec<SqliteRow>> {
        let value = call_sqlite(
            $query,
            &[
                JsValue::from_str(&self.id),
                JsValue::from_str(sql),
                sqlite_params_to_js(params),
            ],
        )?;
        js_rows(value)
    }

    fn lastInsertRowId(&self) -> HostResult<i64> {
        let value = call_sqlite($rowid, &[JsValue::from_str(&self.id)])?;
        js_i64(value, $rowid)
    }

    };
}

impl RuntimeSqliteConnection for WebRuntimeSqliteConnection {
    fn executeBatch(&mut self, sql: &str) -> HostResult<()> {
        call_sqlite(
            "executeBatch",
            &[JsValue::from_str(&self.id), JsValue::from_str(sql)],
        )?;
        Ok(())
    }

    sqlite_access!("execute", "query", "lastInsertRowId");

    /// Read snapshots do not reserve a writer or export the browser database.
    fn beginReadTransaction(&mut self) -> HostResult<Box<dyn RuntimeSqliteTransaction + Send + '_>> {
        Ok(Box::new(self.begin(true)?))
    }

    /// Reserve the writer for read-modify-write operations.
    fn beginTransaction(&mut self) -> HostResult<Box<dyn RuntimeSqliteTransaction + '_>> {
        Ok(Box::new(self.begin(false)?))
    }
}

impl WebRuntimeSqliteConnection {
    /// Opens a writer or a committed-image reader in the SQLite bridge.
    fn open(path: &str, read_only: bool) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        let id = call_sqlite("open", &[JsValue::from_str(path), JsValue::from_bool(read_only)])?;
        Ok(Box::new(Self { id: js_string(id, "sqlite.open")? }))
    }

    /// Uses the same transaction handle for incremental reads and ordinary SQL.
    fn begin(&mut self, read_only: bool) -> HostResult<WebRuntimeSqliteTransaction> {
        let id = call_sqlite("beginTransaction", &[JsValue::from_str(&self.id), JsValue::from_bool(read_only)])?;
        Ok(WebRuntimeSqliteTransaction {
            id: js_string(id, "sqlite.beginTransaction")?,
            rollback_on_drop: read_only,
        })
    }
}

struct WebRuntimeSqliteTransaction {
    id: String,
    rollback_on_drop: bool,
}

impl Drop for WebRuntimeSqliteTransaction {
    /// Rolls back a read snapshot when its owner is cancelled.
    fn drop(&mut self) {
        if self.rollback_on_drop {
            if let Err(error) = call_sqlite("rollbackTransaction", &[JsValue::from_str(&self.id)]) {
                eprintln!("Failed to roll back browser SQLite read snapshot: {error}");
            }
        }
    }
}

impl RuntimeSqliteTransaction for WebRuntimeSqliteTransaction {
    sqlite_access!("transactionExecute", "transactionQuery", "transactionLastInsertRowId");

    /// Lets the bridge finalize the handle, including rollback on a rejected commit.
    fn commit(mut self: Box<Self>) -> HostResult<()> {
        self.rollback_on_drop = false;
        call_sqlite("commitTransaction", &[JsValue::from_str(&self.id)])?;
        Ok(())
    }

    /// Aborts the exact browser transaction through the registered JavaScript SQLite host.
    fn rollback(mut self: Box<Self>) -> HostResult<()> {
        call_sqlite("rollbackTransaction", &[JsValue::from_str(&self.id)])?;
        self.rollback_on_drop = false;
        Ok(())
    }
}
