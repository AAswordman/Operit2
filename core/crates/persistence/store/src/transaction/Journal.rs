//! The production carrier for immutable originals, pending work and durable receipts.
use operit_host_api::{RuntimeSqliteConnection, RuntimeSqliteTransaction, RuntimeStorageHost, SqliteValue};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

use crate::LegacyTransactionImport::JournalRecord;
use super::Revision;
use crate::SyncOperationStore::{SyncOperation, SyncOperationStoreError as Error, SyncReceipt};

pub(crate) struct Journal(pub(super) Box<dyn RuntimeSqliteConnection>);

// Direct appends and recoverable preference edits share a durable identity floor.
const AUTHOR_SEQUENCE_HIGH_WATER_SQL: &str = "SELECT MAX(
    COALESCE((SELECT sequence FROM transaction_authors WHERE origin=?1),0),
    COALESCE((SELECT MAX(sequence) FROM originals WHERE origin=?1),0),
    COALESCE((SELECT MAX(sequence) FROM _operit_compacted WHERE origin=?1),0),
    COALESCE((SELECT MAX(last) FROM legacy_receipts WHERE origin=?1),0))";

/// Only payloads with a contentHash field can contribute a reference to the blob index.
#[cfg(feature = "full")]
fn has_blob_key(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.contains_key("contentHash") || fields.values().any(has_blob_key),
        serde_json::Value::Array(items) => items.iter().any(has_blob_key),
        _ => false,
    }
}

/// Immutable bytes prepared before admission to the journal writer.
pub(crate) struct PreparedOriginal {
    fingerprint: String,
    body: String,
    #[cfg(feature = "full")]
    references: bool,
}

impl Journal {
    /// Opens the ledger and upgrades old files to incremental page reclamation once.
    pub(crate) fn open(host: &dyn RuntimeStorageHost, root: &str) -> Result<Self, Error> {
        let mut connection = host.openTransactionDatabase(&format!("{root}/transactions.sqlite"))?;
        // Avoid probing a rollback journal for each selected original. Keep each commit durable.
        // Only SQLite scratch data (including statement rollback for triggers) stays in memory.
        // Set the page size before WAL creates a new file. Existing databases keep their layout.
        connection.executeBatch("PRAGMA page_size=8192; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            PRAGMA wal_autocheckpoint=256; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-32768; PRAGMA mmap_size=268435456;
            DROP TABLE IF EXISTS transaction_commits;")?;
        crate::SqliteMaintenance::enable_incremental(connection.as_mut())?;
        connection.executeBatch("
            CREATE TABLE IF NOT EXISTS originals(
                id TEXT PRIMARY KEY, origin TEXT NOT NULL, sequence INTEGER NOT NULL,
                domain TEXT NOT NULL, header TEXT NOT NULL, original TEXT NOT NULL,
                fingerprint TEXT NOT NULL,
                business_time INTEGER NOT NULL, target TEXT NOT NULL, format_version INTEGER NOT NULL,
                UNIQUE(origin, sequence));
            CREATE TABLE IF NOT EXISTS journal_work(
                id TEXT PRIMARY KEY, status INTEGER NOT NULL CHECK(status IN (1,2))) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS originals_time ON originals(business_time);
            CREATE TABLE IF NOT EXISTS legacy_receipts(origin TEXT, first INTEGER, last INTEGER,
                PRIMARY KEY(origin, first));
            CREATE TABLE IF NOT EXISTS legacy_fingerprints(id TEXT PRIMARY KEY, fingerprint TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS transaction_owners(path TEXT PRIMARY KEY,state TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS transaction_files(path TEXT PRIMARY KEY,encrypted INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS transaction_authors(origin TEXT PRIMARY KEY,sequence INTEGER NOT NULL,logical_time INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS entity_versions(
                entity_key TEXT PRIMARY KEY, business_time INTEGER NOT NULL,
                origin TEXT NOT NULL, sequence INTEGER NOT NULL) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS journal_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
        connection.executeBatch("CREATE TABLE IF NOT EXISTS preference_retention(
            id TEXT PRIMARY KEY, required TEXT NOT NULL) WITHOUT ROWID;
            CREATE TRIGGER IF NOT EXISTS retire_preference_retention AFTER DELETE ON originals
            WHEN old.domain='preferences' AND old.origin GLOB '~init:*' BEGIN
                DELETE FROM preference_retention WHERE id=old.id;
            END;")?;
        // Upgrade the old inline state in a single transaction, retaining retryable and skipped work.
        if !connection.query("SELECT 1 FROM pragma_table_info('originals') WHERE name='pending'", vec![])?.is_empty() {
            connection.executeBatch("BEGIN IMMEDIATE;
                INSERT INTO journal_work SELECT id,pending FROM originals WHERE pending<>0;
                DROP TRIGGER IF EXISTS preference_unapplied_original_insert;
                DROP TRIGGER IF EXISTS preference_unapplied_original_update;
                DROP TRIGGER IF EXISTS preference_unapplied_original_delete;
                DROP TRIGGER IF EXISTS preference_unapplied_uncover;
                DROP INDEX IF EXISTS originals_pending;
                DROP INDEX IF EXISTS originals_target;
                ALTER TABLE originals DROP COLUMN pending;
                COMMIT;")?;
        }
        connection.executeBatch("CREATE INDEX IF NOT EXISTS originals_target ON originals(target,business_time);
            CREATE INDEX IF NOT EXISTS originals_preference_order ON originals(target,origin,sequence) WHERE domain='preferences';
            CREATE INDEX IF NOT EXISTS originals_bindings ON originals(id) WHERE domain='binding';
            CREATE VIEW IF NOT EXISTS applied_originals AS SELECT * FROM originals o
                WHERE NOT EXISTS(SELECT 1 FROM journal_work w WHERE w.id=o.id);
            CREATE TRIGGER IF NOT EXISTS retire_journal_work AFTER DELETE ON originals BEGIN
                DELETE FROM journal_work WHERE id=old.id;
            END;")?;
        connection.executeBatch(&format!("CREATE INDEX IF NOT EXISTS originals_merge_metadata ON originals(origin,sequence) WHERE {}",
            crate::SyncOperationStore::MERGE_METADATA_PREDICATE))?;
        connection.executeBatch(super::compaction::SCHEMA)?;
        connection.executeBatch(super::preference_state::SCHEMA)?;
        connection.executeBatch("CREATE TABLE IF NOT EXISTS preference_compaction_policy(path TEXT PRIMARY KEY,format INTEGER NOT NULL,safe INTEGER NOT NULL)")?;
        #[cfg(feature = "full")]
        connection.executeBatch(super::file_index::SCHEMA)?;
        // An endpoint may already have published author identities before a
        // SQL journal exists. Keep its reservation when promoting this Host.
        let path = operit_util::RuntimeStorageLayout::RUNTIME_LINK_ACCESS_IDENTITY_PATH;
        if host.exists(path)? {
            #[derive(Deserialize)]
            struct AuthorIdentity {
                #[serde(rename = "controlSequence")] sequence: Option<i64>,
                #[serde(default)] record: serde_json::Value,
            }
            let identity: AuthorIdentity = serde_json::from_slice(&host.readBytes(path)?)?;
            if let Some(sequence) = identity.sequence {
                let origin = identity.record.get("deviceId").and_then(serde_json::Value::as_str)
                    .filter(|origin| !origin.is_empty()).ok_or_else(|| Error::Message("Missing endpoint author identity".into()))?;
                if sequence < 0 { return Err(Error::Message("Invalid endpoint author sequence".into())); }
                connection.execute("INSERT INTO transaction_authors(origin,sequence,logical_time) VALUES(?1,?2,0)
                    ON CONFLICT(origin) DO UPDATE SET sequence=MAX(sequence,excluded.sequence)",
                    vec![text(origin), SqliteValue::Integer(sequence)])?;
            }
        }
        let mut journal = Self(connection);
        journal.transaction(|tx| Ok(super::receipt_index::install(tx, "originals", "origin", None)?))?;
        Ok(journal)
    }

    /// Let the next ordinary commit checkpoint remaining frames at the normal threshold.
    pub(crate) fn bulk_delivery(&mut self, active: bool) -> Result<(), Error> {
        self.0.executeBatch(if active { "PRAGMA wal_autocheckpoint=8192" } else { "PRAGMA wal_autocheckpoint=256" })?;
        Ok(())
    }

    pub(crate) fn transaction<T>(&mut self, action: impl FnOnce(&mut dyn RuntimeSqliteTransaction) -> Result<T, Error>) -> Result<T, Error> {
        let mut tx = self.0.beginTransaction()?;
        match action(tx.as_mut()) {
            Ok(value) => { tx.commit()?; Ok(value) }
            Err(error) => {
                if let Err(rollback) = tx.rollback() {
                    return Err(Error::Message(format!("{error}; journal rollback failed: {rollback}")));
                }
                Err(error)
            }
        }
    }

    /// Stores the same total order as Revision; bootstrap explicitly replaces prior state.
    pub(crate) fn write_entity_version(
        tx: &mut dyn RuntimeSqliteTransaction, key: &str, order: &Revision, bootstrap: bool,
    ) -> Result<(), Error> {
        Self::advance_entity_version(tx, key, order, bootstrap).map(|_| ())
    }

    /// Return the conflict decision made by the same statement that persists it.
    pub(crate) fn advance_entity_version(
        tx: &mut dyn RuntimeSqliteTransaction, key: &str, order: &Revision, bootstrap: bool,
    ) -> Result<bool, Error> {
        let changed = tx.execute("INSERT INTO entity_versions(entity_key,business_time,origin,sequence) VALUES(?1,?2,?3,?4)
            ON CONFLICT(entity_key) DO UPDATE SET business_time=excluded.business_time,
                origin=excluded.origin,sequence=excluded.sequence
            WHERE ?5 OR (excluded.business_time,excluded.origin,excluded.sequence) > (business_time,origin,sequence)",
            vec![text(key), SqliteValue::Integer(order.createdAt), text(&order.originDeviceId),
                SqliteValue::Integer(order.sequence), SqliteValue::Integer(i64::from(bootstrap))])?;
        Ok(changed != 0)
    }

    /// Reads only the requested conflict keys in one indexed snapshot.
    pub(crate) fn entity_versions(&mut self, keys: &[String]) -> Result<BTreeMap<String, Revision>, Error> {
        let mut versions = BTreeMap::new();
        for row in self.0.query("SELECT entity_key,business_time,origin,sequence FROM entity_versions
            WHERE entity_key IN (SELECT value FROM json_each(?1))", vec![text(&serde_json::to_string(keys)?)])? {
            versions.insert(row.valueAt(0)?.asString()?, Revision {
                createdAt: row.valueAt(1)?.asI64()?, originDeviceId: row.valueAt(2)?.asString()?,
                sequence: row.valueAt(3)?.asI64()?,
            });
        }
        Ok(versions)
    }

    /// Reports whether legacy versions were migrated or explicitly retired.
    pub(crate) fn entity_versions_imported(&mut self) -> Result<bool, Error> {
        Ok(!self.0.query("SELECT 1 FROM journal_meta WHERE key='entity_versions_imported'", vec![])?.is_empty())
    }

    /// Only a committed import with zero damaged records permits source removal.
    pub(crate) fn entity_versions_cleanup_ready(&mut self) -> Result<bool, Error> {
        Ok(!self.0.query("SELECT 1 FROM journal_meta WHERE key='entity_versions_imported' AND value='0'", vec![])?.is_empty())
    }

    /// Commit only explicit application records. An archived original is not proof of application.
    pub(crate) fn import_entity_versions(&mut self, versions: &BTreeMap<String, Revision>, damaged: usize) -> Result<(), Error> {
        self.transaction(|tx| {
            // A concurrent migration or retirement can finish while the legacy file is read.
            if !tx.query("SELECT 1 FROM journal_meta WHERE key='entity_versions_imported'", vec![])?.is_empty() {
                return Ok(());
            }
            for (key, order) in versions {
                Self::write_entity_version(tx, key, order, false)?;
            }
            tx.execute("INSERT INTO journal_meta VALUES('entity_versions_imported',?1)", vec![text(
                &if versions.is_empty() && damaged == 0 { "absent".into() } else { damaged.to_string() }
            )])?;
            Ok(())
        })
    }

    /// Hash plaintext and serialize the stored representation before taking the writer.
    pub(crate) fn prepare(original: &SyncOperation, stored: &SyncOperation) -> Result<PreparedOriginal, Error> {
        original.validateIdentity()?;
        Ok(PreparedOriginal {
            fingerprint: super::operation_digest(original).map_err(Error::Message)?,
            body: serde_json::to_string(stored)?,
            #[cfg(feature = "full")]
            references: has_blob_key(&stored.payload),
        })
    }

    /// Local allocation and legacy import create their originals inside the transaction.
    pub(crate) fn put(tx: &mut dyn RuntimeSqliteTransaction, original: &SyncOperation, stored: &SyncOperation, pending: bool,
        canonical_stored: impl FnMut(&str, &str) -> Result<String, Error>,
    ) -> Result<(), Error> {
        Self::put_prepared(tx, original, Self::prepare(original, stored)?, pending, canonical_stored)
    }

    /// Validation and publication share a SQL transaction, including duplicate IDs in a batch.
    pub(crate) fn put_prepared(tx: &mut dyn RuntimeSqliteTransaction, original: &SyncOperation, entry: PreparedOriginal, pending: bool,
        mut canonical_stored: impl FnMut(&str, &str) -> Result<String, Error>,
    ) -> Result<(), Error> {
        let fingerprint = &entry.fingerprint;
        Self::verify_fingerprint(tx, original, fingerprint, &mut canonical_stored)?;
        if super::compaction::retired_with_digest(tx,original,Some(fingerprint))? { return Ok(()); }
        if !tx.query("SELECT 1 FROM _operit_initialization_coverage WHERE id=?1",vec![text(&original.opId)])?.is_empty() { return Ok(()); }
        #[cfg(feature = "full")]
        if original.domain == crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN
            && !operit_util::FileUtils::FileUtils::isPortableFilePath(&original.entityId) {
            super::compaction::seal_identity(tx, &original.opId, &original.originDeviceId,
                original.sequence, super::Revision::fromOperation(original).createdAt, &fingerprint)?;
            return Ok(());
        }
        // A completed legacy receipt may have no retained payload. A matching redelivery restores it.
        let completed = !pending || !tx.query("SELECT 1 FROM legacy_receipts WHERE origin=?1 AND first<=?2 AND last>=?2", vec![text(&original.originDeviceId), SqliteValue::Integer(original.sequence)])?.is_empty();
        if !completed {
            tx.execute("INSERT INTO journal_work SELECT ?1,1 WHERE NOT EXISTS(SELECT 1 FROM originals WHERE id=?1)",
                vec![text(&original.opId)])?;
        }
        let _changed = tx.execute("INSERT INTO originals(id,origin,sequence,domain,header,original,fingerprint,business_time,target,format_version)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(id) DO UPDATE SET domain=excluded.domain,header=excluded.header,original=excluded.original,
                business_time=excluded.business_time,target=excluded.target,format_version=excluded.format_version WHERE originals.original<>excluded.original
                AND EXISTS(SELECT 1 FROM journal_work WHERE id=excluded.id AND status=1)", Self::parameters(original, entry)?)?;
        #[cfg(feature = "full")]
        if _changed > 0 { Self::index_blob_references(tx, &original.opId)?; }
        Ok(())
    }

    /// Encode the same immutable identity, routing metadata and stored bytes for every write.
    fn parameters(original: &SyncOperation, entry: PreparedOriginal) -> Result<Vec<SqliteValue>, Error> {
        let PreparedOriginal { body, fingerprint, .. } = entry;
        let header = JournalRecord::from_operation(original);
        Ok(vec![
            text(&original.opId), text(&original.originDeviceId), SqliteValue::Integer(original.sequence), text(&original.domain),
            SqliteValue::Text(serde_json::to_string(&header)?), SqliteValue::Text(body), SqliteValue::Text(fingerprint),
            SqliteValue::Integer(crate::Transaction::Revision::fromOperation(original).createdAt),
            text(original.payload.get("storagePath").and_then(serde_json::Value::as_str).unwrap_or(&original.entityId)),
            SqliteValue::Integer(original.payload.get("schemaVersion").and_then(serde_json::Value::as_i64).unwrap_or(0)),
        ])
    }

    /// Detect identity conflicts, sealed transactions and legacy receipts in one indexed probe.
    pub(crate) fn put_received(tx: &mut dyn RuntimeSqliteTransaction, operations: Vec<(&SyncOperation, PreparedOriginal)>,
        mut canonical: impl FnMut(&str, &str) -> Result<String, Error>) -> Result<(), Error> {
        let mut entries = operations.into_iter();
        while entries.len() > 0 {
            let batch = entries.by_ref().take(64).collect::<Vec<_>>();
            let keys = batch.iter().map(|(op, _)| *op).flat_map(|op| [text(&op.opId), text(&op.originDeviceId), SqliteValue::Integer(op.sequence)]).collect();
            let mut existing = std::collections::HashSet::new();
            let values = vec!["(?,?,?)"; batch.len()].join(",");
            let rows = tx.query(&format!("WITH incoming(id,origin,seq) AS (VALUES {values})
                SELECT id FROM incoming i WHERE EXISTS(SELECT 1 FROM originals WHERE id=i.id)
                   OR EXISTS(SELECT 1 FROM legacy_fingerprints WHERE id=i.id)
                   OR EXISTS(SELECT 1 FROM _operit_compacted WHERE id=i.id)
                   OR EXISTS(SELECT 1 FROM _operit_initialization_coverage WHERE id=i.id)
                   OR EXISTS(SELECT 1 FROM legacy_receipts WHERE origin=i.origin AND first<=i.seq AND last>=i.seq)"), keys)?;
            for row in rows { existing.insert(row.valueAt(0)?.asString()?); }
            let mut unique = std::collections::HashSet::new();
            for op in batch.iter().map(|(op, _)| *op) {
                if !unique.insert(&op.opId) { existing.insert(op.opId.clone()); }
                #[cfg(feature = "full")]
                if op.domain == crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN
                    && !operit_util::FileUtils::FileUtils::isPortableFilePath(&op.entityId) {
                    existing.insert(op.opId.clone());
                }
            }
            let mut fresh = Vec::with_capacity(batch.len());
            let mut parameters = Vec::with_capacity(batch.len() * 10);
            #[cfg(feature = "full")]
            let mut references = Vec::new();
            for (op, entry) in batch {
                if existing.contains(&op.opId) {
                    Self::put_prepared(tx, op, entry, true, &mut canonical)?;
                    continue;
                }
                fresh.push(text(&op.opId));
                #[cfg(feature = "full")]
                if entry.references { references.push(&op.opId); }
                parameters.extend(Self::parameters(op, entry)?);
            }
            if fresh.is_empty() { continue; }
            // The insert trigger must see pending work before the corresponding original.
            let work = vec!["(?,1)"; fresh.len()].join(",");
            let values = vec!["(?,?,?,?,?,?,?,?,?,?)"; fresh.len()].join(",");
            tx.execute(&format!("INSERT INTO journal_work(id,status) VALUES {work}"), fresh)?;
            tx.execute(&format!("INSERT INTO originals(id,origin,sequence,domain,header,original,fingerprint,business_time,target,format_version)
                VALUES {values}"), parameters)?;
            #[cfg(feature = "full")]
            for id in references { Self::index_blob_references(tx, id)?; }
        }
        Ok(())
    }

    /// Admission and completion share verified, atomic upgrades of retained legacy identities.
    fn verify_fingerprint(tx: &mut dyn RuntimeSqliteTransaction, original: &SyncOperation, fingerprint: &str,
        canonical_stored: &mut impl FnMut(&str, &str) -> Result<String, Error>,
    ) -> Result<(), Error> {
        let previous = tx.query("SELECT fingerprint FROM originals WHERE id=?1
            UNION ALL SELECT fingerprint FROM legacy_fingerprints WHERE id=?1", vec![text(&original.opId)])?;
        for row in &previous {
            let expected = row.valueAt(0)?.asString()?;
            if expected == fingerprint { continue; }
            let retained = tx.query("SELECT original FROM originals WHERE id=?1", vec![text(&original.opId)])?;
            let verified = match retained.first() {
                Some(row) => canonical_stored(&row.valueAt(0)?.asString()?, &expected)? == fingerprint,
                None => crate::Transaction::digest(original).map_err(Error::Message)? == expected,
            };
            if !verified { return Err(Error::Message(format!("Conflicting immutable operation {}", original.opId))); }
            for table in ["originals", "legacy_fingerprints", "_operit_compacted"] {
                tx.execute(&format!("UPDATE {table} SET fingerprint=?1 WHERE id=?2 AND fingerprint=?3"),
                    vec![text(fingerprint), text(&original.opId), text(&expected)])?;
            }
        }
        Ok(())
    }

    pub(crate) fn get(&mut self, id: &str) -> Result<Option<SyncOperation>, Error> {
        self.0.query("SELECT original FROM originals WHERE id=?1", vec![text(id)])?.first()
            .map(|row| Ok(serde_json::from_str(&row.valueAt(0)?.asString()?)?)).transpose()
    }

    /// Cache only small bodies. NULL marks a large original; an absent ID stays absent.
    pub(crate) fn get_many(&mut self, ids: &[String]) -> Result<HashMap<String, Option<String>>, Error> {
        let mut originals = HashMap::with_capacity(ids.len());
        self.0.visitRows("SELECT o.id, CASE WHEN octet_length(o.original) <= 32768 THEN o.original END
            FROM json_each(?1) ids JOIN originals o ON o.id = ids.value",
            vec![text(&serde_json::to_string(ids)?)], &mut |row| {
                let id = row.valueAt(0)?.asString()?;
                let body = row.valueAt(1)?;
                originals.insert(id, (!body.isNull()).then(|| body.asString()).transpose()?);
                Ok(())
            })?;
        Ok(originals)
    }

    /// Open the already initialized journal without running migrations on the export connection.
    pub(crate) fn open_reader(host: &dyn RuntimeStorageHost, root: &str) -> Result<Self, Error> {
        Ok(Self(host.openTransactionReader(&format!("{root}/transactions.sqlite"))?))
    }

    /// Keep the row lookup and column cursor in one snapshot, without reserving a writer.
    pub(crate) fn read_large_original(&mut self, id: &str) -> Result<SyncOperation, Error> {
        let mut tx = self.0.beginReadTransaction()?;
        let result = (|| {
            let rows = tx.query("SELECT rowid FROM originals WHERE id=?1", vec![text(id)])?;
            let row = rows.first().ok_or_else(|| Error::Message(format!("Missing immutable original {id}")))?;
            let reader = tx.openColumnReader("originals", "original", row.valueAt(0)?.asI64()?)?;
            Ok(serde_json::from_reader(std::io::BufReader::with_capacity(64 * 1024, reader))?)
        })();
        // End the snapshot on both success and failure without asking the Host to persist a read.
        tx.rollback()?;
        result
    }

    /// Seek by the immutable origin/sequence pair and keep every page in the same WAL snapshot.
    pub(crate) async fn preference_originals(
        &mut self, path: &str, initializations: bool, host: &dyn RuntimeStorageHost,
        mut visit: impl FnMut(SyncOperation) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut tx = self.0.beginReadTransaction()?;
        let result = async {
            let mut origin = String::new();
            let mut sequence = 0;
            loop {
                let rows = tx.query("SELECT o.origin,o.sequence,o.rowid,
                        CASE WHEN octet_length(o.original)<=32768 THEN o.original END
                    FROM originals o WHERE o.target=?1 AND o.domain='preferences'
                        AND (o.origin,o.sequence)>(?2,?3)
                        AND NOT EXISTS(SELECT 1 FROM journal_work w WHERE w.id=o.id)
                        AND (?4 OR json_extract(o.header,'$.operation')<>'initialize')
                    ORDER BY o.origin,o.sequence LIMIT 64",
                    vec![text(path), text(&origin), SqliteValue::Integer(sequence),
                        SqliteValue::Integer(i64::from(initializations))])?;
                let count = rows.len();
                for mut row in rows {
                    origin = row.valueAt(0)?.asString()?;
                    sequence = row.valueAt(1)?.asI64()?;
                    let operation = match row.values.pop() {
                        Some(SqliteValue::Text(body)) => serde_json::from_str(&body)?,
                        Some(SqliteValue::Null) => {
                            let rowid = row.valueAt(2)?.asI64()?;
                            let length = tx.columnSize("originals", "original", rowid)?;
                            let mut body = Vec::with_capacity(length);
                            while body.len() < length {
                                let take = (length - body.len()).min(256 * 1024);
                                let bytes = tx.readColumnRange("originals", "original", rowid, body.len(), take)?;
                                if bytes.is_empty() || bytes.len() > take {
                                    return Err(Error::Message("Invalid preference original range".into()));
                                }
                                body.extend_from_slice(&bytes);
                                host.yieldStorageTurn().await?;
                            }
                            crate::RuntimeStorageHost::storageOperation(host, "decode preference original", move || {
                                serde_json::from_slice::<SyncOperation>(&body)
                            }).await??
                        }
                        _ => return Err(Error::Message("Invalid preference original".into())),
                    };
                    visit(operation)?;
                }
                if count < 64 { return Ok(()); }
                host.yieldStorageTurn().await?;
            }
        }.await;
        tx.rollback()?;
        result
    }

    /// Reads archived preference identities and their business order from journal metadata.
    pub(crate) fn preference_revisions(&mut self, path: &str) -> Result<Vec<(String, super::Revision)>, Error> {
        self.0.query(
            "SELECT id,business_time,origin,sequence FROM applied_originals WHERE target=?1 AND domain='preferences'",
            vec![text(path)],
        )?.iter().map(|row| Ok((row.valueAt(0)?.asString()?, super::Revision {
            createdAt: row.valueAt(1)?.asI64()?,
            originDeviceId: row.valueAt(2)?.asString()?,
            sequence: row.valueAt(3)?.asI64()?,
        }))).collect()
    }

    /// Small headers are enough for export planning; business payloads are read only after selection.
    pub(crate) fn headers(&mut self, pending: Option<bool>) -> Result<Vec<JournalRecord>, Error> {
        let (sql, params) = match pending {
            Some(true) => ("SELECT o.header FROM journal_work w CROSS JOIN originals o USING(id) WHERE w.status=1 ORDER BY origin,sequence", vec![]),
            Some(false) => ("SELECT header FROM applied_originals ORDER BY origin,sequence", vec![]),
            None => ("SELECT header FROM originals ORDER BY origin,sequence", vec![]),
        };
        self.0.query(sql, params)?.into_iter().map(|row| Ok(serde_json::from_str(&row.valueAt(0)?.asString()?)?)).collect()
    }

    /// Uses origin/sequence indexes and exact intervals without decoding already received headers.
    pub(crate) fn headers_since<K: crate::SyncOperationStore::SyncOperationKnowledge>(
        &mut self, clock: &K, domains: &[String], projection: &str, export: bool, floors: &BTreeMap<String,i64>,
    ) -> Result<Vec<JournalRecord>, Error> {
        let mut bounds = Vec::new();
        for row in self.0.query("SELECT origin,MAX(sequence) FROM originals GROUP BY origin", vec![])? {
            let origin = row.valueAt(0)?.asString()?;
            let Some(next) = clock.nextMissingSequence(&origin, floors.get(&origin).copied().unwrap_or(0)) else { continue; };
            let maximum = row.valueAt(1)?.asI64()?;
            if next > maximum { continue; }
            let mut cursor = Some(next);
            for [first, last] in clock.knownRanges(&origin) {
                let Some(missing) = cursor else { break; };
                if first > maximum { break; }
                if last < missing { continue; }
                if first > missing { bounds.push((origin.clone(), missing, first - 1)); }
                cursor = last.checked_add(1);
            }
            if let Some(missing) = cursor.filter(|next| *next <= maximum) {
                bounds.push((origin, missing, maximum));
            }
        }
        if bounds.is_empty() { return Ok(Vec::new()); }
        let sql = format!("SELECT o.header FROM json_each(?1) b JOIN originals o
            ON o.origin=json_extract(b.value,'$[0]')
                AND o.sequence BETWEEN json_extract(b.value,'$[1]') AND json_extract(b.value,'$[2]')
            WHERE (?2 OR NOT EXISTS(SELECT 1 FROM journal_work WHERE id=o.id)) AND (?3='[]' OR o.domain IN (SELECT value FROM json_each(?3)))
            AND ({projection})");
        // Sort decoded records once, without spilling the full JSON headers into a SQL sorter.
        let mut records = Vec::<JournalRecord>::new();
        self.0.visitRows(&sql, vec![text(&serde_json::to_string(&bounds)?),
            SqliteValue::Integer(i64::from(export)),text(&serde_json::to_string(domains)?)], &mut |row| {
            records.push(serde_json::from_str(&row.valueAt(0)?.asString()?)
                .map_err(|error| operit_host_api::HostError::new(error.to_string()))?);
            Ok(())
        })?;
        // A rotated retention checkpoint is needed only by replicas missing covered history.
        // Do not suppress ordinary correction initializations: their content may repair drift.
        if export && records.iter().any(|r| r.domain == "preferences" && r.operation == "initialize") {
            let mut known = std::collections::BTreeSet::new();
            for row in self.0.query("SELECT id,required FROM preference_retention", vec![])? {
                let required: SyncReceipt = serde_json::from_str(&row.valueAt(1)?.asString()?)?;
                if !required.ranges.is_empty() && required.ranges.iter().all(|(origin, ranges)| ranges.iter()
                    .all(|[first,last]| clock.nextMissingSequence(origin,first-1).is_none_or(|next| next > *last))) {
                    known.insert(row.valueAt(0)?.asString()?);
                }
            }
            records.retain(|record| !known.contains(&record.op_id));
        }
        records.sort_unstable_by(|a,b| a.origin_device_id.cmp(&b.origin_device_id).then(a.sequence.cmp(&b.sequence)));
        Ok(records)
    }

    pub(crate) fn pending_ids(&mut self) -> Result<Vec<String>, Error> {
        self.0.query("SELECT id FROM journal_work WHERE status=1 ORDER BY id", vec![])?.into_iter()
            .map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
    }

    /// Reads a status partition in one indexed query, retaining the historical ID order.
    pub(crate) fn operations_with_status(&mut self, pending: i64, domain: Option<&str>) -> Result<Vec<SyncOperation>, Error> {
        // Keep the domain predicate indexable. Pending reads must start with the sparse work set.
        let rows = match (pending, domain) {
            (0, Some(domain)) => self.0.query("SELECT original FROM applied_originals WHERE domain=?1 ORDER BY id", vec![text(domain)])?,
            (0, None) => self.0.query("SELECT original FROM applied_originals ORDER BY id", vec![])?,
            (status, domain) => self.0.query("SELECT original FROM journal_work w CROSS JOIN originals o USING(id)
                WHERE w.status=?1 AND (?2 IS NULL OR domain=?2) ORDER BY w.id",
                vec![SqliteValue::Integer(status), domain.map(text).unwrap_or(SqliteValue::Null)])?,
        };
        rows.into_iter()
            .map(|row| Ok(serde_json::from_str(&row.valueAt(0)?.asString()?)?)).collect()
    }

    /// Mark only retryable work as skipped until file correction, retaining its receipts.
    pub(crate) fn skip(&mut self, ids: Vec<String>) -> Result<(), Error> {
        self.transaction(|tx| {
            for id in ids {
                tx.execute("UPDATE journal_work SET status=2 WHERE id=?1 AND status=1", vec![text(&id)])?;
            }
            Ok(())
        })
    }

    /// Validate completion in input order and update only the pending rows, in bounded groups.
    pub(crate) fn complete(&mut self, operations: &[SyncOperation], fingerprints: &[String],
        mut canonical_stored: impl FnMut(&str, &str) -> Result<String, Error>,
    ) -> Result<(), Error> {
        self.transaction(|tx| {
            // Retiring a file may remove an earlier completed row. Read these and legacy SQL
            // copies in order, batching only consecutive operations that cannot retire rows.
            let independent = |op: &SyncOperation| op.domain != "runtime_file" && !op.isSqlOwned();
            let mut hashes = fingerprints.iter();
            let runs = operations.chunk_by(|a,b| independent(a) && independent(b));
            for batch in runs.flat_map(|run| run.chunks(128)) {
                let rows = if let [op] = batch {
                    tx.query("SELECT fingerprint,COALESCE(status,0) FROM originals LEFT JOIN journal_work USING(id) WHERE id=?1", vec![text(&op.opId)])?
                } else {
                    let ids = batch.iter().map(|op| &op.opId).collect::<Vec<_>>();
                    tx.query("SELECT o.fingerprint,COALESCE(w.status,0) FROM json_each(?1) ids
                        LEFT JOIN originals o ON o.id=ids.value LEFT JOIN journal_work w ON w.id=o.id ORDER BY ids.key",
                        vec![SqliteValue::Text(serde_json::to_string(&ids)?)])?
                };
                let mut completed = Vec::new();
                let mut seen = std::collections::HashSet::new();
                for (index, operation) in batch.iter().enumerate() {
                    let hash = hashes.next().expect("one digest per operation");
                    let fingerprint = rows.get(index).map(|row| row.valueAt(0)).transpose()?;
                    if matches!(fingerprint, None | Some(SqliteValue::Null)) {
                        if operation.isSqlOwned() || super::compaction::retired_with_digest(tx,operation,Some(hash))?
                            || !tx.query("SELECT 1 FROM _operit_initialization_coverage WHERE id=?1",vec![text(&operation.opId)])?.is_empty() {
                            continue;
                        }
                        return Err(Error::Message(format!("Unreceived operation {}", operation.opId)));
                    }
                    let row = &rows[index];
                    if row.valueAt(1)?.asI64()? == 0 || (batch.len() > 1 && !seen.insert(&operation.opId)) { continue; }
                    if row.valueAt(0)?.asString()? != *hash {
                        Self::verify_fingerprint(tx, operation, hash, &mut canonical_stored)?;
                    }
                    // File compaction must see earlier completions but never a future one.
                    if batch.len() == 1 {
                        tx.execute("DELETE FROM journal_work WHERE id=?1", vec![text(&operation.opId)])?;
                        #[cfg(feature = "full")]
                        Self::compact_file(tx, operation)?;
                        if operation.isSqlOwned() { Self::retire_ids(tx,std::iter::once(operation.opId.clone()))?; }
                    } else {
                        completed.push(&operation.opId);
                    }
                }
                Self::mark_complete(tx, &completed)?;
            }
            Ok(())
        })
    }

    pub(crate) fn receipt(&mut self) -> Result<SyncReceipt, Error> {
        let mut receipt = SyncReceipt::default();
        self.0.visitRows("SELECT origin,first,last FROM legacy_receipts
            UNION ALL SELECT origin,first,last FROM _operit_receipt_ranges
            UNION ALL SELECT origin,first,last FROM _operit_initialization_coverage_ranges", vec![], &mut |row| {
            receipt.observeRange(&row.valueAt(0)?.asString()?, row.valueAt(1)?.asI64()?, row.valueAt(2)?.asI64()?);
            Ok(())
        })?;
        Ok(receipt)
    }

    pub(crate) fn highest(&mut self, origin: &str) -> Result<i64, Error> {
        let rows = self.0.query(AUTHOR_SEQUENCE_HIGH_WATER_SQL, vec![text(origin)])?;
        Ok(rows[0].valueAt(0)?.asI64()?)
    }

    /// Highest business time already durable in this journal, including received
    /// peer work and compacted identities. Local appends use it as a hybrid
    /// logical clock floor so a peer with a fast wall clock cannot outrank every
    /// later local edit. Both tables index business_time, keeping this O(1).
    pub(crate) fn highest_business_time(&mut self) -> Result<i64, Error> {
        let rows = self.0.query("SELECT MAX(COALESCE((SELECT MAX(business_time) FROM originals),0),COALESCE((SELECT MAX(business_time) FROM _operit_compacted),0))", vec![])?;
        Ok(rows[0].valueAt(0)?.asI64()?)
    }

    pub(crate) fn imported(&mut self) -> Result<bool, Error> {
        Ok(!self.0.query("SELECT 1 FROM journal_meta WHERE key='legacy_imported'", vec![])?.is_empty())
    }

    /// Retire an unreadable legacy ledger once; owners initialize again from their business files.
    pub(crate) fn reset_failed_import(&mut self, clock: &crate::SyncOperationStore::SyncClock) -> Result<(), Error> {
        self.transaction(|tx| {
            // Keep allocation floors so resetting history cannot reuse an identity held by a peer.
            for row in tx.query("SELECT origin,MAX(sequence),MAX(business_time) FROM (
                SELECT origin,sequence,business_time FROM originals UNION ALL
                SELECT origin,sequence,business_time FROM _operit_compacted UNION ALL
                SELECT origin,last,0 FROM legacy_receipts) GROUP BY origin", vec![])? {
                tx.execute("INSERT INTO transaction_authors(origin,sequence,logical_time) VALUES(?1,?2,?3)
                    ON CONFLICT(origin) DO UPDATE SET sequence=MAX(sequence,excluded.sequence),logical_time=MAX(logical_time,excluded.logical_time)",
                    vec![row.valueAt(0)?.clone(), row.valueAt(1)?.clone(), row.valueAt(2)?.clone()])?;
            }
            for (origin, sequence) in &clock.sequences {
                tx.execute("INSERT INTO transaction_authors(origin,sequence,logical_time) VALUES(?1,?2,0)
                    ON CONFLICT(origin) DO UPDATE SET sequence=MAX(sequence,excluded.sequence)",
                    vec![text(origin), SqliteValue::Integer(*sequence)])?;
            }
            let tables = tx.query("SELECT name FROM sqlite_master WHERE type='table'
                AND name NOT LIKE 'sqlite_%' AND name<>'transaction_authors'", vec![])?;
            for row in tables {
                let name = row.valueAt(0)?.asString()?.replace('"', "\"\"");
                tx.execute(&format!("DELETE FROM \"{name}\""), vec![])?;
            }
            Self::finish_import(tx)
        })
    }

    pub(crate) fn import_receipts(tx: &mut dyn RuntimeSqliteTransaction, state: &LegacyReceiveState) -> Result<(), Error> {
        state.receipt.validate().map_err(Error::Message)?;
        for (origin, ranges) in &state.receipt.ranges {
            for [first, last] in ranges {
                tx.execute("INSERT OR IGNORE INTO legacy_receipts VALUES(?1,?2,?3)", vec![text(origin), SqliteValue::Integer(*first), SqliteValue::Integer(*last)])?;
            }
        }
        for (id, fingerprint) in &state.fingerprints {
            tx.execute("INSERT INTO legacy_fingerprints VALUES(?1,?2)", vec![text(id), text(fingerprint)])?;
        }
        Ok(())
    }

    pub(crate) fn finish_import(tx: &mut dyn RuntimeSqliteTransaction) -> Result<(), Error> {
        tx.execute("INSERT INTO journal_meta VALUES('legacy_imported','1')", vec![])?;
        Ok(())
    }
}

pub(crate) fn text(value: &str) -> SqliteValue { SqliteValue::Text(value.to_owned()) }

/// Read-only compatibility input. Running synchronization never writes the old receive ledger.
#[derive(Default, Deserialize)]
pub(crate) struct LegacyReceiveState {
    #[serde(default, rename = "formatVersion")]
    pub(crate) format_version: Option<u32>,
    pub(crate) receipt: SyncReceipt,
    pub(crate) pending: BTreeMap<String, Box<serde_json::value::RawValue>>,
    #[serde(default)]
    pub(crate) fingerprints: BTreeMap<String, String>,
}

impl Journal {
    /// Checks the prepared owner format from its bounded header.
    pub(crate) fn prepared_owner_format(&mut self, path: &str) -> Result<Option<i64>, Error> {
        self.0.query("SELECT json_extract(state,'$.current.data.owner.format') FROM transaction_owners
            JOIN preference_state_layout USING(path) WHERE path=?1", vec![text(path)])?
            .first().map(|row| Ok(row.valueAt(0)?.asI64()?)).transpose()
    }

    /// Identifies a legacy owner whose baseline may still need publication.
    pub(crate) fn has_legacy_preference_owner(&mut self, path: &str) -> Result<bool, Error> {
        Ok(!self.0.query("SELECT 1 FROM transaction_owners WHERE path=?1
            AND NOT EXISTS(SELECT 1 FROM preference_state_layout WHERE path=?1)", vec![text(path)])?.is_empty())
    }

    /// Pin a read-only snapshot independently of the shared writer.
    pub(crate) fn read_snapshot<T>(&mut self, read: impl FnOnce(&mut dyn RuntimeSqliteTransaction) -> Result<T, Error>) -> Result<T, Error> {
        let mut tx = self.0.beginReadTransaction()?;
        let result = read(tx.as_mut());
        tx.rollback()?;
        result
    }

    /// Materialize the full preference history on a read snapshot without reserving the writer.
    pub(crate) async fn read_owner(&mut self, path: &str, additions: bool, host: &dyn RuntimeStorageHost)
        -> Result<Option<super::kernel::OwnerState>, Error> {
        let mut tx = self.0.beginReadTransaction()?;
        let result = super::preference_state::load_snapshot(tx.as_mut(), path, additions, host).await;
        tx.rollback()?;
        result
    }

    /// Read only the bounded owner header when revalidating a prepared merge.
    pub(crate) fn owner_generation(&mut self, path: &str) -> Result<Option<u64>, Error> {
        self.0.query("SELECT json_extract(state,'$.current.generation') FROM transaction_owners WHERE path=?1", vec![text(path)])?
            .first().map(|row| Ok(row.valueAt(0)?.asI64()? as u64)).transpose()
    }

    /// Increment batches need current totals and versions, independently of retained contributions.
    pub(crate) fn owner_state_for_write(&mut self, path: &str, additions: bool) -> Result<Option<super::kernel::OwnerState>, Error> {
        self.transaction(|tx| {
            super::preference_state::migrate(tx, path)?;
            super::preference_state::load(tx, path, additions)
        })
    }

    /// Reads the committed proof independently of the materialized preference snapshot.
    pub(crate) async fn owner_coverage(&mut self, path: &str, host: &dyn RuntimeStorageHost)
        -> Result<std::collections::BTreeSet<String>, Error> {
        let mut tx = self.0.beginReadTransaction()?;
        let result = super::preference_state::coverage(tx.as_mut(), path, host).await;
        tx.rollback()?;
        result
    }

    /// Detects uncovered originals at the current or historical owner path without reading payloads.
    pub(crate) fn owner_has_unapplied_history(&mut self, path: &str, owner: &str) -> Result<bool, Error> {
        if path == owner {
            return Ok(!self.0.query("SELECT 1 FROM preference_unapplied WHERE path=?1 LIMIT 1", vec![text(path)])?.is_empty());
        }
        Ok(!self.0.query("SELECT 1 FROM applied_originals o WHERE target=?1 AND domain='preferences'
            AND NOT EXISTS(SELECT 1 FROM preference_coverage c WHERE c.path=?2 AND c.id=o.id) LIMIT 1",
            vec![text(path), text(owner)])?.is_empty())
    }

    /// Reads projection aliases without materializing business values or replay metadata.
    pub(crate) fn preference_aliases(&mut self, path: &str) -> Result<BTreeMap<String, String>, Error> {
        self.0.query("SELECT source,target FROM preference_aliases WHERE path=?1", vec![text(path)])?
            .iter().map(|row| Ok((row.valueAt(0)?.asString()?, row.valueAt(1)?.asString()?))).collect()
    }

    /// Persists field-level state changes atomically with the journal's completion records.
    pub(crate) fn save_owner(tx: &mut dyn RuntimeSqliteTransaction, state: &super::kernel::OwnerState) -> Result<(), Error> {
        Self::save_owner_batch(tx, state, false)
    }

    /// Commits either a complete state transition or a new, idempotent increment batch.
    pub(crate) fn save_owner_batch(tx: &mut dyn RuntimeSqliteTransaction, state: &super::kernel::OwnerState, append: bool) -> Result<(), Error> {
        super::preference_state::save(tx, state, append)?;
        #[cfg(feature = "full")]
        Self::index_owner_blobs(tx, &state.current.data.owner.path)?;
        Ok(())
    }

    /// Reserving an identity does not publish an operation. Gaps are represented by exact receipts.
    pub(crate) fn reserve(&mut self, origin: &str, mut mutation: crate::SyncOperationStore::NewSyncOperation) -> Result<SyncOperation, Error> {
        self.transaction(|tx| {
            let rows = tx.query("SELECT sequence,logical_time FROM transaction_authors WHERE origin=?1", vec![text(origin)])?;
            let (sequence, logical) = match rows.first() {
                Some(row) => (row.valueAt(0)?.asI64()?, row.valueAt(1)?.asI64()?),
                None => (0,0),
            };
            let seen_sequence = tx.query(AUTHOR_SEQUENCE_HIGH_WATER_SQL, vec![text(origin)])?[0].valueAt(0)?.asI64()?;
            let sequence = sequence.max(seen_sequence).checked_add(1).ok_or_else(|| Error::Message("Transaction sequence overflow".into()))?;
            let created_at = operit_host_api::TimeUtils::tryCurrentTimeMillis().map_err(Error::Message)?;
            let seen = tx.query("SELECT MAX(COALESCE((SELECT MAX(business_time) FROM originals),0),COALESCE((SELECT MAX(business_time) FROM _operit_compacted),0))", vec![])?[0].valueAt(0)?.asI64()?;
            let logical = logical.max(seen).max(created_at).checked_add(1).ok_or_else(|| Error::Message("Transaction logical clock overflow".into()))?;
            mutation.payload["logicalTime"] = serde_json::Value::from(logical);
            tx.execute("INSERT INTO transaction_authors(origin,sequence,logical_time) VALUES(?1,?2,?3) ON CONFLICT(origin) DO UPDATE SET sequence=excluded.sequence,logical_time=excluded.logical_time",
                vec![text(origin), SqliteValue::Integer(sequence), SqliteValue::Integer(logical)])?;
            Ok(SyncOperation { opId: format!("{origin}:{sequence}"), originDeviceId: origin.into(), sequence,
                domain: mutation.domain, entityType: mutation.entityType, entityId: mutation.entityId,
                operation: mutation.operation, semantics: mutation.semantics, payload: mutation.payload,
                createdAt: created_at, schemaVersion: 1 })
        })
    }

    /// Read explicit preference routes starting with outstanding work, even when the queue is empty.
    pub(crate) fn owner_paths(&mut self) -> Result<Vec<String>, Error> {
        self.0.query("SELECT path FROM transaction_owners UNION SELECT target FROM journal_work CROSS JOIN originals USING(id) WHERE domain='preferences' AND json_type(header,'$.route.storage_path')='text' AND target<>'' ORDER BY path", vec![])?.iter()
            .map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
    }

    /// Completion removes only the outstanding work, leaving the original and its indexes untouched.
    pub(crate) fn mark_complete(tx: &mut dyn RuntimeSqliteTransaction, ids: &[impl AsRef<str> + serde::Serialize]) -> Result<(), Error> {
        match ids {
            [] => return Ok(()),
            [id] => tx.execute("DELETE FROM journal_work WHERE id=?1", vec![text(id.as_ref())])?,
            _ => tx.execute("DELETE FROM journal_work WHERE id IN (SELECT value FROM json_each(?1))",
                vec![SqliteValue::Text(serde_json::to_string(ids)?)])?,
        };
        Ok(())
    }
}

impl Journal {
    pub(crate) fn files(&mut self) -> Result<BTreeMap<String,bool>, Error> {
        self.0.query("SELECT path,encrypted FROM transaction_files ORDER BY path", vec![])?.iter()
            .map(|row| Ok((row.valueAt(0)?.asString()?, row.valueAt(1)?.asI64()? != 0))).collect()
    }
    /// A conservative metadata preflight: a recent checkpoint can also select
    /// the ordinary replay path. The body scan still validates the decision.
    pub(crate) fn has_preference_after(&mut self, path: &str, cutoff: i64) -> Result<bool, Error> {
        Ok(!self.0.query("SELECT 1 FROM applied_originals WHERE domain='preferences'
            AND target=?1 AND business_time>?2 LIMIT 1", vec![text(path), SqliteValue::Integer(cutoff)])?.is_empty())
    }

    /// Time selects candidates only. Pending operations and initialization carriers never expire here.
    pub(crate) fn expired_preference_paths(&mut self, cutoff: i64) -> Result<Vec<String>, Error> {
        self.0.query("SELECT DISTINCT target FROM applied_originals WHERE domain='preferences'
            AND business_time<=?1 AND origin NOT GLOB '~init:*' AND json_extract(header,'$.operation')<>'initialize'",
            vec![SqliteValue::Integer(cutoff)])?.into_iter().map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
    }

    /// Tracks the latest local write policy; historical operations retain their original format.
    pub(crate) fn register_file(&mut self, path: &str, encrypted: bool) -> Result<(), Error> {
        self.transaction(|tx| {
            tx.execute(
                "INSERT INTO transaction_files VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET encrypted=excluded.encrypted WHERE encrypted<>excluded.encrypted",
                vec![text(path), SqliteValue::Integer(i64::from(encrypted))],
            )?;
            Ok(())
        })
    }
}

impl Journal {
    pub(crate) fn set_compaction(&mut self,path: &str,format: u32,safe: bool) -> Result<bool,Error> {
        self.transaction(|tx| {
            if !tx.query("SELECT 1 FROM preference_compaction_policy WHERE path=?1 AND format=?2 AND safe=?3",
                vec![text(path),SqliteValue::Integer(format.into()),SqliteValue::Integer(i64::from(safe))])?.is_empty() { return Ok(false); }
            tx.execute("INSERT INTO preference_compaction_policy VALUES(?1,?2,?3) ON CONFLICT(path) DO UPDATE SET format=excluded.format,safe=excluded.safe",
                vec![text(path),SqliteValue::Integer(format.into()),SqliteValue::Integer(i64::from(safe))])?;
            Ok(true)
        })
    }

    /// A coverage decision retires pending and completed copies through the same atomic path.
    pub(crate) fn retire_ids(tx: &mut dyn RuntimeSqliteTransaction, ids: impl IntoIterator<Item=String>) -> Result<(),Error> {
        for id in ids {
            #[cfg(feature = "full")]
            Self::queue_file_blob(tx, &id)?;
            for row in tx.query("SELECT origin,sequence,business_time,fingerprint FROM originals WHERE id=?1",vec![text(&id)])? {
                super::compaction::seal_identity(tx,&id,&row.valueAt(0)?.asString()?,row.valueAt(1)?.asI64()?,row.valueAt(2)?.asI64()?,&row.valueAt(3)?.asString()?)?;
                tx.execute("DELETE FROM originals WHERE id=?1",vec![text(&id)])?;
                #[cfg(feature = "full")]
                tx.execute("DELETE FROM sync_blob_references WHERE operation_id=?1",vec![text(&id)])?;
            }
        }
        Ok(())
    }

    pub(crate) fn retire_covered(tx: &mut dyn RuntimeSqliteTransaction, paths: &[String], covered: &std::collections::BTreeSet<String>) -> Result<(),Error> {
        let mut sealed = SyncReceipt::default();
        // Only newly covered IDs change the receipt. Avoid a statement per historical edit.
        let ids = covered.iter().collect::<Vec<_>>();
        for batch in ids.chunks(512) {
            let keys = SqliteValue::Text(serde_json::to_string(batch)?);
            let fresh = tx.query("SELECT value FROM json_each(?1) AS incoming WHERE NOT EXISTS (
                SELECT 1 FROM _operit_initialization_coverage WHERE id=incoming.value)", vec![keys.clone()])?;
            if fresh.is_empty() { continue; }
            tx.execute("INSERT OR IGNORE INTO _operit_initialization_coverage SELECT value FROM json_each(?1)", vec![keys])?;
            for row in fresh { super::compaction::observe_id(&mut sealed, &row.valueAt(0)?.asString()?); }
        }
        super::receipt_index::extend_journal_coverage(tx, sealed)?;
        for path in paths {
            let ids = tx.query("SELECT id FROM originals WHERE target=?1 AND domain='preferences'",vec![text(path)])?.into_iter()
                .map(|row|row.valueAt(0)?.asString()).collect::<Result<Vec<_>,_>>()?;
            super::preference_state::pack_covered(tx, path)?;
            Self::retire_ids(tx,ids.into_iter().filter(|id|covered.contains(id)))?;
        }
        Ok(())
    }

    /// Upgrade the old duplicate SQL archive once. Completed SQL commits belong to their source.
    pub(crate) fn reclaim_sql_copies(&mut self) -> Result<(),Error> {
        self.transaction(|tx| {
            if !tx.query("SELECT 1 FROM journal_meta WHERE key='sql_sources_own_completed'",vec![])?.is_empty() { return Ok(()); }
            let ids = tx.query("SELECT id FROM applied_originals WHERE domain IN ('chat','plugin_storage')",vec![])?.into_iter()
                .map(|row|row.valueAt(0)?.asString()).collect::<Result<Vec<_>,_>>()?;
            Self::retire_ids(tx,ids)?;
            tx.execute("INSERT INTO journal_meta VALUES('sql_sources_own_completed','1')",vec![])?;
            Ok(())
        })
    }
}
