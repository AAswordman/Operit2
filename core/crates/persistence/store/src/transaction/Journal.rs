//! The production carrier for immutable originals, pending work and durable receipts.
use operit_host_api::{RuntimeSqliteConnection, RuntimeSqliteTransaction, RuntimeStorageHost, SqliteValue};
use serde::Deserialize;
use std::collections::BTreeMap;

use crate::LegacyTransactionImport::JournalRecord;
use crate::SyncOperationStore::{SyncOperation, SyncOperationStoreError as Error, SyncReceipt};

pub(crate) struct Journal(pub(super) Box<dyn RuntimeSqliteConnection>);

// Direct appends and recoverable preference edits share a durable identity floor.
const AUTHOR_SEQUENCE_HIGH_WATER_SQL: &str = "SELECT MAX(
    COALESCE((SELECT sequence FROM transaction_authors WHERE origin=?1),0),
    COALESCE((SELECT MAX(sequence) FROM originals WHERE origin=?1),0),
    COALESCE((SELECT MAX(sequence) FROM _operit_compacted WHERE origin=?1),0),
    COALESCE((SELECT MAX(last) FROM legacy_receipts WHERE origin=?1),0))";

impl Journal {
    /// Opens the ledger and upgrades old files to incremental page reclamation once.
    pub(crate) fn open(host: &dyn RuntimeStorageHost, root: &str) -> Result<Self, Error> {
        let mut connection = host.openTransactionDatabase(&format!("{root}/transactions.sqlite"))?;
        connection.executeBatch("PRAGMA synchronous=FULL;
            DROP TABLE IF EXISTS transaction_commits;
            PRAGMA auto_vacuum=INCREMENTAL;")?;
        // Existing NONE databases need a rebuild to create SQLite's page-pointer map.
        if connection.query("PRAGMA auto_vacuum", vec![])?[0].valueAt(0)?.asI64()? == 0 {
            connection.executeBatch("VACUUM")?;
        }
        connection.executeBatch("
            CREATE TABLE IF NOT EXISTS originals(
                id TEXT PRIMARY KEY, origin TEXT NOT NULL, sequence INTEGER NOT NULL,
                domain TEXT NOT NULL, header TEXT NOT NULL, original TEXT NOT NULL,
                fingerprint TEXT NOT NULL, pending INTEGER NOT NULL,
                business_time INTEGER NOT NULL, target TEXT NOT NULL, format_version INTEGER NOT NULL,
                UNIQUE(origin, sequence));
            CREATE INDEX IF NOT EXISTS originals_pending ON originals(pending, domain);
            CREATE INDEX IF NOT EXISTS originals_time ON originals(business_time);
            CREATE TABLE IF NOT EXISTS legacy_receipts(origin TEXT, first INTEGER, last INTEGER,
                PRIMARY KEY(origin, first));
            CREATE TABLE IF NOT EXISTS legacy_fingerprints(id TEXT PRIMARY KEY, fingerprint TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS transaction_owners(path TEXT PRIMARY KEY,state TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS transaction_files(path TEXT PRIMARY KEY,encrypted INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS transaction_authors(origin TEXT PRIMARY KEY,sequence INTEGER NOT NULL,logical_time INTEGER NOT NULL);
            CREATE INDEX IF NOT EXISTS originals_target ON originals(target,pending,business_time);
            CREATE TABLE IF NOT EXISTS journal_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
        connection.executeBatch(super::compaction::SCHEMA)?;
        connection.executeBatch("CREATE TABLE IF NOT EXISTS preference_compaction_policy(path TEXT PRIMARY KEY,format INTEGER NOT NULL,safe INTEGER NOT NULL)")?;
        #[cfg(feature = "full")]
        connection.executeBatch(super::file_index::SCHEMA)?;
        Ok(Self(connection))
    }

    /// Returns at most four MiB of free pages during the existing maintenance pass.
    pub(crate) fn reclaim_space(&mut self) -> Result<(), Error> {
        let free = self.0.query("PRAGMA freelist_count", vec![])?[0].valueAt(0)?.asI64()?;
        let page_size = self.0.query("PRAGMA page_size", vec![])?[0].valueAt(0)?.asI64()?;
        if free * page_size >= 256 * 1024 {
            // This PRAGMA yields a row per reclaimed page; consume it through completion.
            self.0.visitRows(&format!("PRAGMA incremental_vacuum({})", (4 * 1024 * 1024 / page_size).max(1)), vec![], &mut |_| Ok(()))?;
        }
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

    /// Validation and publication share a SQL transaction, including duplicate IDs in a batch.
    pub(crate) fn put(tx: &mut dyn RuntimeSqliteTransaction, original: &SyncOperation, stored: &SyncOperation, pending: bool) -> Result<(), Error> {
        if original.originDeviceId.is_empty() || original.originDeviceId.len() > 256 || original.sequence <= 0
            || original.opId != format!("{}:{}", original.originDeviceId, original.sequence) {
            return Err(Error::Message("Invalid transaction identity".into()));
        }
        if super::compaction::retired(tx,original)? { return Ok(()); }
        if !tx.query("SELECT 1 FROM _operit_initialization_coverage WHERE id=?1",vec![text(&original.opId)])?.is_empty() { return Ok(()); }
        let blob_reference = crate::SyncBlobIo::transaction_reference(original).map_err(|error| Error::Message(error))?;
        let canonical = crate::Transaction::canonical_view(original);
        let fingerprint = match blob_reference {
            Some(reference) => reference.contentHash,
            None => crate::Transaction::serialized_digest(&canonical).map_err(Error::Message)?.0,
        };
        let previous = tx.query("SELECT fingerprint,original FROM originals WHERE id=?1 UNION ALL SELECT fingerprint,NULL FROM legacy_fingerprints WHERE id=?1", vec![text(&original.opId)])?;
        for row in &previous {
            if row.valueAt(0)?.asString()? == fingerprint { continue; }
            // The same immutable identity may arrive in a different serialization dialect:
            // object key order inside the payload differs across build vintages, so equal
            // payloads hash differently. A redelivery that is logically equal heals the
            // stored row below instead of wedging the exchange; anything else stays tampering.
            let stored_json = row.valueAt(1)?;
            let tolerant = !stored_json.isNull()
                && serde_json::from_str::<SyncOperation>(&stored_json.asString()?)
                    .ok()
                    .is_some_and(|row_original| {
                        crate::Transaction::hasPlainComparablePayload(&row_original) && row_original == *original
                    });
            if !tolerant {
                return Err(Error::Message(format!("Conflicting immutable operation {}", original.opId)));
            }
        }
        // A completed legacy receipt may have no retained payload. A matching redelivery restores it.
        let completed = !pending || !tx.query("SELECT 1 FROM legacy_receipts WHERE origin=?1 AND first<=?2 AND last>=?2", vec![text(&original.originDeviceId), SqliteValue::Integer(original.sequence)])?.is_empty();
        let header = JournalRecord::parse(&serde_json::to_vec(&canonical)?, 0)?;
        let canonical_stored = crate::Transaction::canonical_view(stored);
        let _changed = tx.execute("INSERT INTO originals(id,origin,sequence,domain,header,original,fingerprint,pending,business_time,target,format_version)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) ON CONFLICT(id) DO UPDATE SET domain=excluded.domain,header=excluded.header,original=excluded.original,
                fingerprint=excluded.fingerprint,business_time=excluded.business_time,target=excluded.target,format_version=excluded.format_version
                WHERE (originals.pending=1 AND originals.original<>excluded.original) OR originals.fingerprint<>excluded.fingerprint", vec![
            text(&original.opId), text(&original.originDeviceId), SqliteValue::Integer(original.sequence), text(&original.domain),
            text(&serde_json::to_string(&header)?), text(&serde_json::to_string(&canonical_stored)?), text(&fingerprint), SqliteValue::Integer(i64::from(!completed)),
            SqliteValue::Integer(crate::Transaction::Revision::fromOperation(original).createdAt),
            text(original.payload.get("storagePath").and_then(serde_json::Value::as_str).unwrap_or(&original.entityId)),
            SqliteValue::Integer(original.payload.get("schemaVersion").and_then(serde_json::Value::as_i64).unwrap_or(0)),
        ])?;
        #[cfg(feature = "full")]
        if _changed > 0 { Self::index_blob_references(tx, &original.opId)?; }
        Ok(())
    }

    pub(crate) fn get(&mut self, id: &str) -> Result<Option<SyncOperation>, Error> {
        self.0.query("SELECT original FROM originals WHERE id=?1", vec![text(id)])?.first()
            .map(|row| Ok(serde_json::from_str(&row.valueAt(0)?.asString()?)?)).transpose()
    }

    /// Replay reads only completed originals for this owner through originals_target.
    pub(crate) fn preference_originals(&mut self, path: &str) -> Result<Vec<SyncOperation>, Error> {
        self.0.query(
            "SELECT original FROM originals WHERE target=?1 AND pending=0 AND domain='preferences' ORDER BY origin,sequence",
            vec![text(path)],
        )?.into_iter().map(|row| Ok(serde_json::from_str(&row.valueAt(0)?.asString()?)?)).collect()
    }

    /// Small headers are enough for export planning; business payloads are read only after selection.
    pub(crate) fn headers(&mut self, pending: Option<bool>) -> Result<Vec<JournalRecord>, Error> {
        let (sql, params) = match pending {
            Some(pending) => ("SELECT header FROM originals WHERE pending=?1 ORDER BY origin,sequence", vec![SqliteValue::Integer(i64::from(pending))]),
            None => ("SELECT header FROM originals ORDER BY origin,sequence", vec![]),
        };
        self.0.query(sql, params)?.into_iter().map(|row| Ok(serde_json::from_str(&row.valueAt(0)?.asString()?)?)).collect()
    }

    /// Uses origin/sequence indexes and exact intervals without decoding already received headers.
    pub(crate) fn headers_since<K: crate::SyncOperationStore::SyncOperationKnowledge>(
        &mut self, clock: &K, domains: &[String], projection: &str, export: bool, floors: &BTreeMap<String,i64>,
    ) -> Result<Vec<JournalRecord>, Error> {
        let mut headers = Vec::new();
        let domains = serde_json::to_string(domains)?;
        let sql = format!("SELECT header FROM originals WHERE origin=?1 AND sequence>=?2
            AND (?3 OR pending=0) AND (?4='[]' OR domain IN (SELECT value FROM json_each(?4)))
            AND ({projection}) AND NOT EXISTS (SELECT 1 FROM json_each(?5) r
                WHERE sequence BETWEEN json_extract(r.value,'$[0]') AND json_extract(r.value,'$[1]'))
            ORDER BY sequence");
        for row in self.0.query("SELECT origin,MAX(sequence) FROM originals GROUP BY origin", vec![])? {
            let origin = row.valueAt(0)?.asString()?;
            let Some(next) = clock.nextMissingSequence(&origin, floors.get(&origin).copied().unwrap_or(0)) else { continue; };
            if next > row.valueAt(1)?.asI64()? { continue; }
            for row in self.0.query(&sql, vec![text(&origin),SqliteValue::Integer(next),
                SqliteValue::Integer(i64::from(export)),text(&domains),text(&serde_json::to_string(&clock.knownRanges(&origin))?)])? {
                headers.push(serde_json::from_str(&row.valueAt(0)?.asString()?)?);
            }
        }
        Ok(headers)
    }

    pub(crate) fn pending_ids(&mut self) -> Result<Vec<String>, Error> {
        self.0.query("SELECT id FROM originals WHERE pending=1 ORDER BY id", vec![])?.into_iter()
            .map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
    }

    // 0 = applied, 1 = retryable, 2 = skipped until file correction. All retain their receipts.
    pub(crate) fn skip(&mut self, operations: &[SyncOperation]) -> Result<(), Error> {
        self.transaction(|tx| {
            for operation in operations {
                tx.execute("UPDATE originals SET pending=2 WHERE id=?1 AND pending=1", vec![text(&operation.opId)])?;
            }
            Ok(())
        })
    }

    pub(crate) fn skipped_ids(&mut self, domain: Option<&str>) -> Result<Vec<String>, Error> {
        self.0.query("SELECT id FROM originals WHERE pending=2 AND (?1 IS NULL OR domain=?1) ORDER BY id",
            vec![domain.map(text).unwrap_or(SqliteValue::Null)])?.into_iter()
            .map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
    }

    pub(crate) fn complete(&mut self, operations: &[SyncOperation]) -> Result<(), Error> {
        self.transaction(|tx| {
            for operation in operations {
                // Blob-transported operations carry the content hash as their fingerprint,
                // matching the reception fingerprint instead of the transport envelope bytes.
                let fingerprint = crate::Transaction::operation_digest(operation).map_err(Error::Message)?;
                let rows = tx.query("SELECT fingerprint,original FROM originals WHERE id=?1", vec![text(&operation.opId)])?;
                if rows.is_empty() && (super::compaction::retired(tx,operation)? || !tx.query("SELECT 1 FROM _operit_initialization_coverage WHERE id=?1",vec![text(&operation.opId)])?.is_empty()) { continue; }
                let row = rows.first().ok_or_else(|| Error::Message(format!("Unreceived operation {}", operation.opId)))?;
                if row.valueAt(0)?.asString()? != fingerprint {
                    // Same identity, different serialization dialect (see put): accept the
                    // application when the stored payload is logically equal, otherwise the
                    // content was replaced and stays a hard conflict.
                    let stored_json = row.valueAt(1)?;
                    let tolerant = !stored_json.isNull()
                        && serde_json::from_str::<SyncOperation>(&stored_json.asString()?)
                            .ok()
                            .is_some_and(|row_original| {
                                crate::Transaction::hasPlainComparablePayload(&row_original) && row_original == *operation
                            });
                    if !tolerant {
                        return Err(Error::Message(format!("Conflicting immutable operation {}", operation.opId)));
                    }
                }
                tx.execute("UPDATE originals SET pending=0 WHERE id=?1", vec![text(&operation.opId)])?;
                #[cfg(feature = "full")]
                Self::compact_file(tx, operation)?;
                // SQL owners export through their own source; this journal only carries pending reception.
                if matches!(operation.domain.as_str(), "chat" | "plugin_storage") {
                    Self::retire_ids(tx,std::iter::once(operation.opId.clone()))?;
                }
            }
            Ok(())
        })
    }

    pub(crate) fn receipt(&mut self) -> Result<SyncReceipt, Error> {
        let mut receipt = SyncReceipt::default();
        self.0.visitRows("SELECT origin,first,last FROM legacy_receipts", vec![], &mut |row| {
            receipt.observeRange(&row.valueAt(0)?.asString()?, row.valueAt(1)?.asI64()?, row.valueAt(2)?.asI64()?);
            Ok(())
        })?;
        self.0.visitRows("SELECT origin,sequence FROM originals UNION SELECT origin,sequence FROM _operit_compacted ORDER BY origin,sequence", vec![], &mut |row| {
            receipt.observe(&row.valueAt(0)?.asString()?, row.valueAt(1)?.asI64()?);
            Ok(())
        })?;
        self.0.visitRows("SELECT id FROM _operit_initialization_coverage", vec![], &mut |row| {
            super::compaction::observe_id(&mut receipt,&row.valueAt(0)?.asString()?);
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
    pub(crate) fn owner_state(&mut self, path: &str) -> Result<Option<super::kernel::OwnerState>, Error> {
        self.0.query("SELECT state FROM transaction_owners WHERE path=?1", vec![text(path)])?.first()
            .map(|row| Ok(serde_json::from_str(&row.valueAt(0)?.asString()?)?)).transpose()
    }

    pub(crate) fn save_owner(tx: &mut dyn RuntimeSqliteTransaction, state: &super::kernel::OwnerState) -> Result<(), Error> {
        tx.execute("INSERT INTO transaction_owners(path,state) VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET state=excluded.state",
            vec![text(&state.current.data.owner.path), text(&serde_json::to_string(state)?)])?;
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

    // Legacy target falls back to entityId; only explicit preference routes identify files here.
    pub(crate) fn owner_paths(&mut self) -> Result<Vec<String>, Error> {
        self.0.query("SELECT path FROM transaction_owners UNION SELECT target FROM originals WHERE pending<>0 AND domain='preferences' AND json_type(header,'$.route.storage_path')='text' AND target<>'' ORDER BY path", vec![])?.iter()
            .map(|row| Ok(row.valueAt(0)?.asString()?)).collect()
    }

    pub(crate) fn mark_complete(tx: &mut dyn RuntimeSqliteTransaction, ids: &[String]) -> Result<(), Error> {
        for id in ids { tx.execute("UPDATE originals SET pending=0 WHERE id=?1", vec![text(id)])?; }
        Ok(())
    }
}

impl Journal {
    pub(crate) fn files(&mut self) -> Result<BTreeMap<String,bool>, Error> {
        self.0.query("SELECT path,encrypted FROM transaction_files ORDER BY path", vec![])?.iter()
            .map(|row| Ok((row.valueAt(0)?.asString()?, row.valueAt(1)?.asI64()? != 0))).collect()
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
        for id in covered {
            tx.execute("INSERT OR IGNORE INTO _operit_initialization_coverage VALUES(?1)",vec![text(id)])?;
        }
        for path in paths {
            let ids = tx.query("SELECT id FROM originals WHERE target=?1 AND domain='preferences'",vec![text(path)])?.into_iter()
                .map(|row|row.valueAt(0)?.asString()).collect::<Result<Vec<_>,_>>()?;
            Self::retire_ids(tx,ids.into_iter().filter(|id|covered.contains(id)))?;
        }
        Ok(())
    }

    /// Upgrade the old duplicate SQL archive once. Completed SQL commits belong to their source.
    pub(crate) fn reclaim_sql_copies(&mut self) -> Result<(),Error> {
        self.transaction(|tx| {
            if !tx.query("SELECT 1 FROM journal_meta WHERE key='sql_sources_own_completed'",vec![])?.is_empty() { return Ok(()); }
            let ids = tx.query("SELECT id FROM originals WHERE pending=0 AND domain IN ('chat','plugin_storage')",vec![])?.into_iter()
                .map(|row|row.valueAt(0)?.asString()).collect::<Result<Vec<_>,_>>()?;
            Self::retire_ids(tx,ids)?;
            tx.execute("INSERT INTO journal_meta VALUES('sql_sources_own_completed','1')",vec![])?;
            Ok(())
        })
    }
}
