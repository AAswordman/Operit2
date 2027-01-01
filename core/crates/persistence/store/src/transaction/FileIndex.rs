//! Live files back content hashes; only received or otherwise unmaterialized bytes need a blob.
use super::journal::{Journal, text};
use crate::SyncBlobIo::{RuntimeFileSyncReference, validateBlobReference};
use crate::SyncOperationStore::{SyncOperation, SyncOperationStoreError as Error};
use operit_host_api::{RuntimeSqliteTransaction, RuntimeStorageHost, SqliteValue};
use std::collections::BTreeSet;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sync_blob_leases(hash TEXT PRIMARY KEY,expires_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sync_file_sources(path TEXT PRIMARY KEY, hash TEXT NOT NULL, size INTEGER NOT NULL, modified_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS sync_file_hash ON sync_file_sources(hash);
CREATE TABLE IF NOT EXISTS sync_file_garbage(hash TEXT PRIMARY KEY, after_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sync_blob_references(hash TEXT NOT NULL, operation_id TEXT NOT NULL, PRIMARY KEY(hash,operation_id));
CREATE INDEX IF NOT EXISTS sync_blob_operations ON sync_blob_references(operation_id);
CREATE TABLE IF NOT EXISTS sync_owner_blob_references(hash TEXT NOT NULL,path TEXT NOT NULL,PRIMARY KEY(hash,path));
CREATE TABLE IF NOT EXISTS preference_value_blobs(path TEXT NOT NULL,key TEXT NOT NULL,hash TEXT NOT NULL,PRIMARY KEY(path,key,hash));
CREATE TRIGGER IF NOT EXISTS preference_value_blobs_delete AFTER DELETE ON transaction_owners BEGIN
 DELETE FROM preference_value_blobs WHERE path=old.path;
END;";
// Allow a page already exported to finish transferring before its old source is collected.
const TRANSFER_GRACE_MS: i64 = 10 * 60 * 1000;

#[derive(Clone)]
pub(crate) struct FileSource {
    pub path: String,
    pub reference: RuntimeFileSyncReference,
    pub modified_at: i64,
}

impl FileSource {
    /// Metadata changes require content verification, not rejection of identical bytes.
    pub fn current(&self, host: &dyn RuntimeStorageHost) -> Result<bool, Error> {
        crate::RuntimeFileSyncStore::requireSpaceFile(&self.path).map_err(Error::Message)?;
        if !operit_util::FileUtils::FileUtils::isPortableFilePath(&self.path) || !host.exists(&self.path)? { return Ok(false); }
        let observed = Self { modified_at: host.modifiedAt(&self.path)?, ..self.clone() };
        Ok(observed.modified_at == self.modified_at || verify_source(host, &observed)?)
    }
}

impl Journal {
    /// Retires legacy incompatible paths once; new originals are classified at insertion.
    pub(crate) fn retire_nonportable_files(&mut self) -> Result<(), Error> {
        if !self.0.query("SELECT 1 FROM journal_meta WHERE key='portable_file_admission'", vec![])?.is_empty() { return Ok(()); }
        self.transaction(|tx| {
            let paths = tx.query("SELECT DISTINCT target FROM originals WHERE domain='runtime_file'", vec![])?;
            for row in paths {
                let path = row.valueAt(0)?.asString()?;
                if operit_util::FileUtils::FileUtils::isPortableFilePath(&path) { continue; }
                let ids = tx.query("SELECT id FROM originals WHERE domain='runtime_file' AND target=?1", vec![text(&path)])?
                    .iter().map(|row| row.valueAt(0)?.asString()).collect::<Result<Vec<_>, _>>()?;
                Self::retire_ids(tx, ids)?;
                for table in ["transaction_files", "transaction_owners", "sync_file_sources", "sync_owner_blob_references"] {
                    tx.execute(&format!("DELETE FROM {table} WHERE path=?1"), vec![text(&path)])?;
                }
            }
            tx.execute("INSERT INTO journal_meta VALUES('portable_file_admission','1')", vec![])?;
            Ok(())
        })
    }

    /// Only materialized files with no pending replay can originate external edits.
    pub(crate) fn tracked_file_sources(&mut self) -> Result<Vec<FileSource>, Error> {
        self.0.query("SELECT path,hash,size,modified_at FROM sync_file_sources s
            WHERE NOT EXISTS (SELECT 1 FROM originals o JOIN journal_work w ON w.id=o.id
                WHERE o.domain='runtime_file' AND o.target=s.path)", vec![])?
            .iter().map(|row| Ok(FileSource { path: row.valueAt(0)?.asString()?,
                reference: RuntimeFileSyncReference { contentHash: row.valueAt(1)?.asString()?, size: row.valueAt(2)?.asI64()? },
                modified_at: row.valueAt(3)?.asI64()? })).collect()
    }

    pub(crate) fn file_sources(&mut self, hash: &str) -> Result<Vec<FileSource>, Error> {
        self.0.query("SELECT path,size,modified_at FROM sync_file_sources WHERE hash=?1", vec![text(hash)])?
            .iter().map(|row| Ok(FileSource { path: row.valueAt(0)?.asString()?,
                reference: RuntimeFileSyncReference { contentHash: hash.into(), size: row.valueAt(1)?.asI64()? },
                modified_at: row.valueAt(2)?.asI64()? })).collect()
    }

    pub(crate) fn index_file(tx: &mut dyn RuntimeSqliteTransaction, source: &FileSource) -> Result<(), Error> {
        validateBlobReference(&source.reference).map_err(Error::Message)?;
        tx.execute("INSERT INTO sync_file_sources VALUES(?1,?2,?3,?4) ON CONFLICT(path) DO UPDATE SET hash=excluded.hash,size=excluded.size,modified_at=excluded.modified_at",
            vec![text(&source.path), text(&source.reference.contentHash), SqliteValue::Integer(source.reference.size), SqliteValue::Integer(source.modified_at)])?;
        tx.execute("INSERT OR IGNORE INTO sync_file_garbage VALUES(?1,0)", vec![text(&source.reference.contentHash)])?;
        Ok(())
    }

    pub(crate) fn unindex_file(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<(), Error> {
        tx.execute("DELETE FROM sync_file_sources WHERE path=?1", vec![text(path)])?;
        Ok(())
    }

    /// Complete replacement states cover older completed originals, never pending reception.
    pub(crate) fn compact_file(tx: &mut dyn RuntimeSqliteTransaction, operation: &SyncOperation) -> Result<(), Error> {
        if !crate::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState(operation) { return Ok(()); }
        Self::retire_superseded_files(tx, &operation.entityId)
    }

    /// Keep the highest applied revision regardless of arrival order, including tombstones.
    fn retire_superseded_files(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<(), Error> {
        let rows = tx.query(
            "SELECT id FROM applied_originals WHERE domain='runtime_file' AND target=?1
                AND json_extract(original,'$.entityType')='file'
                AND json_extract(original,'$.semantics')='entity_state'
                AND json_extract(original,'$.operation') IN ('upsert','delete')
             ORDER BY business_time DESC, origin DESC, sequence DESC LIMIT -1 OFFSET 1",
            vec![text(path)],
        )?;
        let ids = rows.iter().map(|row| row.valueAt(0)?.asString()).collect::<Result<Vec<_>, _>>()?;
        Self::retire_ids(tx, ids)
    }

    /// Older journals could retain late arrivals even after a newer file was applied.
    fn migrate_file_winners(&mut self) -> Result<(), Error> {
        if !self.0.query("SELECT 1 FROM journal_meta WHERE key='file_winners'", vec![])?.is_empty() {
            return Ok(());
        }
        self.transaction(|tx| {
            let paths = tx.query("SELECT target FROM applied_originals WHERE domain='runtime_file'
                GROUP BY target HAVING count(*) > 1", vec![])?;
            for row in paths {
                Self::retire_superseded_files(tx, &row.valueAt(0)?.asString()?)?;
            }
            tx.execute("INSERT INTO journal_meta VALUES('file_winners','1')", vec![])?;
            Ok(())
        })
    }

    /// Publish a local content pointer in the same SQL commit as its immutable operation.
    pub(crate) fn publish_file(tx: &mut dyn RuntimeSqliteTransaction, operation: &SyncOperation) -> Result<(), Error> {
        if !crate::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState(operation) { return Ok(()); }
        if operation.operation == "delete" { Self::unindex_file(tx, &operation.entityId)?; }
        else {
            // Older payload formats stay readable through their original carrier.
            let Ok(snapshot) = serde_json::from_value::<crate::RuntimeFileSyncStore::RuntimeFileSnapshot>(operation.payload.clone()) else { return Ok(()); };
            if let Some(modified_at) = snapshot.modifiedAt {
                Self::index_file(tx, &FileSource { path: operation.entityId.clone(), reference: snapshot.reference, modified_at })?;
            }
        }
        Self::compact_file(tx, operation)
    }

    /// Include live metadata even when the file body has not been downloaded.
    pub(crate) fn live_file_paths(&mut self, directory: &str) -> Result<BTreeSet<String>, Error> {
        self.0.query("SELECT target FROM applied_originals a WHERE domain='runtime_file'
            AND target>=?1 AND target<?2 AND json_extract(original,'$.operation')='upsert'
            AND NOT EXISTS(SELECT 1 FROM applied_originals b WHERE b.domain=a.domain AND b.target=a.target
                AND (b.business_time,b.origin,b.sequence)>(a.business_time,a.origin,a.sequence))",
            vec![text(&format!("{directory}/")), text(&format!("{directory}0"))])?.into_iter()
            .map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
    }

    /// Upgrade old snapshots once. Validate the live winner before discarding any of its copies.
    pub(crate) fn migrate_file_index(&mut self, host: &dyn RuntimeStorageHost) -> Result<(), Error> {
        self.initialize_live_file_index(host)?;
        self.migrate_file_winners()
    }

    /// Index legacy references and queue their carriers before any originals are retired.
    fn initialize_live_file_index(&mut self, host: &dyn RuntimeStorageHost) -> Result<(), Error> {
        if !self.0.query("SELECT 1 FROM journal_meta WHERE key='live_file_index'", vec![])?.is_empty() { return Ok(()); }
        self.transaction(|tx| {
            tx.execute("INSERT OR IGNORE INTO sync_blob_references SELECT j.value,o.id FROM originals o,json_tree(o.original) j
                WHERE j.key='contentHash' AND j.type='text' AND length(j.value)=64", vec![])?;
            tx.execute("INSERT OR IGNORE INTO sync_owner_blob_references SELECT j.value,o.path FROM transaction_owners o,json_tree(o.state) j
                WHERE j.key='contentHash' AND j.type='text' AND length(j.value)=64", vec![])?;
            tx.execute("INSERT OR IGNORE INTO sync_owner_blob_references SELECT hash,path FROM preference_value_blobs", vec![])?;
            tx.execute("INSERT OR IGNORE INTO sync_file_garbage SELECT json_extract(original,'$.payload.contentHash'),0 FROM originals
                WHERE domain='runtime_file' AND json_type(original,'$.payload.contentHash')='text'", vec![])?;
            Ok(())
        })?;
        // Select one small replacement header per file, without loading historical content.
        let rows = self.0.query("SELECT original FROM applied_originals a WHERE domain='runtime_file'
            AND NOT EXISTS(SELECT 1 FROM applied_originals b WHERE b.domain=a.domain AND b.target=a.target
                AND (b.business_time,b.origin,b.sequence)>(a.business_time,a.origin,a.sequence))", vec![])?;
        for row in rows {
            let operation: SyncOperation = serde_json::from_str(&row.valueAt(0)?.asString()?)?;
            if !crate::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState(&operation) { continue; }
            if operation.operation == "delete" {
                self.transaction(|tx| Self::compact_file(tx, &operation))?;
            } else {
                let Ok(snapshot) = serde_json::from_value::<crate::RuntimeFileSyncStore::RuntimeFileSnapshot>(operation.payload.clone()) else { continue; };
                // Permission failures or external edits retain the old blob until the scanner publishes them.
                if let Ok(modified_at) = host.modifiedAt(&operation.entityId) {
                    let source = FileSource { path: operation.entityId.clone(), reference: snapshot.reference, modified_at };
                    if verify_source(host, &source).unwrap_or(false) {
                        self.transaction(|tx| { Self::index_file(tx, &source)?; Self::compact_file(tx, &operation) })?;
                    }
                }
            }
        }
        self.0.execute("INSERT INTO journal_meta VALUES('live_file_index','1')", vec![])?;
        Ok(())
    }

    /// Mark durable owner references before sweeping historical blobs; transfers hold renewable leases.
    pub(crate) fn collect_blobs(&mut self, host: &dyn RuntimeStorageHost, root: &str, now: i64, sql_paths: Option<&[String]>) -> Result<(), Error> {
        super::sql_snapshot::prune_staging(host, root)?;
        let inventory = format!("{root}/workspace_inventory.json");
        let mut workspace = BTreeSet::new();
        if host.exists(&inventory)? {
            fn hashes(value: &serde_json::Value, result: &mut BTreeSet<String>) {
                match value {
                    serde_json::Value::Object(fields) => for (key, value) in fields {
                        if key == "contentHash" { if let Some(hash) = value.as_str() { result.insert(hash.into()); } }
                        else { hashes(value, result); }
                    },
                    serde_json::Value::Array(items) => for item in items { hashes(item, result); },
                    _ => (),
                }
            }
            hashes(&serde_json::from_slice(&host.readBytes(&inventory)?)?, &mut workspace);
        }
        // Keep the resume window for partial uploads even after the last peer disconnects.
        let before = now.saturating_sub(86_400_000).saturating_mul(1000);
        // Virtual directories have no timestamps. A live transfer lease protects its entire prefix.
        'uploads: for entry in host.list(&format!("{root}/partial"))?.into_iter().filter(|e| e.isDirectory) {
            let Some((hash, _)) = entry.path.rsplit('/').next().and_then(|name| name.split_once('-')) else { continue };
            if crate::SyncBlobIo::validateContentHash(hash).is_err() { continue; }
            if !self.0.query("SELECT 1 FROM sync_blob_leases WHERE hash=?1 AND expires_ms>?2",
                vec![text(hash), SqliteValue::Integer(now)])?.is_empty() { continue; }
            for block in host.list(&entry.path)? {
                if block.isDirectory || host.modifiedAt(&block.path)? >= before {
                    continue 'uploads;
                }
            }
            host.delete(&entry.path, true)?;
        }
        if let Some(paths) = sql_paths {
            let mut roots = Vec::new();
            for path in paths {
                if !host.exists(path)? { continue; }
                let mut database = host.openTransactionDatabase(path)?;
                database.executeBatch("PRAGMA busy_timeout=0")?;
                for (table,column) in [("_operit_transaction_initialization","original"),("_operit_chat_blocks","refs"),("_operit_log","payload"),("_operit_transaction_checkpoint","snapshot")] {
                    if database.query("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",vec![text(table)])?.is_empty() { continue; }
                    for row in database.query(&format!("SELECT DISTINCT j.value FROM {table} s,json_tree(s.{column}) j WHERE j.key='contentHash' AND j.type='text' AND length(j.value)=64"),vec![])? {
                        roots.push((path.clone(),row.valueAt(0)?.asString()?));
                    }
                }
            }
            let blobs = host.listAndPruneWrites(&format!("{root}/blobs"), before)?;
            self.transaction(|tx| {
                tx.execute("DELETE FROM sync_owner_blob_references WHERE path LIKE 'sql:%'",vec![])?;
                for (path,hash) in roots {
                    tx.execute("INSERT OR IGNORE INTO sync_owner_blob_references VALUES(?1,?2)",vec![text(&hash),text(&format!("sql:{path}"))])?;
                }
                // Also covers users who migrated before blob reclamation existed.
                for entry in blobs {
                    let hash = entry.path.rsplit('/').next().unwrap_or_default();
                    if entry.isDirectory || crate::SyncBlobIo::validateContentHash(hash).is_err() { continue; }
                    let after = host.modifiedAt(&entry.path)? / 1000 + TRANSFER_GRACE_MS;
                    tx.execute("INSERT OR IGNORE INTO sync_file_garbage VALUES(?1,?2)",vec![text(hash),SqliteValue::Integer(after)])?;
                }
                Ok(())
            })?;
        }
        let candidates = self.0.query("SELECT hash FROM sync_file_garbage g WHERE after_ms<=?1
            AND hash NOT IN (SELECT hash FROM sync_blob_leases WHERE expires_ms>?1)
            AND NOT EXISTS (SELECT 1 FROM sync_blob_references r JOIN originals o ON o.id=r.operation_id
                WHERE r.hash=g.hash AND (o.domain<>'runtime_file' OR EXISTS(SELECT 1 FROM journal_work WHERE id=o.id)) UNION ALL
                SELECT 1 FROM sync_owner_blob_references WHERE hash=g.hash)", vec![SqliteValue::Integer(now)])?;
        let started = operit_host_api::TimeUtils::tryCurrentTimeMillis().map_err(Error::Message)?;
        let mut removed = Vec::new();
        for row in candidates {
            if operit_host_api::TimeUtils::tryCurrentTimeMillis().map_err(Error::Message)?.saturating_sub(started) >= 1000 { break; }
            let hash = row.valueAt(0)?.asString()?;
            crate::SyncBlobIo::validateContentHash(&hash).map_err(Error::Message)?;
            if workspace.contains(&hash) { continue; }
            let referenced = !self.0.query("SELECT 1 FROM sync_blob_references r JOIN originals o ON o.id=r.operation_id WHERE r.hash=?1 LIMIT 1", vec![text(&hash)])?.is_empty();
            if referenced && !self.file_sources(&hash)?.iter().any(|source|source.current(host).unwrap_or(false)) { continue; }
            let path = format!("{root}/blobs/{hash}");
            if host.exists(&path)? { host.delete(&path, false)?; }
            removed.push(hash);
        }
        self.transaction(|tx| {
            for hash in removed { tx.execute("DELETE FROM sync_file_garbage WHERE hash=?1",vec![text(&hash)])?; }
            tx.execute("DELETE FROM sync_blob_leases WHERE expires_ms<=?1",vec![SqliteValue::Integer(now)])?;
            Ok(())
        })?;
        crate::SqliteMaintenance::reclaim(self.0.as_mut())?;
        // Publish reclaimed pages to the main file without waiting for readers.
        self.0.executeBatch("PRAGMA wal_checkpoint(PASSIVE)")?;
        Ok(())
    }

    /// Pin the entire page with one durable write. An already active page only needs a read.
    pub(crate) fn lease_blobs(&mut self, hashes: &[&str]) -> Result<(), Error> {
        if hashes.is_empty() { return Ok(()); }
        let expires = operit_host_api::TimeUtils::tryCurrentTimeMillis().map_err(Error::Message)? + TRANSFER_GRACE_MS;
        let hashes = SqliteValue::Text(serde_json::to_string(hashes)?);
        if self.0.query("SELECT 1 FROM json_each(?1) j WHERE NOT EXISTS (
                SELECT 1 FROM sync_blob_leases WHERE hash=j.value AND expires_ms>=?2) LIMIT 1",
            vec![hashes.clone(),SqliteValue::Integer(expires-60000)])?.is_empty() { return Ok(()); }
        self.0.execute("INSERT INTO sync_blob_leases SELECT value,?2 FROM json_each(?1) WHERE true
            ON CONFLICT(hash) DO UPDATE SET expires_ms=excluded.expires_ms WHERE expires_ms<?2-60000",
            vec![hashes,SqliteValue::Integer(expires)])?;
        Ok(())
    }

    pub(crate) fn index_blob_references(tx: &mut dyn RuntimeSqliteTransaction, id: &str) -> Result<(), Error> {
        tx.execute("DELETE FROM sync_blob_references WHERE operation_id=?1", vec![text(id)])?;
        tx.execute("INSERT OR IGNORE INTO sync_blob_references SELECT j.value,o.id FROM originals o,json_tree(o.original) j
            WHERE o.id=?1 AND j.key='contentHash' AND j.type='text' AND length(j.value)=64", vec![text(id)])?;
        Ok(())
    }

    /// Updates blob evidence only for the business value changed by this transaction.
    pub(crate) fn index_preference_value(tx: &mut dyn RuntimeSqliteTransaction, path: &str, key: &str) -> Result<(), Error> {
        tx.execute("DELETE FROM preference_value_blobs WHERE path=?1 AND key=?2", vec![text(path), text(key)])?;
        tx.execute("INSERT OR IGNORE INTO preference_value_blobs SELECT v.path,v.key,j.value FROM preference_values v,json_tree(v.value) j
            WHERE v.path=?1 AND v.key=?2 AND j.key='contentHash' AND j.type='text' AND length(j.value)=64", vec![text(path), text(key)])?;
        Ok(())
    }

    /// Publishes the owner's reference set from its relational value index.
    pub(crate) fn index_owner_blobs(tx: &mut dyn RuntimeSqliteTransaction, path: &str) -> Result<(), Error> {
        tx.execute("DELETE FROM sync_owner_blob_references WHERE path=?1", vec![text(path)])?;
        tx.execute("INSERT OR IGNORE INTO sync_owner_blob_references SELECT hash,path FROM preference_value_blobs WHERE path=?1", vec![text(path)])?;
        Ok(())
    }

    pub(crate) fn queue_file_blob(tx: &mut dyn RuntimeSqliteTransaction, id: &str) -> Result<(), Error> {
        let after = operit_host_api::TimeUtils::tryCurrentTimeMillis().map_err(Error::Message)? + TRANSFER_GRACE_MS;
        tx.execute("INSERT OR IGNORE INTO sync_file_garbage SELECT json_extract(original,'$.payload.contentHash'),?2
            FROM originals WHERE id=?1 AND domain='runtime_file' AND json_type(original,'$.payload.contentHash')='text'", vec![text(id), SqliteValue::Integer(after)])?;
        Ok(())
    }
}

/// Hashes a stable live file without retaining its contents in memory.
fn verify_source(host: &dyn RuntimeStorageHost, source: &FileSource) -> Result<bool, Error> {
    use sha2::{Digest, Sha256};
    validateBlobReference(&source.reference).map_err(Error::Message)?;
    let mut digest = Sha256::new();
    let mut offset = 0;
    loop {
        let remaining = source.reference.size as u64 - offset;
        let bytes = host.readBytesRange(&source.path, offset, (remaining + 1).min(64 * 1024) as usize)?;
        if bytes.is_empty() { break; }
        if bytes.len() as u64 > remaining { return Ok(false); }
        offset += bytes.len() as u64;
        digest.update(&bytes);
    }
    Ok(offset == source.reference.size as u64 && format!("{:x}",digest.finalize()) == source.reference.contentHash
        && host.modifiedAt(&source.path)? == source.modified_at)
}
