//! Incremental, immutable chat baselines. The local index is a rebuildable work queue;
//! only the committed initialization and its exact coverage authorize retirement.
use super::{
    CanonicalValue, Cell, Data, SqlDataset,
    compaction::{self, Coverage, Initialization},
    sql_error,
    sql_snapshot::{self, SqlSnapshot},
};
use crate::{
    RuntimeFileSyncStore::{RuntimeFileSyncReference as Blob, RuntimeFileSyncStore as Files},
    RuntimeStorageHost::storageOperation,
    SqliteStore::{SqliteRowGet, SqliteStore, SqliteStoreError, SqliteTransaction},
    SyncOperationStore::SyncOperation,
    sqliteParams,
};
use operit_host_api::RuntimeStorageHost;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

type DbResult<T> = Result<T, SqliteStoreError>;
type Columns = BTreeMap<String, Vec<String>>;
const HOUR: i64 = 3_600_000;
const BLOCK: usize = 1024 * 1024;
const ROW_PAGE: usize = 64;
const GROUP_BATCH: usize = 32;
const WRITE_BATCH_BYTES: usize = 8 * BLOCK;
const MANIFEST_VERSION: i32 = 3;
const CANDIDATES: &str =
    "SELECT opId,originDeviceId,sequence,createdAt FROM _operit_chat_live WHERE createdAt<=?1";
const RETIRE: &str =
    "INSERT INTO _operit_chat_reclaim SELECT opId FROM _operit_chat_live WHERE createdAt<=?1";

// Stable wire tags, chat keys, hour sources and primary-key order within each group.
const TABLES: [(&str, &str, &str, &str); 5] = [
    ("chats", "id", "createdAt", "id"),
    ("messages", "chatId", "timestamp", "timestamp,messageId"),
    (
        "message_variants",
        "chatId",
        "messageTimestamp",
        "messageTimestamp,variantIndex,variantId",
    ),
    (
        "message_parts",
        "chatId",
        "messageTimestamp",
        "messageTimestamp,variantIndex,partId",
    ),
    (
        "sync_sql_versions",
        "chatId",
        "timestamp",
        "kind,timestamp,variantIndex",
    ),
];

/// The immutable header binds all positional rows to their schema and replay metadata.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    columns: Columns,
    metadata: Blob,
    blocks: Vec<Blob>,
}

impl Manifest {
    /// Reject oversized blocks from both the local index and peer manifests.
    fn validate(&self) -> Result<(), String> {
        let max = sql_snapshot::MAX_ROW_BYTES as i64 + 2; // table tag and newline
        if self.blocks.iter().any(|r| !(1..=max).contains(&r.size)) {
            return Err("Invalid chat block size".into());
        }
        for r in self.blocks.iter().chain([&self.metadata]) {
            crate::SyncBlobIo::validateBlobReference(r)?;
        }
        Ok(())
    }

    /// Include the replay metadata in the same lease or transfer as the business rows.
    fn into_blobs(mut self) -> Vec<Blob> {
        self.blocks.push(self.metadata);
        self.blocks
    }
}

/// Read the schema that owns the positional cells in every block.
fn columns(tx: &mut SqliteTransaction<'_>) -> DbResult<Columns> {
    TABLES
        .iter()
        .map(|(table, ..)| {
            let names = sql_snapshot::column_names(tx, table)?;
            if names.is_empty() {
                return Err(sql_error("Missing chat block table"));
            }
            Ok((table.to_string(), names))
        })
        .collect()
}

/// Backups carry the database but not its external blobs. Also invalidate in-flight captures.
pub(crate) fn invalidate_restored_index(tx: &mut SqliteTransaction<'_>) -> DbResult<()> {
    if tx
        .queryOne(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='_operit_chat_blocks'",
            vec![],
        )?
        .is_some()
    {
        tx.execute(
            "UPDATE _operit_chat_blocks SET refs=NULL,stamp=hex(randomblob(16))",
            vec![],
        )?;
    }
    Ok(())
}

/// Independent invalidation survives ordinary state-index refreshes and process restarts.
/// A moved key invalidates both groups. Rebuilding the index never changes a sealed manifest.
fn prepare(tx: &mut SqliteTransaction<'_>) -> DbResult<()> {
    tx.execute("CREATE TABLE IF NOT EXISTS _operit_chat_blocks(
        chat TEXT NOT NULL, slot INTEGER NOT NULL, stamp TEXT NOT NULL DEFAULT (hex(randomblob(16))),
        refs TEXT, PRIMARY KEY(chat,slot)) WITHOUT ROWID", vec![])?;
    tx.execute("CREATE TABLE IF NOT EXISTS _operit_chat_block_layout(id INTEGER PRIMARY KEY,layout TEXT NOT NULL)", vec![])?;
    let layout = serde_json::to_string(&(2, columns(tx)?)).map_err(sql_error)?;
    if tx.queryOne("SELECT 1 FROM _operit_chat_block_layout WHERE id=1 AND layout=?1
        AND (SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name GLOB '_operit_block_*')=?2",
        sqliteParams![layout, (TABLES.len() * 3) as i64])?.is_some() {
        return Ok(());
    }
    tx.execute("DELETE FROM _operit_chat_blocks", vec![])?;
    for (table, chat, time, _) in TABLES {
        tx.execute(&format!("INSERT OR IGNORE INTO _operit_chat_blocks(chat,slot) SELECT DISTINCT {chat}, {time}/{HOUR} FROM {table}"),vec![])?;
        let dirty = |side: &str| {
            format!(
                "INSERT INTO _operit_chat_blocks(chat,slot) VALUES({side}.{chat},{side}.{time}/{HOUR}) ON CONFLICT(chat,slot) DO UPDATE SET stamp=excluded.stamp,refs=NULL;"
            )
        };
        for (event, body) in [
            ("INSERT", dirty("NEW")),
            ("DELETE", dirty("OLD")),
            ("UPDATE", dirty("OLD") + &dirty("NEW")),
        ] {
            let name = format!("_operit_block_{table}_{event}");
            tx.execute(&format!("DROP TRIGGER IF EXISTS {name}"), vec![])?;
            tx.execute(
                &format!("CREATE TRIGGER {name} AFTER {event} ON {table} BEGIN {body} END"),
                vec![],
            )?;
        }
    }
    tx.execute(
        "INSERT OR REPLACE INTO _operit_chat_block_layout VALUES(1,?1)",
        sqliteParams![layout],
    )?;
    Ok(())
}

/// Read a bounded page at a time; never keep a chat transaction open during blob I/O.
/// SQLite integer division truncates towards zero, including times before the epoch.
async fn encode(
    store: &SqliteStore,
    files: &Files,
    chat: &str,
    slot: i64,
    mut emit: impl AsyncFnMut(Vec<u8>) -> DbResult<()>,
) -> DbResult<()> {
    let base = slot * HOUR;
    let low = if slot <= 0 {
        base.saturating_sub(HOUR - 1)
    } else {
        base
    };
    let high = if slot >= 0 {
        base.saturating_add(HOUR - 1)
    } else {
        base
    };
    let mut buf = Vec::new();
    for (tag, (table, key, time, order)) in TABLES.iter().enumerate() {
        let sql = format!(
            "SELECT * FROM {table} WHERE {key}=?1 AND {time} BETWEEN ?2 AND ?3 ORDER BY {order} LIMIT {ROW_PAGE} OFFSET ?4"
        );
        let mut offset = 0i64;
        loop {
            let rows = store.queryRows(&sql, sqliteParams![chat, low, high, offset]).await?;
            let count = rows.len();
            for row in rows {
                let encoded = sql_snapshot::encode_row(row.values).map_err(sql_error)?;
                if !buf.is_empty() && buf.len() + encoded.len() + 2 > BLOCK {
                    emit(std::mem::take(&mut buf)).await?;
                }
                buf.push(b'0' + tag as u8);
                buf.extend_from_slice(encoded.as_bytes());
                buf.push(b'\n');
            }
            if count < ROW_PAGE {
                break;
            }
            offset += count as i64;
            files.yieldStorageTurn().await?;
        }
    }
    if !buf.is_empty() {
        emit(buf).await?;
    }
    Ok(())
}

/// Cache a group only if no row in it changed during paged reads or publication.
async fn refresh(store: &SqliteStore, files: &Files) -> DbResult<()> {
    store.runTransaction(prepare).await?;
    let dirty = store.queryRows(
        "SELECT chat,slot,stamp FROM _operit_chat_blocks WHERE refs IS NULL ORDER BY chat,slot",
        vec![],
    ).await?;
    for (index, group) in dirty.chunks(GROUP_BATCH).enumerate() {
        if index > 0 { files.yieldStorageTurn().await?; }
        let mut ready = Vec::new();
        let mut pending = Vec::new();
        let mut bytes = 0;
        let mut blocks = Vec::new();
        for row in group {
            let chat: String = row.get(0)?;
            let slot: i64 = row.get(1)?;
            let start = blocks.len() + pending.len();
            encode(store, files, &chat, slot, async |block| {
                // One busy hour can span many blocks. Never buffer the whole group.
                if bytes + block.len() > WRITE_BATCH_BYTES {
                    blocks.extend(files.storeChatBlocks(std::mem::take(&mut pending)).await.map_err(sql_error)?);
                    bytes = 0;
                }
                bytes += block.len();
                pending.push(block);
                Ok(())
            }).await?;
            ready.push((
                chat,
                slot,
                row.get::<_, String>(2)?,
                start..blocks.len() + pending.len(),
            ));
        }
        blocks.extend(files.storeChatBlocks(pending).await.map_err(sql_error)?);
        store.runTransaction(move |tx| {
            for (chat, slot, stamp, range) in ready {
                if range.is_empty() {
                    tx.execute("DELETE FROM _operit_chat_blocks WHERE chat=?1 AND slot=?2 AND stamp=?3",
                        sqliteParams![chat, slot, stamp])?;
                } else {
                    let refs = serde_json::to_string(&blocks[range]).map_err(sql_error)?;
                    tx.execute("UPDATE _operit_chat_blocks SET refs=?4 WHERE chat=?1 AND slot=?2 AND stamp=?3",
                        sqliteParams![chat, slot, stamp, refs])?;
                }
            }
            Ok(())
        }).await?;
    }
    Ok(())
}

/// A dirty group makes the complete logical image unavailable, not empty.
fn image(tx: &mut SqliteTransaction<'_>) -> DbResult<Option<Vec<Blob>>> {
    let mut blocks = Vec::new();
    for row in tx.queryRows(
        "SELECT refs FROM _operit_chat_blocks ORDER BY chat,slot",
        vec![],
    )? {
        let Some(refs) = row.get::<_, Option<String>>(0)? else {
            return Ok(None);
        };
        blocks.extend(serde_json::from_str::<Vec<Blob>>(&refs).map_err(sql_error)?);
    }
    Ok(Some(blocks))
}

/// V3 keeps the exact sparse coverage in the same form as the SQL index.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    data: Data,
    coverage: Coverage,
}

/// Bind both the metadata format and the complete block list to the initialization ID.
fn origin(version: i32, payload: &Value) -> Result<String, String> {
    let tag = match version {
        2 => "chat-blocks-v2",
        MANIFEST_VERSION => "chat-blocks-v3",
        _ => return Err("Unknown chat block format".into()),
    };
    Ok(format!(
        "~init:{}",
        super::digest(&(tag, CanonicalValue(payload)))?
    ))
}

/// Fingerprint the complete logical manifest independently of prior generations.
fn operation(data: &Data, manifest: &Manifest, version: i32) -> Result<SyncOperation, String> {
    let payload = serde_json::to_value(manifest).map_err(|e| e.to_string())?;
    let mut op = sql_snapshot::initialization_header(data, "chat", origin(version, &payload)?);
    op.schemaVersion = version;
    op.payload = payload;
    Ok(op)
}

/// Prepared outside the delivery lock and consumed once against the original store.
pub struct ChatSeal<'a> {
    dataset: SqlDataset<'a>,
    cutoff: i64,
    anchor: Option<String>,
    operation: SyncOperation,
    replacement: Option<Metadata>,
}

/// Detect a concurrent restore, correction or rotation, including an unpublished baseline.
fn anchor(tx: &mut SqliteTransaction<'_>) -> DbResult<Option<String>> {
    tx.queryOne(
        "SELECT data FROM _operit_initialization_metadata WHERE id=1",
        vec![],
    )?
    .map(|row| row.get(0))
    .transpose()
}

impl<'a> ChatSeal<'a> {
    /// Reuse a complete baseline when only its already captured suffix has expired.
    pub(crate) async fn prepare(
        dataset: SqlDataset<'a>,
        cutoff: i64,
        files: &Files,
    ) -> Result<Option<Self>, String> {
        if !dataset.has_expired(CANDIDATES, cutoff).await? {
            return Ok(None);
        }
        let existing = dataset
            .store
            .runTransaction(move |tx| {
                let coverage = Coverage::read(tx)?;
                for row in tx.queryRows(CANDIDATES, sqliteParams![cutoff])? {
                    if !coverage.contains(&row.get::<_, String>(0)?) {
                        return Ok(None);
                    }
                }
                let Some(op) = compaction::initialization(tx)? else {
                    return Ok(None);
                };
                Ok(Some((op, anchor(tx)?)))
            })
            .await
            .map_err(|e| e.to_string())?;
        let (operation, anchor, replacement, blobs) = if let Some((op, anchor)) = existing {
            let blobs = match references(&op)? {
                Some(blocks) => blocks,
                None => Files::requiredBlob(&op)?.into_iter().collect(),
            };
            (op, anchor, None, blobs)
        } else {
            let Some((anchor, metadata, manifest)) = capture(&dataset, files).await? else {
                return Ok(None);
            };
            let op = operation(&metadata.data, &manifest, MANIFEST_VERSION)?;
            (op, anchor, Some(metadata), manifest.into_blobs())
        };
        // Pin every carrier, including reused blocks, before retiring originals.
        for present in files.blobPresence(&blobs).await? {
            if !present? {
                return Err("Missing chat initialization blob".into());
            }
        }
        Ok(Some(Self {
            dataset,
            cutoff,
            anchor,
            operation,
            replacement,
        }))
    }

    /// Recheck both the immutable base and every newly eligible ID after delivery resumes.
    pub async fn commit(self) -> Result<bool, String> {
        let Self { dataset, cutoff, anchor: expected_anchor, operation, replacement } = self;
        dataset.commit_expired(cutoff, CANDIDATES, RETIRE, move |dataset, tx, expired, previous| {
            if anchor(tx)? != expected_anchor { return Ok(false); }
            let op = &operation;
            let Some(metadata) = &replacement else {
                return Ok(previous.covers(expired) && tx.queryOne(
                    "SELECT 1 FROM _operit_transaction_initialization WHERE id=1 AND operation_id=?1",
                    sqliteParams![op.opId])?.is_some());
            };
            if !metadata.coverage.covers(expired) || !current(tx, op)? { return Ok(false); }
            dataset.discard_frozen(tx)?;
            compaction::save_indexed_initialization(tx, op, &metadata.coverage, &metadata.data)?;
            Ok(true)
        }).await
    }
}

/// Take replay metadata and the complete immutable block list at one SQL boundary.
async fn capture(
    dataset: &SqlDataset<'_>,
    files: &Files,
) -> Result<Option<(Option<String>, Metadata, Manifest)>, String> {
    refresh(dataset.store, files).await.map_err(|e| e.to_string())?;
    let view = dataset
        .run_transaction(move |dataset, tx| {
            let Some(blocks) = image(tx)? else {
                return Ok(None);
            };
            let (snapshot, coverage) = dataset.manifest_metadata(tx)?;
            if snapshot.damage.is_some() {
                return Ok(None);
            }
            let replay = Metadata { data: snapshot.data, coverage };
            Ok(Some((anchor(tx)?, replay, columns(tx)?, blocks)))
        })
            .await
        .map_err(|e| e.to_string())?;
    let Some((anchor, replay, columns, blocks)) = view else {
        return Ok(None);
    };
    replay.coverage.validate_manifest()?;
    let (metadata, replay) = files.storeJsonBlobRetainingValue(replay).await?;
    let manifest = Manifest { columns, metadata, blocks };
    manifest.validate()?;
    Ok(Some((anchor, replay, manifest)))
}

/// Recheck every referenced group under the transaction that retires the originals.
pub(crate) fn current(tx: &mut SqliteTransaction<'_>, op: &SyncOperation) -> DbResult<bool> {
    let Some(blocks) = image(tx)? else {
        return Ok(false);
    };
    Ok(
        op.payload["blocks"] == serde_json::to_value(blocks).map_err(sql_error)?
            && op.payload["columns"] == serde_json::to_value(columns(tx)?).map_err(sql_error)?,
    )
}

/// Version one remains the original single-file SQL initialization format.
pub(crate) fn is_manifest(op: &SyncOperation) -> bool {
    op.domain == "chat"
        && op.isSqlInitialization()
        && matches!(op.schemaVersion, 2 | MANIFEST_VERSION)
}

/// Validate the advertised identity before scheduling any peer transfers.
fn parse(op: &SyncOperation) -> Result<Manifest, String> {
    let m = Manifest::deserialize(&op.payload).map_err(|e| e.to_string())?;
    let origin = origin(op.schemaVersion, &op.payload)?;
    if !is_manifest(op)
        || op.originDeviceId != origin
        || op.opId != format!("{origin}:1")
        || op.sequence != 1
        || op.entityId != operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH
        || m.columns.len() != TABLES.len()
        || TABLES.iter().any(|(t, ..)| !m.columns.contains_key(*t))
    {
        return Err("Invalid chat block manifest".into());
    }
    m.validate()?;
    Ok(m)
}

/// The receiver can skip any content-addressed block it already holds.
pub(crate) fn references(op: &SyncOperation) -> Result<Option<Vec<Blob>>, String> {
    if !is_manifest(op) {
        return Ok(None);
    }
    Ok(Some(parse(op)?.into_blobs()))
}

/// Verify all blobs and typed cells in private staging before the normal installation/replay CAS.
pub(crate) async fn decode(
    storage: Arc<dyn RuntimeStorageHost>,
    op: &SyncOperation,
) -> Result<Initialization, String> {
    let manifest = parse(op)?;
    let files = Files::new(storage.clone(), "runtime/sync");
    let mut init: Initialization = if op.schemaVersion == 2 {
        files.readJsonBlob(&manifest.metadata).await?
    } else {
        let Metadata { data, coverage } = files.readJsonBlob(&manifest.metadata).await?;
        coverage.validate_manifest()?;
        Initialization {
            data,
            covered: coverage.into_ids(),
            definition: None,
        }
    };
    if init.definition.is_some()
        || !init.data.values.is_empty()
        || operation(&init.data, &manifest, op.schemaVersion)? != *op
    {
        return Err("Invalid chat block initialization".into());
    }
    let mut blocks = Vec::with_capacity(manifest.blocks.len());
    for blob in manifest.blocks {
        let path = files.blobReadPath(&blob.contentHash).await?;
        blocks.push((blob, path));
    }
    // The private writer belongs to the storage task and never takes the live database lock.
    let host = storage.clone();
    let stage = storageOperation(storage.as_ref(), "decode chat blocks", move || -> Result<_, String> {
        let (mut stage, mut writer) = SqlSnapshot::new(host.clone())?;
        stage.columns = manifest.columns;
        SqliteTransaction::run(writer.as_mut(), |tx| {
            for (blob, path) in blocks {
                let bytes = host.readBytes(&path).map_err(|error| sql_error(format!("blob {}: {error}", blob.contentHash)))?;
                crate::SyncBlobIo::verifyBlob(&blob, &bytes).map_err(sql_error)?;
                if bytes.last() != Some(&b'\n') {
                    return Err(sql_error("Incomplete chat block"));
                }
                for line in bytes[..bytes.len() - 1].split(|b| *b == b'\n') {
                    let (&tag, row) = line.split_first().ok_or_else(|| sql_error("Empty chat block row"))?;
                    let name = TABLES
                        .get(tag.wrapping_sub(b'0') as usize)
                        .ok_or_else(|| sql_error("Invalid chat block table"))?
                        .0;
                    let cells: Vec<Cell> = serde_json::from_slice(row).map_err(sql_error)?;
                    if cells.len() != stage.columns[name].len()
                        || serde_json::to_vec(&cells).map_err(sql_error)? != row
                    {
                        return Err(sql_error("Invalid chat block row"));
                    }
                    SqlSnapshot::insert(tx, name, &cells)?;
                }
            }
            Ok(())
        }).map_err(|error| error.to_string())?;
        Ok(Arc::new(stage))
    }).await.map_err(|error| error.to_string())??;
    init.data.sql = Some(stage);
    Ok(init)
}
