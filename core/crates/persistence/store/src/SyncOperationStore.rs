use operit_host_api::AtomicCounter::AtomicU64;
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::io::{BufReader, Write};
use crate::LegacyTransactionImport::{JournalLines, JournalReader, JournalRecord, JOURNAL_READ_BYTES};

use operit_host_api::RuntimeStorageHost;
use operit_host_api::TimeUtils::tryCurrentTimeMillis;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_PREFERENCES_PAYLOADS_DIR_PATH;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN;
use crate::NetworkControlReadModel::{
    beginControlWrite, controlModelSlot,
    NetworkControlReadModel,
};
use crate::PreferencesEncryption::PreferencesEncryption;
use crate::RuntimeStorageHost::runtimeStoragePath;
use crate::RuntimeStorePaths::RuntimeStorePaths;

#[derive(Debug, Error)]
pub enum SyncOperationStoreError {
    #[error("host error: {0}")]
    Host(#[from] operit_host_api::HostError),
    #[error("journal I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Message(String),
}

/// Largest serialized operation page one synchronization exchange materializes.
/// The transport splits this page into messages sized for the active connection.
pub const DEFAULT_SYNC_PAGE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncClock {
    pub sequences: BTreeMap<String, i64>,
}

impl SyncClock {
    /// Creates an empty vector clock with no device sequence entries.
    pub fn empty() -> Self {
        Self {
            sequences: BTreeMap::new(),
        }
    }

    /// Returns the last known sequence for a device.
    pub fn sequenceFor(&self, deviceId: &str) -> i64 {
        match self.sequences.get(deviceId) {
            Some(sequence) => *sequence,
            None => 0,
        }
    }

    /// Records the last known sequence for a device.
    pub fn setSequence(&mut self, deviceId: impl Into<String>, sequence: i64) {
        self.sequences.insert(deviceId.into(), sequence);
    }

    /// Returns whether this clock has observed every sequence required by another clock.
    pub fn includes(&self, required: &Self) -> bool {
        required
            .sequences
            .iter()
            .all(|(deviceId, sequence)| self.sequenceFor(deviceId) >= *sequence)
    }

    /// Keeps only sequences this device authored. Applied peer operations also
    /// advance their origins here, but they are not work this device still
    /// owes its peers, so change summaries exclude them.
    pub fn retainAuthoredBy(&mut self, deviceId: &str, nodeId: &str) {
        self.sequences
            .retain(|origin, _| origin.starts_with(deviceId) || origin == nodeId);
    }
}

/// Supplies operation membership independently of an application's materialization clock.
pub trait SyncOperationKnowledge {
    /// Returns the prefix below which every source sequence is already known.
    fn sequenceFor(&self, origin: &str) -> i64;
    /// Reports whether this exact source operation is already durably known.
    fn containsSequence(&self, origin: &str, sequence: i64) -> bool;
    /// Finds the next missing sequence after a cursor, skipping known intervals.
    fn nextMissingSequence(&self, origin: &str, after: i64) -> Option<i64>;
    /// Returns exact received intervals for SQL-side export filtering.
    fn knownRanges(&self, origin: &str) -> Vec<[i64; 2]>;
}

impl SyncOperationKnowledge for SyncClock {
    /// Converts a contiguous clock prefix into exact intervals.
    fn knownRanges(&self, origin: &str) -> Vec<[i64; 2]> {
        let end = self.sequenceFor(origin);
        if end > 0 { vec![[1, end]] } else { vec![] }
    }
    /// Reads the contiguous observation boundary used by store callers.
    fn sequenceFor(&self, origin: &str) -> i64 {
        SyncClock::sequenceFor(self, origin)
    }
    /// Tests membership in a complete observed prefix.
    fn containsSequence(&self, origin: &str, sequence: i64) -> bool {
        sequence <= self.sequenceFor(origin)
    }
    /// Skips the complete observed prefix before scanning source records.
    fn nextMissingSequence(&self, origin: &str, after: i64) -> Option<i64> {
        after.max(self.sequenceFor(origin)).checked_add(1)
    }
}

/// Advertises exact durable receipts, including gaps between independent stores.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReceipt {
    pub ranges: BTreeMap<String, Vec<[i64; 2]>>,
}

impl SyncReceipt {
    /// Rejects malformed ranges rather than acknowledging an ambiguous interval.
    pub fn validate(&self) -> Result<(), String> {
        for (origin, ranges) in &self.ranges {
            if origin.is_empty() || origin.len() > 256 {
                return Err("Invalid synchronization receipt origin".into());
            }
            let mut previous = 0i64;
            for [start, end] in ranges {
                if *start <= 0 || end < start || *start <= previous {
                    return Err(format!(
                        "Invalid synchronization receipt ranges for {origin}"
                    ));
                }
                previous = *end;
            }
        }
        Ok(())
    }
    /// Requires every exact interval; a later sequence never hides a gap.
    pub fn includes(&self, required: &Self) -> bool {
        required.ranges.iter().all(|(origin, ranges)| ranges.iter().all(|[start, end]| {
            let mut cursor = *start;
            for [first, last] in self.ranges.get(origin).into_iter().flatten() {
                if *last < cursor { continue; }
                if *first > cursor { return false; }
                if *last >= *end { return true; }
                cursor = last.saturating_add(1);
            }
            false
        }))
    }
    /// Adds one committed operation without acknowledging any missing predecessor.
    pub fn observe(&mut self, origin: &str, sequence: i64) {
        // Ordered journal and SQL scans usually extend the last interval by one.
        if let Some(last) = self.ranges.get_mut(origin).and_then(|ranges| ranges.last_mut()) {
            if last[1].checked_add(1) == Some(sequence) {
                last[1] = sequence;
                return;
            }
        }
        self.observeRange(origin, sequence, sequence);
    }
    /// Unions one durable source interval with the existing exact intervals.
    pub fn observeRange(&mut self, origin: &str, start: i64, end: i64) {
        let ranges = self.ranges.entry(origin.to_owned()).or_default();
        let first = ranges.partition_point(|range| range[1].saturating_add(1) < start);
        let mut merged = [start, end];
        let mut last = first;
        while last < ranges.len() && ranges[last][0] <= merged[1].saturating_add(1) {
            merged[0] = merged[0].min(ranges[last][0]);
            merged[1] = merged[1].max(ranges[last][1]);
            last += 1;
        }
        ranges.splice(first..last, [merged]);
    }
    /// Combines receipts from journals and transactional storage engines.
    pub fn merge(&mut self, other: Self) {
        for (origin, ranges) in other.ranges {
            for [start, end] in ranges {
                self.observeRange(&origin, start, end);
            }
        }
    }
}

impl SyncOperationKnowledge for SyncReceipt {
    /// Preserves sparse holes when planning exports in SQL.
    fn knownRanges(&self, origin: &str) -> Vec<[i64; 2]> {
        self.ranges.get(origin).cloned().unwrap_or_default()
    }
    /// Returns only an actually received prefix, leaving sparse gaps requestable.
    fn sequenceFor(&self, origin: &str) -> i64 {
        match self.ranges.get(origin).and_then(|ranges| ranges.first()) {
            Some([1, end]) => *end,
            _ => 0,
        }
    }
    /// Tests exact membership even when later operations have already arrived.
    fn containsSequence(&self, origin: &str, sequence: i64) -> bool {
        let Some(ranges) = self.ranges.get(origin) else {
            return false;
        };
        let index = ranges.partition_point(|range| range[0] <= sequence);
        index > 0 && sequence <= ranges[index - 1][1]
    }
    /// Skips an exact known interval without skipping its missing predecessor.
    fn nextMissingSequence(&self, origin: &str, after: i64) -> Option<i64> {
        let next = after.checked_add(1)?;
        let Some(ranges) = self.ranges.get(origin) else {
            return Some(next);
        };
        let index = ranges.partition_point(|range| range[0] <= next);
        if index > 0 && next <= ranges[index - 1][1] {
            ranges[index - 1][1].checked_add(1)
        } else {
            Some(next)
        }
    }
}

/// Declares whether one operation is a replaceable entity state or an ordered transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncOperationSemantics {
    /// Replaces one declared entity state according to its owner's conflict order.
    EntityState,
    /// Preserves an immutable ordered mutation for replay and commits the owner's resolved plan atomically.
    /// Conflict resolution belongs to the owner; this flag does not declare cross-dataset atomicity.
    Transaction,
}

impl SyncOperationSemantics {
    /// Returns the canonical SQL storage value for this operation semantic.
    #[allow(non_snake_case)]
    pub const fn storageValue(self) -> &'static str {
        match self {
            Self::EntityState => "entity_state",
            Self::Transaction => "transaction",
        }
    }

    /// Parses one canonical SQL storage value into operation semantics.
    #[allow(non_snake_case)]
    pub fn fromStorageValue(value: &str) -> Result<Self, String> {
        match value {
            "entity_state" => Ok(Self::EntityState),
            "transaction" => Ok(Self::Transaction),
            other => Err(format!("unsupported sync operation semantics: {other}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOperation<P = Value> {
    pub opId: String,
    pub originDeviceId: String,
    pub sequence: i64,
    pub domain: String,
    pub entityType: String,
    pub entityId: String,
    pub operation: String,
    pub semantics: SyncOperationSemantics,
    pub payload: P,
    pub createdAt: i64,
    pub schemaVersion: i32,
}

impl SyncOperation {
    /// Moves the existing JSON payload into its wire envelope instead of serializing a copy.
    pub fn intoValue(mut self) -> Result<Value, serde_json::Error> {
        let payload = std::mem::take(&mut self.payload);
        let mut value = serde_json::to_value(self)?;
        value["payload"] = payload;
        Ok(value)
    }
}

impl<P> SyncOperation<P> {
    /// Checks the immutable identity shared by every storage owner.
    pub(crate) fn validateIdentity(&self) -> Result<(), SyncOperationStoreError> {
        if self.originDeviceId.is_empty() || self.originDeviceId.len() > 256 || self.sequence <= 0
            || self.opId != format!("{}:{}",self.originDeviceId,self.sequence) {
            return Err(SyncOperationStoreError::Message("Invalid transaction identity".into()));
        }
        Ok(())
    }

    /// SQL owners commit their original and receipt with their business changes.
    pub fn isSqlOwned(&self) -> bool {
        matches!(self.domain.as_str(), "chat" | "plugin_storage")
    }

    /// Both chat and plugin databases publish immutable SQL initialization transactions.
    pub fn isSqlInitialization(&self) -> bool {
        self.isSqlOwned() && self.operation == "initialize" && self.entityType == "initialization"
    }

    pub(crate) fn with_payload<Q>(&self, payload: Q) -> SyncOperation<Q> {
        SyncOperation { opId:self.opId.clone(), originDeviceId:self.originDeviceId.clone(), sequence:self.sequence,
            domain:self.domain.clone(), entityType:self.entityType.clone(), entityId:self.entityId.clone(),
            operation:self.operation.clone(), semantics:self.semantics.clone(), payload,
            createdAt:self.createdAt, schemaVersion:self.schemaVersion }
    }
}

/// Verifies the same immutable envelope in every domain; migrations derive separate views.
pub fn verifySyncOperation(existing: &SyncOperation, incoming: &SyncOperation) -> Result<(), SyncOperationStoreError> {
    crate::Transaction::verify_original(&incoming.opId,
        &crate::Transaction::operation_digest(existing).map_err(SyncOperationStoreError::Message)?,
        &crate::Transaction::operation_digest(incoming).map_err(SyncOperationStoreError::Message)?).map_err(SyncOperationStoreError::Message)
}

/// One corrupt operation-log line found while reading an origin journal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationLogLineFinding {
    pub deviceId: String,
    pub lineNumber: u64,
    pub byteOffset: u64,
    pub byteLength: u64,
    pub error: String,
}

/// Raw classification of one origin journal: decodable lines versus corruption.
/// `operations` carries the decoded lines so diagnostics can inspect them
/// without a second read; payload envelopes stay untouched (not decrypted).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OperationLogScan {
    pub deviceId: String,
    pub exists: bool,
    pub totalLines: u64,
    pub decodedLines: u64,
    pub highestSequence: i64,
    pub findings: Vec<OperationLogLineFinding>,
    pub operations: Vec<SyncOperation>,
}

/// One journal line moved to the quarantine sidecar by an explicit repair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuarantinedOperationLine {
    pub deviceId: String,
    pub byteOffset: u64,
    pub byteLength: u64,
    pub lineHash: String,
    pub quarantinedAt: i64,
    pub line: String,
}

/// Defines the deterministic total order used to resolve concurrent entity operations.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SyncOperationOrder {
    pub createdAt: i64,
    pub originDeviceId: String,
    pub sequence: i64,
}

/// Retains only ordering metadata until the combined export selects this original.
pub struct PlannedSyncOperation {
    pub id: String,
    pub revision: crate::Transaction::Revision,
    pub sqlInitialization: bool,
    /// None means the durable ledger proves that a newer transaction covered this original.
    pub read: Box<dyn FnOnce(&[String]) -> Result<Option<SyncOperation>, String>>,
}

impl PlannedSyncOperation {
    /// Uses the same selection contract for an already available original.
    pub fn ready(operation: SyncOperation) -> Self {
        Self { id: operation.opId.clone(), revision: crate::Transaction::Revision::fromOperation(&operation),
            sqlInitialization: operation.isSqlInitialization(), read: Box::new(move |_| Ok(Some(operation))) }
    }
}

/// SQL baselines are prerequisites, even when an uncovered edit has an earlier business time.
/// Preserve causal order within each group and never rewrite the original revisions.
pub fn orderForDelivery(operations: impl IntoIterator<Item = SyncOperation>) -> Result<Vec<SyncOperation>, String> {
    let mut operations = crate::Transaction::ordered(operations, |op| &op.opId, SyncOperationOrder::fromOperation)?;
    operations.sort_by_key(|op| !op.isSqlInitialization());
    Ok(operations)
}

/// Selects one causal page across sources before loading and measuring its originals.
pub fn readPlannedSyncOperations(planned: Vec<PlannedSyncOperation>, limit: usize, maxBytes: usize,
    mut prepare: impl FnMut(SyncOperation) -> Result<SyncOperation, String>) -> Result<(Vec<SyncOperation>, Vec<String>), String> {
    let mut indices = HashMap::new();
    let mut groups = Vec::<(PlannedSyncOperation, Vec<PlannedSyncOperation>, i64)>::new();
    for entry in planned {
        let index = groups.len();
        let group = *indices.entry(entry.id.clone()).or_insert(index);
        if group == index {
            groups.push((entry, Vec::new(), 0));
        } else {
            groups[group].1.push(entry);
        }
    }
    groups.sort_by(|a, b| {
        (&a.0.revision.originDeviceId, a.0.revision.sequence)
            .cmp(&(&b.0.revision.originDeviceId, b.0.revision.sequence))
    });
    for origin in groups.chunk_by_mut(|a, b| a.0.revision.originDeviceId == b.0.revision.originDeviceId) {
        let mut previous = None;
        let mut time = i64::MIN;
        for (entry, _, ready_at) in origin {
            if previous == Some(entry.revision.sequence) {
                return Err("Conflicting transactions at the same origin sequence".into());
            }
            previous = Some(entry.revision.sequence);
            // A record can become ready only after the latest time among its author predecessors.
            time = time.max(entry.revision.createdAt);
            *ready_at = time;
        }
    }
    let compare = |a: &(PlannedSyncOperation, Vec<PlannedSyncOperation>, i64), b: &(PlannedSyncOperation, Vec<PlannedSyncOperation>, i64)| {
        (!a.0.sqlInitialization, a.2, &a.0.revision.originDeviceId, a.0.revision.sequence)
            .cmp(&(!b.0.sqlInitialization, b.2, &b.0.revision.originDeviceId, b.0.revision.sequence))
    };
    if limit < groups.len() {
        groups.select_nth_unstable_by(limit, compare);
        groups.truncate(limit);
    }
    groups.sort_unstable_by(compare);

    let mut page = Vec::new();
    let mut errors = Vec::new();
    let mut bytes = 0usize;
    let mut selected = groups.into_iter().peekable();
    const BODY_BATCH: usize = 32;
    while selected.peek().is_some() {
        let batch: Vec<_> = selected.by_ref().take(BODY_BATCH).collect();
        let ids = batch.iter().map(|(entry, _, _)| entry.id.clone()).collect::<Vec<_>>();
        'selected: for (index, (entry, duplicates, _)) in batch.into_iter().enumerate() {
            let id = &ids[index];
            let mut original = None;
            for candidate in std::iter::once(entry).chain(duplicates) {
                let operation = match (candidate.read)(&ids[index..]) {
                    Ok(Some(operation)) => operation,
                    Ok(None) => continue,
                    Err(error) => { errors.push(format!("export id={id}: {error}")); continue 'selected; }
                };
                crate::Transaction::verify_original(id, &(id, candidate.revision, candidate.sqlInitialization),
                    &(&operation.opId, crate::Transaction::Revision::fromOperation(&operation), operation.isSqlInitialization()))?;
                if let Some(previous) = &original {
                    crate::Transaction::verify_original(id, previous, &operation)?;
                } else {
                    original = Some(operation);
                }
            }
            let Some(operation) = original else { continue; };
            let operation = prepare(operation)?;
            let mut measured = SerializedByteCount::default();
            serde_json::to_writer(&mut measured, &operation).map_err(|error| error.to_string())?;
            if !page.is_empty() && bytes.saturating_add(measured.0) > maxBytes { return Ok((page, errors)); }
            bytes = bytes.saturating_add(measured.0);
            page.push(operation);
        }
    }
    Ok((page, errors))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredSyncEntityVersion {
    entityKey: String,
    order: SyncOperationOrder,
}

impl SyncOperationOrder {
    /// Builds the conflict order carried by one synchronization operation.
    pub fn fromOperation(operation: &SyncOperation) -> Self {
        Self {
            createdAt: match (
                operation.domain.as_str(),
                operation
                    .payload
                    .get("contractVersion")
                    .and_then(Value::as_u64),
            ) {
                ("preferences", Some(1)) => operation.payload["logicalTime"]
                    .as_i64()
                    .unwrap_or(operation.createdAt),
                ("runtime_file", _) if operation.payload["initial"] == true => 1,
                _ => operation.createdAt,
            },
            originDeviceId: operation.originDeviceId.clone(),
            sequence: operation.sequence,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewSyncOperation {
    pub domain: String,
    pub entityType: String,
    pub entityId: String,
    pub operation: String,
    pub semantics: SyncOperationSemantics,
    pub payload: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct StoredEncryptedSyncPayload {
    format: String,
    envelope: Value,
}

const ENCRYPTED_SYNC_PAYLOAD_FORMAT: &str = "operit.sync.encrypted_payload";

static SYNC_MUTATION_REVISION: AtomicU64 = AtomicU64::new(0);
static SYNC_MUTATION_LISTENER_ID: AtomicUsize = AtomicUsize::new(1);
type SyncMutationListener = Arc<dyn Fn() + Send + Sync>;
static SYNC_MUTATION_LISTENERS: arc_swap::ArcSwapOption<BTreeMap<usize, SyncMutationListener>> =
    arc_swap::ArcSwapOption::const_empty();

/// Removes one process-local synchronization mutation listener when its owner stops.
pub struct SyncMutationSubscription {
    listenerId: usize,
}

impl Drop for SyncMutationSubscription {
    /// Detaches the synchronization mutation listener owned by this subscription.
    fn drop(&mut self) {
        SYNC_MUTATION_LISTENERS.rcu(|current| {
            let mut listeners = current.as_deref().cloned()?;
            listeners.remove(&self.listenerId);
            Some(Arc::new(listeners))
        });
    }
}

/// Returns the process-local revision of newly recorded synchronization work.
#[allow(non_snake_case)]
pub fn syncMutationRevision() -> u64 {
    SYNC_MUTATION_REVISION.load(Ordering::Acquire)
}

/// Registers one listener invoked whenever persistent synchronization work changes.
#[allow(non_snake_case)]
pub fn subscribeSyncMutations(
    listener: impl Fn() + Send + Sync + 'static,
) -> SyncMutationSubscription {
    let listenerId = SYNC_MUTATION_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    let listener: SyncMutationListener = Arc::new(listener);
    SYNC_MUTATION_LISTENERS.rcu(|current| {
        let mut listeners = current.as_deref().cloned().unwrap_or_default();
        listeners.insert(listenerId, listener.clone());
        Some(Arc::new(listeners))
    });
    SyncMutationSubscription { listenerId }
}

thread_local! {
    // Synchronous owner calls can nest (workspace -> journal, control -> preferences).
    static COMMIT_NOTICES: RefCell<Option<Vec<Box<dyn FnOnce()>>>> = const { RefCell::new(None) };
}

/// Delivers callbacks after the outermost synchronous owner has released its resources.
#[must_use]
pub(crate) struct CommitNotices(bool, std::marker::PhantomData<Rc<()>>);

impl CommitNotices {
    /// Declare before acquiring owner resources so early returns also release them first.
    pub(crate) fn begin() -> Self {
        let outer = COMMIT_NOTICES.with(|slot| {
            let mut pending = slot.borrow_mut();
            if pending.is_some() { return false; }
            *pending = Some(Vec::new());
            true
        });
        Self(outer, std::marker::PhantomData)
    }
}

impl Drop for CommitNotices {
    /// Release the queue borrow before invoking callbacks that can start new edits.
    fn drop(&mut self) {
        if self.0 {
            let pending = COMMIT_NOTICES.with(|slot| slot.take());
            for notice in pending.into_iter().flatten() { notice(); }
        }
    }
}

/// Keep the original listener snapshot and delivery order across nested commits.
pub(crate) fn afterCommit(notice: impl FnOnce() + 'static) {
    let immediate = COMMIT_NOTICES.with(|slot| {
        if let Some(pending) = slot.borrow_mut().as_mut() {
            pending.push(Box::new(notice));
            None
        } else { Some(notice) }
    });
    if let Some(notice) = immediate { notice(); }
}

/// Publishes that persistent synchronization work is ready for exchange.
#[allow(non_snake_case)]
pub(crate) fn publishSyncMutation() {
    SYNC_MUTATION_REVISION.fetch_add(1, Ordering::AcqRel);
    if let Some(listeners) = SYNC_MUTATION_LISTENERS.load_full().filter(|values| !values.is_empty()) {
        afterCommit(move || {
            for listener in listeners.values() { listener(); }
        });
    }
}

#[derive(Clone)]
pub struct SyncOperationStore {
    storageHost: Arc<dyn RuntimeStorageHost>,
    rootPath: String,
    sharedState: Arc<SyncOperationStoreSharedState>,
}

#[derive(Default)]
struct SyncOperationStoreSharedState {
    #[cfg(feature = "full")]
    lastBlobCollection: [arc_swap::ArcSwapOption<i64>; 2],
    #[cfg(feature = "full")]
    chatMaintenance: arc_swap::ArcSwapOption<crate::SqliteStore::ChatMaintenance>,
    clock: arc_swap::ArcSwapOption<SyncClock>,
    // TEMPORARY WASM EXCEPTION (build_platform_api_guard.rs, store_mutex_budget).
    // The build warning remains intentional. Contention can still block execution.
    // Clock writes, mutable journal access, legacy file maintenance and identity
    // creation still use synchronous ownership. The journal assigns sequences
    // and persists originals with entity versions. A clock update can fail after
    // that commit. Legacy quarantine must publish the sidecar before replacing
    // the source. Holding any of these locks across a callback risks deadlock.
    //
    // Migration: admit journal operations asynchronously and order clock and
    // identity changes with the durable commit. Give legacy import and cleanup
    // exclusive asynchronous access to the same file generation. Deliver notices
    // after release. Retire the exception after verifying monotonic sequences,
    // recovery after clock failure and intact source data on sidecar failure.
    clockWrite: Mutex<()>,
    journal: Mutex<Option<crate::Transaction::Journal>>,
    journalOpened: AtomicBool,
    legacyFiles: Mutex<()>,
    entityVersionsReady: AtomicBool,
    exportFloors: arc_swap::ArcSwapOption<BTreeMap<String, i64>>,
    exportWrite: tokio::sync::Mutex<()>,
    localDeviceId: arc_swap::ArcSwapOption<String>,
    identityWrite: Mutex<()>,
    application: tokio::sync::Mutex<()>,
    #[cfg(feature = "full")]
    retention: tokio::sync::Mutex<()>,
}

// Keep the journal index and its read predicate identical for SQLite partial-index matching.
pub(crate) const MERGE_METADATA_PREDICATE: &str = "domain='preferences' AND (json_extract(header,'$.route.encrypted')=1 OR json_extract(header,'$.operation')='alias' OR json_extract(header,'$.route.merge_metadata')=1)";

/// An internal read intent; replay never acquires export publication side effects.
enum JournalProjection {
    All,
    Delivery,
    PreferenceDatasetHistory,
    MergeMetadata,
}

impl JournalProjection {
    /// Filters indexed headers before allocating or decoding their JSON.
    fn predicate(&self) -> &'static str {
        match self {
            Self::All | Self::Delivery => "1",
            Self::PreferenceDatasetHistory => "domain='preferences'",
            Self::MergeMetadata => MERGE_METADATA_PREDICATE,
        }
    }
}

struct JournalQuery<'a> {
    domains: &'a [String],
    projection: JournalProjection,
    export_floors: bool,
    limit: usize,
    max_bytes: usize,
    retain: Option<&'a dyn Fn(&SyncOperation) -> bool>,
}

/// Measures wire size without allocating a second serialized payload buffer.
#[derive(Default)]
pub(crate) struct SerializedByteCount(pub(crate) usize);

impl Write for SerializedByteCount {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Clone)]
struct SyncOperationStoreRegistryKey {
    storageHost: Weak<dyn RuntimeStorageHost>,
    rootPath: String,
}

impl PartialEq for SyncOperationStoreRegistryKey {
    /// Compares registry keys by storage-host identity and synchronization root.
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.storageHost, &other.storageHost) && self.rootPath == other.rootPath
    }
}

impl Eq for SyncOperationStoreRegistryKey {}

impl Hash for SyncOperationStoreRegistryKey {
    /// Hashes registry keys by storage-host identity and synchronization root.
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.storageHost.as_ptr() as *const () as usize).hash(state);
        self.rootPath.hash(state);
    }
}

/// Shares stored bodies and one decryption context across the lazy readers in a journal plan.
struct JournalExportReader {
    originals: HashMap<String, Option<String>>,
    large: Option<crate::Transaction::Journal>,
    encryption: Option<PreferencesEncryption>,
}

impl JournalExportReader {
    /// Loads the selected batch once and decodes only the original requested by the caller.
    fn read(&mut self, store: &SyncOperationStore, id: &str, ids: &[String]) -> Result<SyncOperation, String> {
        if !self.originals.contains_key(id) {
            self.originals = store.withJournal(|journal| journal.get_many(ids)).map_err(|e| e.to_string())?;
        }
        let stored = match self.originals.remove(id) {
            Some(Some(raw)) => serde_json::from_str(&raw).map_err(|e| e.to_string())?,
            Some(None) => {
                // Never hold the shared journal handle while decoding a large original.
                let reader = match &mut self.large {
                    Some(reader) => reader,
                    None => self.large.insert(crate::Transaction::Journal::open_reader(
                        store.storageHost.as_ref(), &store.rootPath,
                    ).map_err(|e| e.to_string())?),
                };
                reader.read_large_original(id).map_err(|e| e.to_string())?
            }
            None => return Err(format!("Missing immutable original {id}")),
        };
        store.decodeOperationPayloadWithEncryption(stored, &mut self.encryption).map_err(|error| error.to_string())
    }
}

impl SyncOperationStore {
    pub fn devices(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        Ok(self.withJournal(|journal| journal.headers(None))?.into_iter().map(|record| record.origin_device_id)
            .collect::<BTreeSet<_>>().into_iter().collect())
    }

    /// Creates a sync operation store over an explicit storage host and root path.
    pub fn new(storageHost: Arc<dyn RuntimeStorageHost>, rootPath: impl Into<String>) -> Self {
        let rootPath = rootPath.into();
        let sharedState = syncOperationStoreSharedState(&storageHost, &rootPath);
        Self {
            storageHost,
            rootPath,
            sharedState,
        }
    }

    /// Loads authority once for this host/root. Normal queries use the resulting
    /// state, and every control mutation below maintains it before returning.
    pub(crate) fn networkControlReadModel(
        &self,
        nodeLocalOnly: bool,
    ) -> Result<Arc<NetworkControlReadModel>, SyncOperationStoreError> {
        let slot = controlModelSlot(&self.storageHost, &self.rootPath);
        let projection = crate::NetworkControlStore::NetworkControlStore::projectionStore(self.storageHost.clone());
        loop {
            let current = slot.load_full();
            let revision = projection.revision();
            let next = if !current.loaded || (current.node_local_only && !nodeLocalOnly) {
                self.loadNetworkControlReadModel(nodeLocalOnly)?
            } else if current.projection_revision != revision {
                let mut next = (*current).clone();
                next.replace_projected(Self::projectedControlOperations(&projection)
                    .map_err(SyncOperationStoreError::Message)?);
                next.projection_revision = revision;
                next
            } else {
                return Ok(current);
            };
            if projection.revision() != revision { continue; }
            let next = Arc::new(next);
            let previous = slot.compare_and_swap(&current, next.clone());
            if Arc::ptr_eq(&previous, &current) { return Ok(next); }
        }
    }

    /// Reads the durable authority and projection for a new revision.
    fn loadNetworkControlReadModel(
        &self,
        nodeLocalOnly: bool,
    ) -> Result<NetworkControlReadModel, SyncOperationStoreError> {
        // Endpoint authority is already in its durable projection. Loading that
        // state must not create a Core SQL journal or business-replica machinery.
        let journal = if nodeLocalOnly { Vec::new() } else { self.readJournal(
            &SyncClock::empty(),
            JournalQuery {
                domains: &[NETWORK_CONTROL_SYNC_DOMAIN.into()],
                projection: JournalProjection::All,
                export_floors: false,
                limit: usize::MAX,
                max_bytes: usize::MAX,
                retain: None,
            },
        )? };
        let mut received = Vec::new();
        if !nodeLocalOnly {
            self.visitPendingOperations(&[NETWORK_CONTROL_SYNC_DOMAIN], |operation| received.push(operation.clone()))?;
        }
        let projected = Self::projectedControlOperations(
            &crate::NetworkControlStore::NetworkControlStore::projectionStore(
                self.storageHost.clone(),
            ),
        )
        .map_err(SyncOperationStoreError::Message)?;
        let mut model = NetworkControlReadModel::new(journal, received, projected);
        model.loaded = true;
        model.node_local_only = nodeLocalOnly;
        model.projection_revision = crate::NetworkControlStore::NetworkControlStore::projectionStore(
            self.storageHost.clone(),
        ).revision();
        Ok(model)
    }

    /// Explicit recovery after restoring authority files outside the normal write
    /// APIs. Rebuilds existing readers too; ordinary queries never call this.
    pub fn reloadNetworkControlState(&self) -> Result<(), SyncOperationStoreError> {
        let slot = controlModelSlot(&self.storageHost, &self.rootPath);
        let previous = slot.rcu(|current| current.invalidated());
        if previous.loaded { self.networkControlReadModel(previous.node_local_only)?; }
        Ok(())
    }

    #[inline(never)]
    fn projectedControlOperations(
        store: &crate::PreferencesDataStore::CoreNodeStateStore,
    ) -> Result<Vec<SyncOperation>, String> {
        // Keep outer projection values encoded on constrained Hosts. Building
        // a generic Preferences tree here duplicates every nested authority
        // payload and exhausts the device's fixed approval worker stack.
        store.withEncodedEntries(|entries| {
            let mut operations = BTreeMap::<String, SyncOperation>::new();
            for value in entries.values() {
                let operation: SyncOperation = serde_json::from_str(value.get())
                    .map_err(|error| error.to_string())?;
                if let Some(previous) = operations.insert(operation.opId.clone(), operation.clone()) {
                    if previous != operation {
                        return Err("Conflicting immutable Space control operation".into());
                    }
                }
            }
            Ok(operations.into_values().collect())
        }).map_err(|error| error.to_string())?
    }

    /// Called by the durable endpoint/import write path, never by state reads.
    #[inline(never)]
    pub(crate) fn replaceProjectedControlOperations(
        &self,
        store: &crate::PreferencesDataStore::CoreNodeStateStore,
        retire_journal: bool,
    ) -> Result<(), String> {
        let slot = controlModelSlot(&self.storageHost, &self.rootPath);
        loop {
            let current = slot.load_full();
            let mut next = (*current).clone();
            if current.loaded {
                let revision = store.revision();
                next.replace_projected(Self::projectedControlOperations(store)?);
                if revision != store.revision() { continue; }
                next.projection_revision = revision;
                if retire_journal { next.retire_journal(); }
            }
            let previous = slot.compare_and_swap(&current, Arc::new(next));
            if Arc::ptr_eq(&previous, &current) { return Ok(()); }
        }
    }



    /// Registers a dataset before its first durable state-and-outbox commit.
    pub(crate) fn registerPreferenceOutbox(
        &self,
        path: &str,
        encrypted: bool,
    ) -> Result<(), SyncOperationStoreError> {
        self.withJournal(|journal| journal.register_file(path, encrypted))
    }

    /// Publishes only immutable operations whose owning business snapshot has already committed.
    pub fn publishPreferenceOutboxes(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        let registry = self.preferenceDatasets()?;
        let mut errors = Vec::new();
        for (path, encrypted) in registry {
            let store = if encrypted {
                crate::PreferencesDataStore::PreferencesDataStore::newEncryptedWithStorage(
                    self.storageHost.clone(),
                    path.clone(),
                )
            } else {
                crate::PreferencesDataStore::PreferencesDataStore::newWithStorage(
                    self.storageHost.clone(),
                    path.clone(),
                )
            };
            if let Err(error) = store.publishOutbox(self) {
                let error = format!("preference outbox path={path}: {error}");
                operit_util::AppLogger::AppLogger::w("CoreSyncTrace", &error);
                errors.push(error);
            }
        }
        Ok(errors)
    }

    /// Completes metadata after an acknowledged log append but failed later
    /// writes. Never allocates a second sequence or appends a duplicate line.
    #[allow(non_snake_case)]
    pub fn recoverAppendedOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        self.appendOperation(operation)?;
        self.recordAppliedOperation(operation)?;
        publishSyncMutation();
        Ok(())
    }

    /// Returns the stable local device identifier for this sync store.
    pub fn localDeviceId(&self) -> Result<String, SyncOperationStoreError> {
        if let Some(id) = self.sharedState.localDeviceId.load_full() {
            return Ok((*id).clone());
        }
        let path = self.localDeviceIdPath();
        if let Some(id) = self.readDeviceId(&path)? {
            let previous = self.sharedState.localDeviceId.compare_and_swap(
                &None::<Arc<String>>, Some(Arc::new(id.clone())),
            );
            return Ok(previous.as_deref().cloned().unwrap_or(id));
        }
        let _writer = lockSyncState(&self.sharedState.identityWrite, "local device id")?;
        if let Some(id) = self.sharedState.localDeviceId.load_full() {
            return Ok((*id).clone());
        }
        if let Some(id) = self.readDeviceId(&path)? {
            self.sharedState.localDeviceId.store(Some(Arc::new(id.clone())));
            return Ok(id);
        }
        let now = currentTimeMillis()?;
        // Hosts commonly use the same relative sync root and may initialize
        // within the same millisecond. Their operation origins must be unique.
        let deviceId = format!("core-{now}-{}", uuid::Uuid::new_v4().simple());
        self.storageHost.writeBytesAtomically(&path, deviceId.as_bytes())?;
        self.sharedState.localDeviceId.store(Some(Arc::new(deviceId.clone())));
        Ok(deviceId)
    }

    /// Read an existing author without entering the first-write transaction.
    fn readDeviceId(&self, path: &str) -> Result<Option<String>, SyncOperationStoreError> {
        if !self.storageHost.exists(path)? { return Ok(None); }
        let content = String::from_utf8(self.storageHost.readBytes(path)?)
            .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?;
        let id = content.trim();
        Ok((!id.is_empty()).then(|| id.to_owned()))
    }

    /// Replaces the local author identity during startup while preserving historical operations.
    pub fn replaceLocalDeviceId(&self, deviceId: &str) -> Result<(), SyncOperationStoreError> {
        if deviceId.trim().is_empty() {
            return Err(SyncOperationStoreError::Message("Local device id must not be empty".into()));
        }
        let _writer = lockSyncState(&self.sharedState.identityWrite, "local device id")?;
        self.storageHost.writeBytesAtomically(&self.localDeviceIdPath(), deviceId.as_bytes())?;
        self.sharedState.localDeviceId.store(Some(Arc::new(deviceId.to_owned())));
        Ok(())
    }

    /// Appends an already materialized sync operation to the operation log.
    pub fn appendOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<(), SyncOperationStoreError> {
        self.appendOperations(std::slice::from_ref(operation))
    }

    /// Returns missing operations in the shared deterministic journal order.
    pub fn operationsSince<K: SyncOperationKnowledge>(
        &self,
        clock: &K,
        domains: &[String],
        limit: usize,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.operationsSinceWithInventory(clock, domains, limit, usize::MAX, None, None)
    }

    /// Filters before compaction and bounds the combined archived/pending page.
    /// A single oversized first record is retained so the transport can report it.
    pub fn operationsSinceWithBudget<K: SyncOperationKnowledge>(
        &self,
        clock: &K,
        domains: &[String],
        limit: usize,
        maxBytes: usize,
        retain: impl Fn(&SyncOperation) -> bool,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.operationsSinceWithInventory(clock, domains, limit, maxBytes, None, Some(&retain))
    }

    /// Plans the normal bounded export and optionally inventories its compacted missing identities.
    pub fn operationsSinceWithInventory<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String], limit: usize, maxBytes: usize,
        inventory: Option<&mut BTreeSet<String>>, retain: Option<&dyn Fn(&SyncOperation) -> bool>,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        if domains.is_empty() || domains.iter().any(|domain| domain == "preferences") {
            self.publishPreferenceOutboxes()?;
        }
        self.readJournalWithInventory(clock, JournalQuery {
            domains, projection: JournalProjection::All, export_floors: true,
            limit, max_bytes: maxBytes, retain,
        }, inventory)
    }

    /// Supplies journal candidates to the same global selection used by SQL sources.
    pub fn planOperationsSinceWithInventory<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String], limit: usize, inventory: Option<&mut BTreeSet<String>>,
    ) -> Result<Vec<PlannedSyncOperation>, SyncOperationStoreError> {
        if domains.is_empty() || domains.iter().any(|domain| domain == "preferences") {
            self.publishPreferenceOutboxes()?;
        }
        #[cfg(feature = "full")]
        if domains.is_empty() || domains.iter().any(|domain| domain == crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN) {
            crate::RuntimeFileSyncStore::RuntimeFileSyncStore::new(self.storageHost.clone(), self.rootPath.clone())
                .reconcileExternalEdits().map_err(SyncOperationStoreError::Message)?;
        }
        self.planJournalWithInventory(clock, JournalQuery {
            domains, projection: JournalProjection::Delivery, export_floors: true,
            limit, max_bytes: usize::MAX, retain: None,
        }, inventory)
    }

    /// Permission replay reads committed authority only. It must not publish
    /// unrelated preference outboxes while checking a pairing or routing a Call.
    /// Preserve the existing control export floors and compaction semantics.
    pub(crate) fn archivedControlOperations(&self, nodeLocalOnly: bool) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        // A retired endpoint has no archive; inspecting it must not recreate one.
        if nodeLocalOnly && !self.hasTransactionJournal()? { return Ok(Vec::new()); }
        self.readJournal(
            &SyncClock::empty(),
            JournalQuery {
                domains: &[NETWORK_CONTROL_SYNC_DOMAIN.to_owned()],
                projection: JournalProjection::All,
                export_floors: true,
                limit: usize::MAX,
                max_bytes: usize::MAX,
                retain: None,
            },
        )
    }

    /// Explicit exhaustive history for provenance consumers; never retained in a cache.
    pub fn preferenceHistory(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.publishPreferenceOutboxes()?;
        self.readJournal(
            &SyncClock::empty(),
            JournalQuery {
                domains: &[],
                projection: JournalProjection::PreferenceDatasetHistory,
                export_floors: false,
                limit: usize::MAX,
                max_bytes: usize::MAX,
                retain: None,
            },
        )
    }

    /// Loads only cross-dataset declarations and identity decisions, not business history.
    pub fn preferenceMergeHistory(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.publishPreferenceOutboxes()?;
        self.readJournal(
            &SyncClock::empty(),
            JournalQuery {
                domains: &[],
                projection: JournalProjection::MergeMetadata,
                export_floors: false,
                limit: usize::MAX,
                max_bytes: usize::MAX,
                retain: None,
            },
        )
    }

    /// Reads one owner's archived originals without exporting or publishing another dataset.
    pub(crate) fn archivedPreferenceHistory(
        &self,
        path: &str,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.archivedPreferenceOriginals(path, true)
    }

    /// Reads ordinary originals for retirement decisions without loading initialization snapshots.
    pub(crate) fn archivedPreferenceEdits(&self, path: &str) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.archivedPreferenceOriginals(path, false)
    }

    /// Shares owner routing and payload decryption across archive projections.
    fn archivedPreferenceOriginals(&self, path: &str, initializations: bool) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        let routes = crate::PreferenceLayout::routes(self.storageHost.clone()).map_err(SyncOperationStoreError::Message)?;
        let paths = std::iter::once(path).chain(routes.iter().filter(|(_, target)| target.as_str() == path).map(|(source, _)| source.as_str()));
        let mut history = Vec::new();
        for source in paths {
            let stored = self.withJournal(|journal| journal.preference_originals(source, initializations))?;
            history.extend(stored.into_iter().map(|operation| self.decodeOperationPayload(operation))
                .collect::<Result<Vec<_>, _>>()?);
        }
        Ok(history)
    }

    /// Lists registered owners, including datasets prepared by plugins while their UI is closed.
    pub fn preferenceDatasets(&self) -> Result<BTreeMap<String, bool>, SyncOperationStoreError> {
        self.withJournal(|journal| journal.files())
    }

    /// Plans using locations and ordering keys, then opens only the selected page.
    /// All origin guards are acquired in device order. This keeps indexed locations stable
    /// across append/repair and never holds a business dataset lock during export publication.
    fn readJournal<K: SyncOperationKnowledge>(
        &self,
        clock: &K,
        query: JournalQuery<'_>,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.readJournalWithInventory(clock, query, None)
    }

    fn readRecordAt(
        &self,
        path: &str,
        record: &JournalRecord,
    ) -> Result<SyncOperation, SyncOperationStoreError> {
        let reader = BufReader::with_capacity(
            JOURNAL_READ_BYTES,
            JournalReader::new(
                self.storageHost.as_ref(),
                path,
                record.offset,
                record.length,
            ),
        );
        self.decodeOperationPayload(serde_json::from_reader(reader)?)
    }

    /// Concurrent clock requests share one maintenance pass without queuing behind file I/O.
    #[cfg(feature = "full")]
    pub fn tryRetention(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        self.sharedState.retention.try_lock().ok()
    }

    /// Serializes receipt and materialization so concurrent peers cannot replay one transaction.
    pub async fn lockApplication(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.sharedState.application.lock().await
    }

    /// Serialize delivery while each owner commits its own durable changes.
    pub async fn applyDeliveryPage<T>(&self, count: usize, apply: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let _application = self.lockApplication().await;
        if count < 256 { return apply(); }
        self.withJournal(|journal| journal.bulk_delivery(true)).map_err(|e| e.to_string())?;
        let result = apply();
        match self.withJournal(|journal| journal.bulk_delivery(false)) {
            Ok(()) => result,
            Err(error) => Err(match result {
                Ok(_) => error.to_string(),
                Err(cause) => format!("{cause}; restoring journal checkpoint policy failed: {error}"),
            }),
        }
    }

    /// Reads the local vector clock from storage.
    pub fn localClock(&self) -> Result<SyncClock, SyncOperationStoreError> {
        self.publishPreferenceOutboxes()?;
        self.currentLocalClock()
    }

    /// Reads the cached local vector clock without publishing deferred
    /// preference payloads. Change probes poll this instead of the full
    /// receipt so an idle peer performs no writes and serializes no journal.
    #[allow(non_snake_case)]
    pub fn currentLocalClock(&self) -> Result<SyncClock, SyncOperationStoreError> {
        Ok((*self.loadCachedJson(&self.sharedState.clock, &self.clockPath())?).clone())
    }

    /// Fingerprints authored changes without publishing outboxes or reading business contents.
    #[cfg(feature = "full")]
    pub fn synchronizationSummary(&self, sql: Result<SyncClock, String>) -> Result<String, SyncOperationStoreError> {
        let mut clock = self.currentLocalClock()?;
        if let Ok(sql) = &sql {
            for (origin, sequence) in &sql.sequences {
                clock.setSequence(origin.clone(), (*sequence).max(clock.sequenceFor(origin)));
            }
        }
        let deviceId = self.localDeviceId()?;
        let nodeId = crate::CoreNodeIdentityStore::CoreNodeIdentityStore::new(self.storageHost.clone())
            .initialize().map_err(SyncOperationStoreError::Message)?.nodeId;
        clock.retainAuthoredBy(&deviceId, &nodeId);
        let files = crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.rootPath.clone());
        crate::Transaction::digest(&(clock, sql.err(),
            crate::NetworkControlStore::NetworkControlStore::new(self.storageHost.clone())
                .and_then(|store|store.projectionEntryCount()).map_err(SyncOperationStoreError::Message)?,
            crate::DevicePreferencesStore::devicePreferencesMutationRevision(),
            files.subscribedRoots().map_err(SyncOperationStoreError::Message)?,
            files.materializedFilesRevisionFlow().value()))
            .map_err(SyncOperationStoreError::Message)
    }

    /// Writes the local vector clock to storage.
    pub fn writeLocalClock(&self, clock: &SyncClock) -> Result<(), SyncOperationStoreError> {
        let clockState = lockSyncState(&self.sharedState.clockWrite, "clock")?;
        self.writeLocalClockValue(clock)?;
        self.sharedState.clock.store(Some(Arc::new(clock.clone())));
        Ok(())
    }

    /// Writes the local vector clock while its metadata lock is held.
    #[allow(non_snake_case)]
    fn writeLocalClockValue(&self, clock: &SyncClock) -> Result<(), SyncOperationStoreError> {
        self.writeJson(&self.clockPath(), clock)
    }

    /// Marks the current local operations as outside the next Space membership.
    #[allow(non_snake_case)]
    pub async fn markLocalOperationsUnexportable(&self) -> Result<(), SyncOperationStoreError> {
        let deviceId = self.localDeviceId()?;
        let clock = self.localClock()?;
        let preferences = format!("{deviceId}:preferences");
        let prefix = format!("{preferences}:");
        self.advanceExportFloors(clock.sequences.iter().filter_map(|(origin, sequence)| {
            (origin == &deviceId || origin == &preferences || origin.starts_with(&prefix))
                .then_some((origin.as_str(), *sequence))
        })).await
    }

    /// Sets the highest sequence excluded from future synchronization exports.
    pub async fn setExportFloor(
        &self,
        originDeviceId: &str,
        sequence: i64,
    ) -> Result<(), SyncOperationStoreError> {
        self.advanceExportFloors([(originDeviceId, sequence)]).await
    }

    /// Publish all origins of a membership change in one durable snapshot.
    async fn advanceExportFloors<'a>(
        &self,
        updates: impl IntoIterator<Item = (&'a str, i64)>,
    ) -> Result<(), SyncOperationStoreError> {
        let _writer = self.sharedState.exportWrite.lock().await;
        let floors = self.loadCachedJson(&self.sharedState.exportFloors, &self.exportFloorsPath())?;
        let mut nextFloors = (*floors).clone();
        for (origin, sequence) in updates {
            if nextFloors.get(origin).copied().unwrap_or(0) < sequence {
                nextFloors.insert(origin.to_owned(), sequence);
            }
        }
        if nextFloors == *floors { return Ok(()); }
        self.writeJson(&self.exportFloorsPath(), &nextFloors)?;
        self.sharedState.exportFloors.store(Some(Arc::new(nextFloors)));
        Ok(())
    }

    /// Returns the highest sequence excluded from future synchronization exports.
    #[allow(non_snake_case)]
    pub fn exportFloorFor(&self, originDeviceId: &str) -> Result<i64, SyncOperationStoreError> {
        Ok(self
            .loadCachedJson(&self.sharedState.exportFloors, &self.exportFloorsPath())?
            .get(originDeviceId)
            .copied()
            .unwrap_or(0))
    }

    /// Read legacy application evidence outside the journal lock. Only conflict reads and
    /// authoritative replacements need this barrier; ordinary version writes already take max.
    pub(crate) fn ensureEntityVersions(&self) -> Result<(), SyncOperationStoreError> {
        let ready = &self.sharedState.entityVersionsReady;
        if ready.load(Ordering::Acquire) { return Ok(()); }
        if !self.withJournal(|journal| journal.entity_versions_imported())? {
            let path = self.entityVersionsPath();
            let mut versions = BTreeMap::<String, SyncOperationOrder>::new();
            let mut damaged = 0;
            {
                let _legacy = lockSyncState(&self.sharedState.legacyFiles, "version import")?;
                if self.storageHost.exists(&path)? {
                    let mut lines = JournalLines::new(self.storageHost.as_ref(), &path);
                    while lines.next()? {
                        if lines.bytes.iter().all(u8::is_ascii_whitespace) { continue; }
                        match serde_json::from_slice::<StoredSyncEntityVersion>(&lines.bytes) {
                            Ok(record) => {
                                let order = versions.entry(record.entityKey).or_insert_with(|| record.order.clone());
                                if record.order > *order { *order = record.order; }
                            }
                            Err(error) => {
                                damaged += 1;
                                if damaged == 1 {
                                    operit_util::AppLogger::AppLogger::w("TransactionSync",
                                        &format!("Invalid legacy version at {path}:{}: {error}", lines.line_number));
                                }
                            }
                        }
                    }
                }
            }
            self.withJournal(|journal| {
                journal.import_entity_versions(&versions, damaged)?;
                self.cleanLegacyEntityVersions(journal);
                Ok(())
            })?;
        }
        ready.store(true, Ordering::Release);
        Ok(())
    }

    /// Records bootstrap operations as the current materialized entity versions.
    #[allow(non_snake_case)]
    pub fn recordBootstrapAppliedOperations(
        &self,
        operations: &[SyncOperation],
    ) -> Result<(), SyncOperationStoreError> {
        if operations.is_empty() {
            return Ok(());
        }
        self.ensureEntityVersions()?;
        let mut pendingVersions = BTreeMap::new();
        for operation in operations {
            let key = syncEntityVersionKey(operation)?;
            let incoming = SyncOperationOrder::fromOperation(operation);
            if pendingVersions
                .get(&key)
                .map(|current| incoming > *current)
                .unwrap_or(true)
            {
                pendingVersions.insert(key, incoming);
            }
        }
        self.withJournal(|journal| journal.transaction(|tx| {
            for (key, order) in pendingVersions {
                crate::Transaction::Journal::write_entity_version(tx, &key, &order, true)?;
            }
            Ok(())
        }))
    }

    /// Reports known entity state, including synchronized deletion tombstones.
    pub(crate) fn hasEntityVersion(&self, domain: &str, entityType: &str, entityId: &str) -> Result<bool, SyncOperationStoreError> {
        self.ensureEntityVersions()?;
        let key = serde_json::to_string(&(domain, entityType, entityId))?;
        self.withJournal(|journal| Ok(!journal.entity_versions(&[key])?.is_empty()))
    }

    /// Returns whether an entity operation is newer than the last operation applied locally.
    #[allow(non_snake_case)]
    pub fn shouldApplyOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<bool, SyncOperationStoreError> {
        Ok(self.shouldApplyOperations(std::slice::from_ref(operation))?[0])
    }

    /// Resolves an ordered operation batch against one in-memory entity-version snapshot.
    #[allow(non_snake_case)]
    pub fn shouldApplyOperations(
        &self,
        operations: &[impl std::borrow::Borrow<SyncOperation>],
    ) -> Result<Vec<bool>, SyncOperationStoreError> {
        if operations.is_empty() { return Ok(Vec::new()); }
        self.ensureEntityVersions()?;
        let keys = operations.iter().map(|op| syncEntityVersionKey(op.borrow())).collect::<Result<Vec<_>, _>>()?;
        let mut versions = self.withJournal(|journal| journal.entity_versions(&keys))?;
        let mut decisions = Vec::with_capacity(operations.len());
        for (operation, key) in operations.iter().zip(keys) {
            let incoming = SyncOperationOrder::fromOperation(operation.borrow());
            let shouldApply = versions.get(&key).is_none_or(|current| incoming > *current);
            if shouldApply { versions.insert(key, incoming); }
            decisions.push(shouldApply);
        }
        Ok(decisions)
    }

    /// Records the newest operation that has been materialized for one synchronized entity.
    #[allow(non_snake_case)]
    pub fn recordAppliedOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<(), SyncOperationStoreError> {
        self.recordAppliedOperations(std::slice::from_ref(operation))
    }

    /// Records one applied operation batch with a single entity-version metadata write.
    #[allow(non_snake_case)]
    pub fn recordAppliedOperations(
        &self,
        operations: &[SyncOperation],
    ) -> Result<(), SyncOperationStoreError> {
        if operations.is_empty() {
            return Ok(());
        }
        self.withJournal(|journal| journal.transaction(|tx| {
            for operation in operations {
                crate::Transaction::Journal::write_entity_version(tx, &syncEntityVersionKey(operation)?,
                    &SyncOperationOrder::fromOperation(operation), false)?;
            }
            Ok(())
        }))
    }

    /// Observes received business sequences once without acknowledging owner application.
    /// Control traffic retains its separate clock so missing business predecessors remain visible.
    #[allow(non_snake_case)]
    pub fn observeOperations<'a>(
        &self,
        operations: impl IntoIterator<Item = &'a SyncOperation>,
    ) -> Result<(), SyncOperationStoreError> {
        // Consume caller iterators before taking write ownership. A callback may itself
        // inspect the journal, and repeated delivery usually advances no component.
        let mut advances = BTreeMap::new();
        for operation in operations {
            if operation.domain == NETWORK_CONTROL_SYNC_DOMAIN {
                return Err(SyncOperationStoreError::Message("Control operations require their independent clock".into()));
            }
            let sequence = advances.entry(operation.originDeviceId.as_str()).or_insert(0);
            *sequence = (*sequence).max(operation.sequence);
        }
        if advances.is_empty() || self.sharedState.clock.load().as_ref().is_some_and(|clock| {
            advances.iter().all(|(origin, sequence)| clock.sequenceFor(origin) >= *sequence)
        }) { return Ok(()); }
        let _writer = lockSyncState(&self.sharedState.clockWrite, "clock")?;
        let mut clock = self.currentLocalClock()?;
        let mut changed = false;
        for (origin, sequence) in advances {
            if sequence > clock.sequenceFor(origin) {
                clock.setSequence(origin.to_owned(), sequence);
                changed = true;
            }
        }
        if changed {
            self.writeLocalClockValue(&clock)?;
            self.sharedState.clock.store(Some(Arc::new(clock)));
        }
        Ok(())
    }

    /// Acknowledges received control operations with one write of their independent clock.
    ///
    /// Control operations are replayed into every peer but must not advance the
    /// origin's business sequence: a later authority command would otherwise
    /// hide an earlier chat or file operation that this device still needs.
    pub fn observeNetworkControlOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        if operations.iter().any(|operation| operation.domain != NETWORK_CONTROL_SYNC_DOMAIN) {
            return Err(SyncOperationStoreError::Message(format!(
                "network-control acknowledgement requires a {NETWORK_CONTROL_SYNC_DOMAIN} operation"
            )));
        }
        // A replay already covered by the committed vector does not publish a clock.
        if operations.is_empty() || self.sharedState.clock.load().as_ref().is_some_and(|clock| {
            operations.iter().all(|op| clock.sequenceFor(&networkControlClockKey(&op.originDeviceId)) >= op.sequence)
        }) { return Ok(()); }
        let clockState = lockSyncState(&self.sharedState.clockWrite, "clock")?;
        let mut clock = self.currentLocalClock()?;
        let mut changed = false;
        for operation in operations {
            let key = networkControlClockKey(&operation.originDeviceId);
            if operation.sequence > clock.sequenceFor(&key) {
                clock.setSequence(key, operation.sequence);
                changed = true;
            }
        }
        if changed { self.writeLocalClockValue(&clock)?; }
        self.sharedState.clock.store(Some(Arc::new(clock)));
        Ok(())
    }

    /// Encodes operation payloads that are stored encrypted in the sync log.
    fn encodeOperationPayload<'a>(
        &self,
        operation: &'a SyncOperation,
    ) -> Result<Cow<'a, SyncOperation>, SyncOperationStoreError> {
        if !encryptedPreferenceSyncOperation(operation) {
            return Ok(Cow::Borrowed(operation));
        }
        let encryption = PreferencesEncryption::load_or_create()
            .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?;
        self.encodeOperationPayloadWithEncryption(operation, Some(&encryption))
    }

    /// Encodes one operation using a batch-owned preferences encryption context.
    #[allow(non_snake_case)]
    fn encodeOperationPayloadWithEncryption<'a>(
        &self,
        operation: &'a SyncOperation,
        encryption: Option<&PreferencesEncryption>,
    ) -> Result<Cow<'a, SyncOperation>, SyncOperationStoreError> {
        if !encryptedPreferenceSyncOperation(operation) {
            return Ok(Cow::Borrowed(operation));
        }
        let encryption = encryption.ok_or_else(|| {
            SyncOperationStoreError::Message(
                "encrypted preferences operation requires an encryption context".to_string(),
            )
        })?;
        let payloadBytes = serde_json::to_vec(&operation.payload)?;
        let encryptedPayload = encryption
            .encrypt(&encryptedPreferenceSyncPayloadAad(operation), &payloadBytes)
            .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?;
        let payload = serde_json::to_value(StoredEncryptedSyncPayload {
            format: ENCRYPTED_SYNC_PAYLOAD_FORMAT.to_string(),
            envelope: serde_json::from_slice(&encryptedPayload)?,
        })?;
        Ok(Cow::Owned(operation.with_payload(payload)))
    }

    /// Decodes operation payloads that are stored encrypted in the sync log.
    fn decodeOperationPayload(
        &self,
        operation: SyncOperation,
    ) -> Result<SyncOperation, SyncOperationStoreError> {
        self.decodeOperationPayloadWithEncryption(operation, &mut None)
    }

    /// Reuses the host key within one read batch and releases it when that batch finishes.
    fn decodeOperationPayloadWithEncryption(
        &self, operation: SyncOperation, encryption: &mut Option<PreferencesEncryption>,
    ) -> Result<SyncOperation, SyncOperationStoreError> {
        let Some(payload) = self.decryptOperationPayload(&operation, encryption)? else { return Ok(operation); };
        Ok(operation.with_payload(serde_json::from_slice(&payload)?))
    }

    /// Shares authenticated payload decoding between ordinary reads and legacy identity upgrades.
    fn decryptOperationPayload(
        &self, operation: &SyncOperation, encryption: &mut Option<PreferencesEncryption>,
    ) -> Result<Option<Vec<u8>>, SyncOperationStoreError> {
        if !storedEncryptedSyncPayload(&operation.payload) { return Ok(None); }
        if encryption.is_none() {
            *encryption = Some(PreferencesEncryption::load_existing()
                .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?);
        }
        let encryption = encryption.as_ref().expect("encrypted batch has a key");
        let storedPayload: StoredEncryptedSyncPayload =
            serde_json::from_value(operation.payload.clone())?;
        let payloadBytes = serde_json::to_vec(&storedPayload.envelope)?;
        let decryptedPayload = encryption
            .decrypt(
                &encryptedPreferenceSyncPayloadAad(&operation),
                &payloadBytes,
            )
            .map_err(|error| SyncOperationStoreError::Message(format!(
                "Cannot decrypt preference history op={} entity={}: {error}",
                operation.opId, operation.entityId,
            )))?;
        Ok(Some(decryptedPayload))
    }

    /// Verifies the retained original's old bytes before deriving its order-independent fingerprint.
    pub(crate) fn canonicalStoredFingerprint(&self, content: &str, fingerprint: &str) -> Result<String, SyncOperationStoreError> {
        let stored: SyncOperation = serde_json::from_str(content)?;
        let payload = match self.decryptOperationPayload(&stored, &mut None)? {
            Some(payload) => serde_json::value::RawValue::from_string(String::from_utf8(payload)
                .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?)?,
            None => serde_json::from_str::<SyncOperation<Box<serde_json::value::RawValue>>>(content)?.payload,
        };
        let legacy = crate::Transaction::digest(&stored.with_payload(&payload)).map_err(SyncOperationStoreError::Message)?;
        let original = stored.with_payload(serde_json::from_str(payload.get())?);
        let canonical = crate::Transaction::operation_digest(&original).map_err(SyncOperationStoreError::Message)?;
        if fingerprint != legacy && fingerprint != canonical {
            return Err(SyncOperationStoreError::Message(format!("Stored immutable operation fingerprint differs: {}", original.opId)));
        }
        Ok(canonical)
    }

    /// Scans one origin journal raw, classifying every line as decodable or
    /// corruption. Diagnostics use this; it never fails on damaged content,
    /// only on host storage errors. Payload envelopes are not decrypted here.
    #[allow(non_snake_case)]
    pub fn scanOperationLog(
        &self,
        deviceId: &str,
    ) -> Result<OperationLogScan, SyncOperationStoreError> {
        let mut scan = OperationLogScan {
            deviceId: deviceId.to_string(),
            ..Default::default()
        };
        let path = self.operationsPath(deviceId);
        let _guard = lockSyncState(&self.sharedState.legacyFiles, "legacy journal diagnostics")?;
        if !self.storageHost.exists(&path)? { return Ok(scan); }
        scan.exists = true;
        let mut lines = JournalLines::new(self.storageHost.as_ref(), &path);
        while lines.next()? {
            let line = std::str::from_utf8(&lines.bytes).map_err(|error| SyncOperationStoreError::Message(error.to_string()))?;
            let byteOffset = lines.offset;
            let lineNumber = lines.line_number;
            let lineLength = u64::try_from(line.len()).map_err(|_| {
                SyncOperationStoreError::Message(
                    "sync operation line length does not fit u64".to_string(),
                )
            })?;
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                match serde_json::from_str::<SyncOperation>(trimmed) {
                    Ok(operation) => {
                        scan.decodedLines += 1;
                        scan.highestSequence = scan.highestSequence.max(operation.sequence);
                        scan.operations.push(operation);
                    }
                    Err(error) => scan.findings.push(OperationLogLineFinding {
                        deviceId: deviceId.to_string(),
                        lineNumber,
                        byteOffset,
                        byteLength: lineLength,
                        error: error.to_string(),
                    }),
                }
            }
            scan.totalLines += 1;
        }
        Ok(scan)
    }

    /// A concurrent durable commit wins over a cold read of an earlier revision.
    fn loadCachedJson<T>(
        &self, cache: &arc_swap::ArcSwapOption<T>, path: &str,
    ) -> Result<Arc<T>, SyncOperationStoreError>
    where
        T: serde::de::DeserializeOwned + Default,
    {
        if let Some(value) = cache.load_full() { return Ok(value); }
        let loaded: Arc<T> = Arc::new(self.readJson(path)?);
        let previous = cache.compare_and_swap(&None::<Arc<T>>, Some(loaded.clone()));
        Ok(previous.as_ref().cloned().unwrap_or(loaded))
    }

    /// Reads a metadata document from the storage host.
    fn readJson<T>(&self, path: &str) -> Result<T, SyncOperationStoreError>
    where
        T: serde::de::DeserializeOwned + Default,
    {
        if !self.storageHost.exists(path)? {
            return Ok(T::default());
        }
        let content = String::from_utf8(self.storageHost.readBytes(path)?)
            .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?;
        if content.trim().is_empty() {
            return Ok(T::default());
        }
        Ok(serde_json::from_str(&content)?)
    }

    /// Writes one JSON metadata document while its dedicated metadata lock is held.
    fn writeJson<T>(&self, path: &str, value: &T) -> Result<(), SyncOperationStoreError>
    where
        T: serde::Serialize,
    {
        let content = serde_json::to_vec_pretty(value)?;
        self.storageHost.writeBytesAtomically(path, &content)?;
        Ok(())
    }

    /// Returns the vector-clock metadata path.
    #[allow(non_snake_case)]
    fn clockPath(&self) -> String {
        format!("{}/clocks.json", self.rootPath)
    }

    /// Returns the registered-device metadata path.
    #[allow(non_snake_case)]
    fn devicesPath(&self) -> String {
        format!("{}/devices.json", self.rootPath)
    }

    /// Returns the stable local-device identifier path.
    #[allow(non_snake_case)]
    fn localDeviceIdPath(&self) -> String {
        format!("{}/local_device_id", self.rootPath)
    }

    /// Locates the read-only legacy conflict index for one-time migration.
    #[allow(non_snake_case)]
    fn entityVersionsPath(&self) -> String {
        format!("{}/entity_versions.jsonl", self.rootPath)
    }

    /// Returns the local operation export-floor metadata path.
    #[allow(non_snake_case)]
    fn exportFloorsPath(&self) -> String {
        format!("{}/export_floors.json", self.rootPath)
    }

    /// Returns the JSONL operation-log path for one origin device. Public for
    /// diagnostics that copy or back up the raw journal beside the store APIs.
    #[allow(non_snake_case)]
    pub fn operationsPath(&self, deviceId: &str) -> String {
        format!(
            "{}/operations/{}.jsonl",
            self.rootPath,
            storageSafeId(deviceId)
        )
    }

    /// Returns the reversible quarantine sidecar path for one origin device.
    #[allow(non_snake_case)]
    fn quarantinePath(&self, deviceId: &str) -> String {
        format!(
            "{}/operations/{}.jsonl.quarantine",
            self.rootPath,
            storageSafeId(deviceId)
        )
    }

    /// Moves the journal lines at the given byte offsets out of one origin
    /// log into a reversible quarantine sidecar, holding the same per-origin
    /// lock as appends, then invalidates every cached view of the journal.
    /// Nothing is deleted: each moved line is preserved verbatim with its
    /// original offset, a stable hash and a timestamp. Offsets must come from
    /// scanOperationLog findings; the byte accounting is identical.
    #[allow(non_snake_case)]
    pub fn quarantineOperationLines(
        &self,
        deviceId: &str,
        byteOffsets: &[u64],
    ) -> Result<Vec<QuarantinedOperationLine>, SyncOperationStoreError> {
        let legacy = lockSyncState(&self.sharedState.legacyFiles, "legacy journal diagnostics")?;
        let path = self.operationsPath(deviceId);
        if !self.storageHost.exists(&path)? { return Ok(Vec::new()); }
        let targets: BTreeSet<u64> = byteOffsets.iter().copied().collect();
        let mut kept = String::new();
        let mut moved = Vec::new();
        let now = tryCurrentTimeMillis().map_err(SyncOperationStoreError::Message)?;
        let mut lines = JournalLines::new(self.storageHost.as_ref(), &path);
        while lines.next()? {
            let line = std::str::from_utf8(&lines.bytes).map_err(|error| SyncOperationStoreError::Message(error.to_string()))?;
            let byteOffset = lines.offset;
            let lineLength = u64::try_from(line.len()).map_err(|_| {
                SyncOperationStoreError::Message(
                    "sync operation line length does not fit u64".to_string(),
                )
            })?;
            if targets.contains(&byteOffset) {
                let mut hasher = DefaultHasher::new();
                line.hash(&mut hasher);
                moved.push(QuarantinedOperationLine {
                    deviceId: deviceId.to_string(),
                    byteOffset,
                    byteLength: lineLength,
                    lineHash: format!("{:016x}", hasher.finish()),
                    quarantinedAt: now,
                    line: line.trim_end_matches('\n').to_string(),
                });
            } else {
                kept.push_str(line);
            }
        }
        if moved.is_empty() {
            return Ok(moved);
        }
        let sidecarPath = self.quarantinePath(deviceId);
        let mut sidecar = if self.storageHost.exists(&sidecarPath)? {
            String::from_utf8(self.storageHost.readBytes(&sidecarPath)?)
                .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?
        } else {
            String::new()
        };
        for entry in &moved {
            let encoded = serde_json::to_vec(entry)?;
            sidecar.push_str(
                std::str::from_utf8(&encoded)
                    .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?,
            );
            sidecar.push('\n');
        }
        // Preserve the recovery copy before removing bytes. Migration and other
        // repairs may only observe the pair after both publications finish.
        self.storageHost.writeBytesAtomically(&sidecarPath, sidecar.as_bytes())?;
        self.storageHost.writeBytesAtomically(&path, kept.as_bytes())?;
        drop(legacy);
        self.reloadNetworkControlState()?;
        publishSyncMutation();
        Ok(moved)
    }
}

/// Returns the lock shards shared by stores using the same host and synchronization root.
#[allow(non_snake_case)]
fn syncOperationStoreSharedState(
    storageHost: &Arc<dyn RuntimeStorageHost>,
    rootPath: &str,
) -> Arc<SyncOperationStoreSharedState> {
    static SHARED_STATES: arc_swap::ArcSwapOption<
        HashMap<SyncOperationStoreRegistryKey, Weak<SyncOperationStoreSharedState>>,
    > = arc_swap::ArcSwapOption::const_empty();
    let key = SyncOperationStoreRegistryKey {
        storageHost: Arc::downgrade(storageHost),
        rootPath: rootPath.to_string(),
    };
    let current = SHARED_STATES.load();
    if let Some(state) = current.as_deref().and_then(|states| states.get(&key)).and_then(Weak::upgrade) {
        return state;
    }
    drop(current);
    let candidate = Arc::new(SyncOperationStoreSharedState::default());
    let mut selected = candidate.clone();
    SHARED_STATES.rcu(|current| {
        if let Some(state) = current.as_deref().and_then(|states| states.get(&key)).and_then(Weak::upgrade) {
            selected = state;
            return current.clone();
        }
        let mut states = current.as_deref().cloned().unwrap_or_default();
        states.retain(|_, state| state.strong_count() > 0);
        states.insert(key.clone(), Arc::downgrade(&candidate));
        selected = candidate.clone();
        Some(Arc::new(states))
    });
    selected
}

/// Acquires one synchronization-state shard and reports poisoning as a store error.
#[allow(non_snake_case)]
fn lockSyncState<'a, T>(
    state: &'a Mutex<T>,
    name: &str,
) -> Result<MutexGuard<'a, T>, SyncOperationStoreError> {
    state.lock().map_err(|_| {
        SyncOperationStoreError::Message(format!("sync operation store {name} mutex is poisoned"))
    })
}

impl Default for SyncClock {
    /// Creates the default empty vector clock.
    fn default() -> Self {
        Self::empty()
    }
}

/// Returns the current wall-clock timestamp used for operation ordering.
#[allow(non_snake_case)]
fn currentTimeMillis() -> Result<i64, SyncOperationStoreError> {
    tryCurrentTimeMillis().map_err(SyncOperationStoreError::Message)
}

/// Converts one device identifier into a safe operation-log file name.
#[allow(non_snake_case)]
fn storageSafeId(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

#[allow(non_snake_case)]
/// Reports whether this decoded operation carries encrypted Space preferences.
fn encryptedPreferenceSyncOperation(operation: &SyncOperation) -> bool {
    operation.domain == "preferences"
        && matches!(operation.operation.as_str(), "set" | "transaction")
        && operation.payload.get("encrypted").and_then(Value::as_bool) == Some(true)
}

/// Reports whether one stored operation payload is an encrypted sync envelope.
#[allow(non_snake_case)]
fn storedEncryptedSyncPayload(payload: &Value) -> bool {
    payload.get("format").and_then(Value::as_str) == Some(ENCRYPTED_SYNC_PAYLOAD_FORMAT)
}

#[allow(non_snake_case)]
/// Builds authenticated data for an encrypted preferences sync payload.
fn encryptedPreferenceSyncPayloadAad(operation: &SyncOperation) -> String {
    format!(
        "{RUNTIME_SYNC_PREFERENCES_PAYLOADS_DIR_PATH}/{}",
        operation.entityId
    )
}

/// Identifies one independently compactable state within its origin's operation log.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[allow(non_snake_case)]
struct SyncEntityKey {
    originDeviceId: String,
    domain: String,
    entityType: String,
    entityId: String,
}

/// Cuts one ordered operation page at a serialized-byte budget.
///
/// Callers pass an already compacted, count-bounded page; this bounds what one
/// store contributes to a merged synchronization page. The first operation is
/// always kept so one oversized record cannot stall the export.
pub fn boundSyncOperationPage(    operations: Vec<SyncOperation>,
    maxBytes: usize,
) -> Vec<SyncOperation> {
    let mut page = Vec::new();
    let mut bytes = 0usize;
    for operation in operations {
        let mut measured = SerializedByteCount::default();
        let _ = serde_json::to_writer(&mut measured, &operation);
        let size = measured.0;
        if !page.is_empty() && bytes.saturating_add(size) > maxBytes {
            break;
        }
        bytes = bytes.saturating_add(size);
        page.push(operation);
    }
    page
}

/// Preserves preference history for identity replay and compacts other replaceable entity states.
#[allow(non_snake_case)]
pub fn compactSyncOperations(operations: Vec<SyncOperation>) -> Vec<SyncOperation> {
    let mut latestSequences = BTreeMap::<SyncEntityKey, i64>::new();
    for operation in &operations {
        if operation.semantics == SyncOperationSemantics::EntityState {
            latestSequences
                .entry(syncEntityKey(operation))
                .and_modify(|sequence| *sequence = (*sequence).max(operation.sequence))
                .or_insert(operation.sequence);
        }
    }
    operations
        .into_iter()
        .filter(|operation| {
            operation.domain == "preferences"
                || operation.semantics == SyncOperationSemantics::Transaction
                || latestSequences.get(&syncEntityKey(operation)) == Some(&operation.sequence)
        })
        .collect()
}

/// Builds the origin-scoped identity used for operation-log compaction.
#[allow(non_snake_case)]
fn syncEntityKey(operation: &SyncOperation) -> SyncEntityKey {
    SyncEntityKey {
        originDeviceId: operation.originDeviceId.clone(),
        domain: operation.domain.clone(),
        entityType: operation.entityType.clone(),
        entityId: operation.entityId.clone(),
    }
}

/// Encodes one entity identity without relying on path or delimiter parsing.
#[allow(non_snake_case)]
pub(crate) fn syncEntityVersionKey(operation: &SyncOperation) -> Result<String, SyncOperationStoreError> {
    serde_json::to_string(&(
        operation.domain.as_str(),
        operation.entityType.as_str(),
        operation.entityId.as_str(),
    ))
    .map_err(SyncOperationStoreError::from)
}

/// Builds the per-origin clock key that acknowledges network-control operations.
#[allow(non_snake_case)]
fn networkControlClockKey(originDeviceId: &str) -> String {
    format!("{originDeviceId}:control")
}

#[cfg(test)]
#[path = "tests/SyncOperationStoreTests.rs"]
mod SyncOperationStoreTests;

impl SyncOperationStore {
    #[cfg(not(feature = "sqlite-journal"))]
    pub(crate) fn withJournal<T>(&self, _action: impl FnOnce(&mut crate::Transaction::Journal) -> Result<T, SyncOperationStoreError>) -> Result<T, SyncOperationStoreError> {
        Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()))
    }

    #[cfg(feature = "sqlite-journal")]
    pub(crate) fn withJournal<T>(&self, action: impl FnOnce(&mut crate::Transaction::Journal) -> Result<T, SyncOperationStoreError>) -> Result<T, SyncOperationStoreError> {
        let mut state = lockSyncState(&self.sharedState.journal, "transaction journal")?;
        if state.is_none() {
            let mut journal = crate::Transaction::Journal::open(self.storageHost.as_ref(), &self.rootPath)?;
            if let Err(error) = self.importLegacyJournal(&mut journal) {
                // Business files remain authoritative when the retired ledger cannot be imported.
                // Opening owners against the empty journal rebuilds their normal replay baselines.
                let clock = self.readJson(&self.clockPath()).unwrap_or_default();
                journal.reset_failed_import(&clock)?;
                operit_util::AppLogger::AppLogger::w("TransactionSync", &format!(
                    "sync_legacy.reset root={} reason={error}; rebuilding baselines from business data",
                    self.rootPath,
                ));
            }
            journal.reclaim_sql_copies()?;
            #[cfg(feature = "full")]
            journal.retire_nonportable_files()?;
            // Retry interrupted post-commit deletion without re-reading the old index.
            self.cleanLegacyEntityVersions(&mut journal);
            // Also clean leftovers from earlier migrations, without importing them again.
            if let Err(error) = self.cleanLegacyJournal() {
                operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_legacy.cleanup: {error}"));
            }
            #[cfg(feature = "full")]
            if let Err(error) = journal.migrate_file_index(self.storageHost.as_ref()).and_then(|_| {
                journal.collect_blobs(self.storageHost.as_ref(), &self.rootPath, currentTimeMillis()?, None)
            }) {
                operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_files.upgrade: {error}"));
            }
            *state = Some(journal);
            self.sharedState.journalOpened.store(true, Ordering::Release);
        }
        action(state.as_mut().expect("journal opened"))
    }

    /// Cleanup is independent of journal availability and can be retried on the next open.
    fn cleanLegacyEntityVersions(&self, journal: &mut crate::Transaction::Journal) {
        let mut cleanup = || -> Result<(), SyncOperationStoreError> {
            if journal.entity_versions_cleanup_ready()? {
                let _legacy = lockSyncState(&self.sharedState.legacyFiles, "version cleanup")?;
                let path = self.entityVersionsPath();
                if self.storageHost.exists(&path)? { self.storageHost.delete(&path, false)?; }
            }
            Ok(())
        };
        if let Err(error) = cleanup() {
            operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("entity_versions.cleanup: {error}"));
        }
    }

    /// Private legacy files are removed only after the SQL import marker is committed.
    fn cleanLegacyJournal(&self) -> Result<(), SyncOperationStoreError> {
        let _legacy = lockSyncState(&self.sharedState.legacyFiles, "legacy cleanup")?;
        for name in ["operations", "pending"] {
            let path = format!("{}/{name}", self.rootPath);
            for entry in self.storageHost.list(&path)? {
                if entry.path.starts_with(&format!("{path}/")) { self.storageHost.delete(&entry.path, true)?; }
            }
            if self.storageHost.exists(&path)? { self.storageHost.delete(&path, true)?; }
        }
        for name in ["receive_state.json", "devices.json", "preference_outboxes.json"] {
            let path = format!("{}/{name}", self.rootPath);
            if self.storageHost.exists(&path)? { self.storageHost.delete(&path, false)?; }
        }
        Ok(())
    }

    /// Attach the live chat database to this identity's existing maintenance schedule.
    #[cfg(feature = "full")]
    pub(crate) fn registerChatMaintenance(&self, store: &crate::SqliteStore::SqliteStore) {
        self.sharedState.chatMaintenance.store(Some(Arc::new(store.chat_maintenance())));
    }

    /// Collection is amortized across writers; a failed deletion remains queued for retry.
    #[cfg(feature = "full")]
    pub fn collectBlobs(&self, sql_paths: Option<&[String]>) {
        let Ok(now) = currentTimeMillis() else { return; };
        let last = &self.sharedState.lastBlobCollection[usize::from(sql_paths.is_some())];
        let due = |at: &Option<Arc<i64>>| at.as_deref().is_none_or(|at| now.saturating_sub(*at) >= 60_000);
        let stamp = Some(Arc::new(now));
        let previous = last.rcu(|at| if due(at) { stamp.clone() } else { at.clone() });
        if !due(&previous) { return; }
        if let Err(error) = self.withJournal(|journal| {
            journal.migrate_file_index(self.storageHost.as_ref())?;
            journal.collect_blobs(self.storageHost.as_ref(), &self.rootPath, now, sql_paths)
        }) {
            last.compare_and_swap(&stamp, None);
            operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_files.cleanup: {error}"));
        }
        // Only the background scanner may rebuild a legacy chat file, never a sync manifest request.
        if sql_paths.is_none() {
            let chat = self.sharedState.chatMaintenance.load_full();
            if let Some(chat) = chat {
                if let Err(error) = chat.reclaim() {
                    operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("chat.reclaim: {error}"));
                }
            }
        }
    }

    /// Check presence without borrowing the connection used by the active transaction.
    pub(crate) fn hasTransactionJournal(&self) -> Result<bool, SyncOperationStoreError> {
        Ok(self.sharedState.journalOpened.load(Ordering::Acquire)
            || self.storageHost.exists(&format!("{}/transactions.sqlite", self.rootPath))?)
    }

    pub(crate) fn retirementOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        self.withJournal(|journal| journal.headers(None))?.iter().map(|record| self.original(&record.op_id)).collect()
    }

    pub(crate) fn retireTransactionJournal(&self) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        self.withJournal(|journal| journal.transaction(|tx| {
            // A retired endpoint must not reimport a legacy file left behind by a crash.
            tx.execute("INSERT OR IGNORE INTO journal_meta VALUES('entity_versions_imported','retired')", vec![])?;
            for table in ["originals", "legacy_receipts", "transaction_owners", "transaction_files", "entity_versions"] {
                tx.execute(&format!("DELETE FROM {table}"), vec![])?;
            }
            #[cfg(feature = "full")]
            for table in ["sync_file_sources", "sync_blob_references", "sync_owner_blob_references"] {
                tx.execute(&format!("DELETE FROM {table}"), vec![])?;
            }
            Ok(())
        }))
    }

    /// A single atomic import is the only reader of the retired file ledger.
    fn importLegacyJournal(&self, journal: &mut crate::Transaction::Journal) -> Result<(), SyncOperationStoreError> {
        use crate::Transaction::{Journal, LegacyReceiveState, text};
        use sha2::{Digest, Sha256};
        if journal.imported()? { return Ok(()); }
        let _legacy = lockSyncState(&self.sharedState.legacyFiles, "legacy import")?;
        let receivePath = format!("{}/receive_state.json", self.rootPath);
        let received: LegacyReceiveState = if self.storageHost.exists(&receivePath)? {
            serde_json::from_slice(&self.storageHost.readBytes(&receivePath)?)?
        } else { LegacyReceiveState::default() };
        if received.format_version.is_some_and(|version| version != 2) {
            return Err(SyncOperationStoreError::Message("Unsupported legacy receive format".into()));
        }
        let registry_path = format!("{}/preference_outboxes.json",self.rootPath);
        let files: BTreeMap<String,bool> = if self.storageHost.exists(&registry_path)? {
            serde_json::from_slice(&self.storageHost.readBytes(&registry_path)?)?
        } else { BTreeMap::new() };
        for (path, encrypted) in files { journal.register_file(&path, encrypted)?; }
        let devices: Vec<String> = self.readJson(&self.devicesPath())?;
        let directory = format!("{}/operations", self.rootPath);
        let mut paths: BTreeSet<String> = devices.iter().map(|device| self.operationsPath(device)).collect();
        paths.extend(self.storageHost.list(&directory)?.into_iter()
            .filter(|entry| !entry.isDirectory && entry.path.starts_with(&format!("{directory}/")) && entry.path.ends_with(".jsonl"))
            .map(|entry| entry.path));
        journal.transaction(|tx| {
            Journal::import_receipts(tx, &received)?;
            for path in paths {
                if !self.storageHost.exists(&path)? { continue; }
                let mut lines = JournalLines::new(self.storageHost.as_ref(), &path);
                while lines.next()? {
                    if lines.bytes.iter().all(u8::is_ascii_whitespace) { continue; }
                    let stored: SyncOperation = serde_json::from_slice(&lines.bytes)?;
                    let original = self.decodeOperationPayload(stored.clone())?;
                    Journal::put(tx, &original, &stored, false, |content, fingerprint| self.canonicalStoredFingerprint(content, fingerprint))?;
                }
            }
            for (id, raw) in &received.pending {
                let pending: Value = serde_json::from_str(raw.get())?;
                let stored: SyncOperation = if pending.get("record").is_some() {
                    let record: JournalRecord = serde_json::from_value(pending["record"].clone())?;
                    let key = pending.get("revision").and_then(Value::as_str)
                        .map(|revision| format!("{id}:{revision}")).unwrap_or_else(|| id.clone());
                    let path = format!("{}/pending/{:x}.json", self.rootPath, Sha256::digest(key.as_bytes()));
                    self.readRecordAt(&path, &record)?
                } else { serde_json::from_value(pending.clone())? };
                let original = self.decodeOperationPayload(stored)?;
                if original.opId != *id { return Err(SyncOperationStoreError::Message("Invalid legacy pending identity".into())); }
                let stored = self.encodeOperationPayload(&original)?;
                Journal::put(tx, &original, &stored, true, |content, fingerprint| self.canonicalStoredFingerprint(content, fingerprint))?;
                tx.execute("INSERT OR REPLACE INTO journal_work SELECT id,1 FROM originals WHERE id=?1", vec![text(id)])?;
                tx.execute("DELETE FROM preference_unapplied WHERE id=?1", vec![text(id)])?;
            }
            Journal::finish_import(tx)
        })
    }

    fn original(&self, id: &str) -> Result<SyncOperation, SyncOperationStoreError> {
        self.originalWithEncryption(id, &mut None)
    }

    /// Reads one immutable original using the current batch's decryption context.
    fn originalWithEncryption(&self, id: &str, encryption: &mut Option<PreferencesEncryption>) -> Result<SyncOperation, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        let stored = self.withJournal(|journal| journal.get(id))?
            .ok_or_else(|| SyncOperationStoreError::Message(format!("Missing immutable original {id}")))?;
        self.decodeOperationPayloadWithEncryption(stored, encryption)
    }

    #[cfg(not(feature = "sqlite-journal"))]
    fn storeOriginals(&self, _operations: &[SyncOperation], _pending: bool) -> Result<(), SyncOperationStoreError> {
        Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()))
    }

    #[cfg(feature = "sqlite-journal")]
    fn storeOriginals(&self, operations: &[SyncOperation], pending: bool) -> Result<(), SyncOperationStoreError> {
        for operation in operations.iter().filter(|operation|!pending || !operation.isSqlOwned()) {
            crate::SyncBlobIo::verify_transaction(self.storageHost.as_ref(),&self.rootPath,operation).map_err(SyncOperationStoreError::Message)?;
        }
        let encryption = operations.iter().filter(|operation|!pending || !operation.isSqlOwned()).any(encryptedPreferenceSyncOperation)
            .then(PreferencesEncryption::load_or_create).transpose()
            .map_err(|error| SyncOperationStoreError::Message(error.to_string()))?;
        self.withJournal(|journal| journal.transaction(|tx| {
            if pending {
                let received = operations.iter().filter(|op| !op.isSqlOwned()).collect::<Vec<_>>();
                return crate::Transaction::Journal::put_received(tx, &received,
                    |op| self.encodeOperationPayloadWithEncryption(op, encryption.as_ref()),
                    |content, fingerprint| self.canonicalStoredFingerprint(content, fingerprint));
            }
            for operation in operations {
                let stored = self.encodeOperationPayloadWithEncryption(operation, encryption.as_ref())?;
                crate::Transaction::Journal::put(tx, operation, &stored, pending, |content, fingerprint| self.canonicalStoredFingerprint(content, fingerprint))?;
            }
            Ok(())
        }))
    }

    /// Publish the replacement, coverage and retired originals in one durable journal decision.
    #[cfg(feature = "sqlite-journal")]
    pub(crate) fn seal_preference_history(&self, operation: &SyncOperation, paths: &[String],
        covered: &BTreeSet<String>) -> Result<(), SyncOperationStoreError> {
        use crate::Transaction::Journal;
        use operit_host_api::SqliteValue::Text;
        let stored = self.encodeOperationPayload(operation)?;
        let mut required = SyncReceipt::default();
        for id in covered { crate::Transaction::compaction::observe_id(&mut required, id); }
        self.withJournal(|j| j.transaction(|tx| {
            Journal::put(tx, operation, &stored, false, |body, fp| self.canonicalStoredFingerprint(body, fp))?;
            if tx.query("SELECT 1 FROM applied_originals WHERE id=?1", vec![Text(operation.opId.clone())])?.is_empty() {
                return Err(SyncOperationStoreError::Message("Retention initialization was not published".into()));
            }
            tx.execute("INSERT OR IGNORE INTO preference_coverage(path,id) VALUES(?1,?2)",
                vec![Text(operation.entityId.clone()), Text(operation.opId.clone())])?;
            tx.execute("INSERT OR REPLACE INTO preference_retention(id,required) VALUES(?1,?2)",
                vec![Text(operation.opId.clone()), Text(serde_json::to_string(&required)?)])?;
            Journal::retire_covered(tx, paths, covered)
        }))?;
        publishSyncMutation();
        Ok(())
    }

    pub fn appendLocalOperation(&self, originDeviceId: &str, operation: NewSyncOperation) -> Result<SyncOperation, SyncOperationStoreError> {
        let control = operation.domain == NETWORK_CONTROL_SYNC_DOMAIN;
        let op = self.commitLocalOperation(originDeviceId, control, || Ok((operation, ())), |_, ()| {})?;
        publishSyncMutation();
        Ok(op)
    }

    /// Derive a local change from the last committed projection and publish it in journal order.
    /// Neither callback may perform I/O or reenter the store.
    pub(crate) fn commitLocalOperation<T>(
        &self, originDeviceId: &str, isControl: bool,
        prepare: impl FnOnce() -> Result<(NewSyncOperation, T), String>,
        publish: impl FnOnce(&SyncOperation, T),
    ) -> Result<SyncOperation, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        let control = beginControlWrite(&self.storageHost, &self.rootPath, isControl)?;
        let cached = lockSyncState(&self.sharedState.clockWrite, "clock")?;
        let mut clock = self.currentLocalClock()?;
        let op = self.withJournal(|journal| {
            let (operation, context) = prepare().map_err(SyncOperationStoreError::Message)?;
            let sequence = clock.sequenceFor(originDeviceId).max(journal.highest(originDeviceId)?)
                .checked_add(1).ok_or_else(|| SyncOperationStoreError::Message("Transaction sequence overflow".into()))?;
            let op = SyncOperation {
                opId: format!("{originDeviceId}:{sequence}"), originDeviceId: originDeviceId.into(), sequence,
                domain: operation.domain, entityType: operation.entityType, entityId: operation.entityId,
                operation: operation.operation, semantics: operation.semantics, payload: operation.payload,
                // Hybrid logical clock: never stamp a local edit below a business time
                // this journal already holds (received peer work included), so a device
                // with a fast wall clock cannot win LWW forever. A normal local clock
                // still wins whenever it is ahead of everything seen.
                createdAt: currentTimeMillis()?.max(journal.highest_business_time()?.saturating_add(1)), schemaVersion: 1,
            };
            let stored = self.encodeOperationPayload(&op)?;
            journal.transaction(|tx| {
                crate::Transaction::Journal::put(tx, &op, &stored, false, |content, fingerprint| self.canonicalStoredFingerprint(content, fingerprint))?;
                #[cfg(feature = "full")]
                crate::Transaction::Journal::publish_file(tx, &op)?;
                crate::Transaction::Journal::write_entity_version(tx, &syncEntityVersionKey(&op)?,
                    &SyncOperationOrder::fromOperation(&op), false)
            })?;
            publish(&op, context);
            Ok(op)
        })?;
        if let Some(control) = &control { control.update(|model| model.append_journal([&op]))?; }
        clock.setSequence(originDeviceId, op.sequence);
        self.writeLocalClockValue(&clock)?;
        self.sharedState.clock.store(Some(Arc::new(clock)));
        drop(cached);
        drop(control);
        Ok(op)
    }

    pub fn appendOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        self.commitOperations(operations)?;
        if !operations.is_empty() { publishSyncMutation(); }
        Ok(())
    }

    /// Defers notification until the binding owner publishes the corresponding snapshot.
    pub(crate) fn commitOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        if operations.is_empty() { return Ok(()); }
        let control = beginControlWrite(&self.storageHost, &self.rootPath, operations.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
        let cached = lockSyncState(&self.sharedState.clockWrite, "clock")?;
        let mut clock = self.currentLocalClock()?;
        self.storeOriginals(operations, false)?;
        if let Some(control) = &control { control.update(|model| model.append_journal(operations))?; }
        let mut changed = false;
        for op in operations {
            if op.sequence > clock.sequenceFor(&op.originDeviceId) {
                clock.setSequence(&op.originDeviceId, op.sequence);
                changed = true;
            }
        }
        // Received batches may already have published this clock before per-owner replay.
        if changed { self.writeLocalClockValue(&clock)?; }
        self.sharedState.clock.store(Some(Arc::new(clock)));
        drop(cached);
        drop(control);
        Ok(())
    }

    pub fn appendUnobservedOperation(&self, operation: &SyncOperation) -> Result<(), SyncOperationStoreError> {
        self.appendUnobservedOperations(std::slice::from_ref(operation))
    }

    pub fn appendUnobservedOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        self.commitUnobservedOperations(operations)?;
        if !operations.is_empty() { publishSyncMutation(); }
        Ok(())
    }

    /// Defers notification until the binding owner publishes the corresponding snapshot.
    pub(crate) fn commitUnobservedOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        if operations.is_empty() { return Ok(()); }
        let control = beginControlWrite(&self.storageHost, &self.rootPath, operations.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
        self.storeOriginals(operations, false)?;
        if let Some(control) = &control { control.update(|model| model.append_journal(operations))?; }
        drop(control);
        Ok(())
    }

    /// Returns this call's work, journaling file intents while SQL owners commit their own receipts.
    pub fn receiveOperations(&self, operations: &[SyncOperation]) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let mut incoming = BTreeMap::new();
        for operation in operations {
            operation.validateIdentity()?;
            if let Some(previous) = incoming.insert(operation.opId.as_str(), operation) {
                verifySyncOperation(previous, operation)?;
            }
        }
        let journalled = operations.iter().any(|op| !op.isSqlOwned());
        let control = beginControlWrite(&self.storageHost, &self.rootPath, operations.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
        if journalled { self.storeOriginals(operations, true)?; }
        let ids = self.pendingOperationIds()?;
        if let Some(control) = &control {
            let pending = ids.iter().collect::<BTreeSet<_>>();
            control.update(|model| model.receive(operations.iter().filter(|op| !op.isSqlOwned() && pending.contains(&op.opId))))?;
        }
        drop(control);
        if journalled { publishSyncMutation(); }
        let mut encryption = None;
        let mut pending = ids.into_iter().map(|id| match incoming.remove(id.as_str()) {
            Some(operation) => {
                if operation.isSqlOwned() {
                    verifySyncOperation(&self.originalWithEncryption(&id,&mut encryption)?,operation)?;
                }
                Ok(operation.clone())
            },
            None => self.originalWithEncryption(&id,&mut encryption),
        }).collect::<Result<Vec<_>,SyncOperationStoreError>>()?;
        pending.extend(self.fileRetryOperations()?);
        pending.extend(incoming.into_values().filter(|operation|operation.isSqlOwned()).cloned());
        Ok(pending)
    }

    /// The caller supplies a committed coverage proof for these exact originals.
    pub(crate) fn retireCoveredOperations<'a>(&self, operations: impl IntoIterator<Item = &'a SyncOperation>) -> Result<(), SyncOperationStoreError> {
        self.withJournal(|journal|journal.transaction(|tx|crate::Transaction::Journal::retire_ids(tx,
            operations.into_iter().map(|operation|operation.opId.clone()))))
    }

    pub fn pendingOperationIds(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        self.withJournal(|journal| journal.pending_ids())
    }

    pub fn pendingOperationCount(&self) -> Result<usize, SyncOperationStoreError> { Ok(self.pendingOperationIds()?.len()) }

    /// Retains receipts and identity checks while dropping synchronization work outside declared ownership.
    pub fn ignoreFileOperations(&self, domain: &str, path: &str) -> Result<(), SyncOperationStoreError> {
        let routes = crate::PreferenceLayout::routes(self.storageHost.clone()).map_err(SyncOperationStoreError::Message)?;
        self.withJournal(|journal| journal.transaction(|tx| {
            for path in std::iter::once(path).chain(routes.iter().filter(|(_,target)| target.as_str() == path).map(|(source,_)|source.as_str())) {
                let ids = tx.query("SELECT id FROM originals WHERE domain=?1 AND target=?2", vec![crate::Transaction::text(domain),crate::Transaction::text(path)])?
                    .iter().map(|row|row.valueAt(0)?.asString()).collect::<Result<Vec<_>,_>>()?;
                crate::Transaction::Journal::retire_ids(tx, ids)?;
                tx.execute("DELETE FROM transaction_files WHERE path=?1", vec![crate::Transaction::text(path)])?;
                tx.execute("DELETE FROM transaction_owners WHERE path=?1", vec![crate::Transaction::text(path)])?;
                #[cfg(feature = "full")]
                for table in ["sync_file_sources", "sync_owner_blob_references"] {
                    tx.execute(&format!("DELETE FROM {table} WHERE path=?1"), vec![crate::Transaction::text(path)])?;
                }
            }
            Ok(())
        }))?;
        operit_util::AppLogger::AppLogger::i("TransactionSync", &format!("sync_file.ignored domain={domain} path={path} reason=excluded"));
        Ok(())
    }

    /// Discovers committed and pending preference owners without decoding transaction payloads.
    pub fn preferenceOwnerPaths(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        self.withJournal(|journal| journal.owner_paths())
    }

    /// Decodes pending originals from one indexed SQL read.
    pub fn pendingOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let mut encryption = None;
        self.withJournal(|journal|journal.operations_with_status(1, None))?.into_iter()
            .map(|operation|self.decodeOperationPayloadWithEncryption(operation, &mut encryption)).collect()
    }

    /// Complete file replacements can retry directly; structured deltas still require correction.
    pub fn applicationOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let mut operations = self.pendingOperations()?;
        operations.extend(self.fileRetryOperations()?);
        Ok(operations)
    }

    /// Queries only failed ordinary files, without decoding unrelated skipped owner payloads.
    fn fileRetryOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        #[cfg(not(feature = "full"))]
        { Ok(Vec::new()) }
        #[cfg(feature = "full")]
        { self.withJournal(|journal|journal.operations_with_status(2, Some(crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN)))?
            .into_iter().map(|operation|self.decodeOperationPayload(operation))
            .filter(|op|op.as_ref().map_or(true, crate::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState)).collect() }
    }

    /// Skipped originals still relay normally, but no longer block file correction as pending work.
    pub fn skippedOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let mut encryption = None;
        self.withJournal(|journal|journal.operations_with_status(2, None))?.into_iter()
            .map(|operation|self.decodeOperationPayloadWithEncryption(operation, &mut encryption)).collect()
    }

    pub(crate) fn skipOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        self.withJournal(|journal| journal.skip(operations))?;
        publishSyncMutation();
        Ok(())
    }

    pub fn visitPendingOperations(&self, domains: &[&str], mut visit: impl FnMut(&SyncOperation)) -> Result<(), SyncOperationStoreError> {
        for header in self.withJournal(|journal| journal.headers(Some(true)))? {
            if domains.is_empty() || domains.contains(&header.domain.as_str()) { visit(&self.original(&header.op_id)?); }
        }
        #[cfg(feature = "full")]
        if domains.is_empty() || domains.contains(&crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN) {
            for operation in self.fileRetryOperations()? { visit(&operation); }
        }
        Ok(())
    }

    pub fn completeOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        let control = beginControlWrite(&self.storageHost, &self.rootPath, operations.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
        self.withJournal(|journal| journal.complete(operations, |content, fingerprint| self.canonicalStoredFingerprint(content, fingerprint)))?;
        if let Some(control) = &control { control.update(|model| model.complete(operations))?; }
        Ok(())
    }

    pub fn receipt(&self) -> Result<SyncReceipt, SyncOperationStoreError> { self.withJournal(|journal| journal.receipt()) }

    fn readJournalWithInventory<K: SyncOperationKnowledge>(&self, clock: &K, query: JournalQuery<'_>, inventory: Option<&mut BTreeSet<String>>) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let (limit, bytes) = (query.limit, query.max_bytes);
        let (page, errors) = readPlannedSyncOperations(self.planJournalWithInventory(clock, query, inventory)?, limit, bytes, Ok)
            .map_err(SyncOperationStoreError::Message)?;
        if !errors.is_empty() { return Err(SyncOperationStoreError::Message(errors.join("; "))); }
        Ok(page)
    }

    /// Resolves routing, compaction and inventory before any page payload is loaded.
    fn planJournalWithInventory<K: SyncOperationKnowledge>(&self, clock: &K, query: JournalQuery<'_>, mut inventory: Option<&mut BTreeSet<String>>) -> Result<Vec<PlannedSyncOperation>, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        if query.limit == 0 && inventory.is_none() { return Ok(Vec::new()); }
        let floors = if query.export_floors {
            (*self.loadCachedJson(&self.sharedState.exportFloors, &self.exportFloorsPath())?).clone()
        } else { BTreeMap::new() };
        let headers = self.withJournal(|journal| journal.headers_since(clock, query.domains, query.projection.predicate(), query.export_floors, &floors))?;
        let delivery = matches!(query.projection, JournalProjection::Delivery);
        let mut selected = Vec::new();
        for record in headers {
            let floor = floors.get(&record.origin_device_id).copied().unwrap_or(0);
            let control = record.domain == NETWORK_CONTROL_SYNC_DOMAIN && record.sequence <= clock.sequenceFor(&networkControlClockKey(&record.origin_device_id));
            if record.sequence <= floor || control { continue; }
            selected.push((record.order()?, record));
        }
        // Filter before choosing a replaceable entity's latest original.
        let mut encryption = None;
        let mut winners = BTreeSet::new();
        let mut winnerIds = BTreeSet::new();
        // Each binding revision needs its own receipt. Send the complete history to the batch
        // owner in delivery mode instead of revealing one earlier revision on each pass.
        let compact = |r: &JournalRecord| r.domain != "preferences" && !(delivery && r.domain == "binding")
            && r.semantics == SyncOperationSemantics::EntityState;
        // SQL supplies ascending source sequences; reverse traversal finds each entity's winner once.
        for (_, record) in selected.iter().rev().filter(|(_, r)| compact(r)) {
            let key = (&record.origin_device_id, &record.domain, &record.entity_type, &record.entity_id);
            if !winners.contains(&key) && query.retain.map(|retain| self.originalWithEncryption(&record.op_id, &mut encryption).map(|op| retain(&op))).transpose()?.unwrap_or(true) {
                winners.insert(key);
                winnerIds.insert(record.op_id.clone());
            }
        }
        selected.retain(|(_, record)| !compact(record) || winnerIds.contains(&record.op_id));
        // Apply the limit after causal ordering. A later sequence can carry an earlier wall clock.
        let bodies = Rc::new(RefCell::new(JournalExportReader { originals: HashMap::new(), large: None, encryption }));
        if query.retain.is_some() {
            selected.sort_by(|a, b| (!journalSqlInitialization(&a.1), &a.0).cmp(&(!journalSqlInitialization(&b.1), &b.0)));
        }
        let mut page = Vec::new();
        let mut full = query.limit == 0;
        for (order, record) in selected {
            if full && inventory.is_none() { break; }
            if query.retain.is_none() {
                if let Some(inventory) = inventory.as_deref_mut() { inventory.insert(record.op_id.clone()); }
                if full { continue; }
            }
            let decoded = if let Some(retain) = query.retain {
                let op = self.originalWithEncryption(&record.op_id, &mut bodies.borrow_mut().encryption)?;
                if !retain(&op) { continue; }
                if let Some(inventory) = inventory.as_deref_mut() { inventory.insert(op.opId.clone()); }
                Some(op)
            } else { None };
            if full { continue; }
            let entry = match decoded {
                Some(op) => PlannedSyncOperation::ready(op),
                None => {
                    let store = self.clone();
                    let bodies = bodies.clone();
                    PlannedSyncOperation { id: record.op_id.clone(), revision: order, sqlInitialization: journalSqlInitialization(&record),
                        read: Box::new(move |ids| bodies.borrow_mut().read(&store, &record.op_id, ids).map(Some)) }
                },
            };
            page.push(entry);
            full = query.retain.is_some() && page.len() == query.limit;
        }
        Ok(page)
    }
}

/// Recognizes the same SQL prerequisites from a journal header as from its original.
fn journalSqlInitialization(record: &JournalRecord) -> bool {
    matches!(record.domain.as_str(), "chat" | "plugin_storage")
        && record.operation == "initialize" && record.entity_type == "initialization"
}

#[cfg(test)]
mod route_file_boundary_tests {
    use super::SyncReceipt;

    #[test]
    fn a_later_receipt_does_not_hide_missing_file_metadata() {
        let required: SyncReceipt = serde_json::from_value(serde_json::json!({"ranges":{"source":[[1,8]]}})).unwrap();
        for (ranges, ready) in [(vec![[1,3],[5,9]],false), (vec![[1,3],[4,9]],true), (vec![[1,9]],true), (vec![[2,9]],false)] {
            let actual: SyncReceipt = serde_json::from_value(serde_json::json!({"ranges":{"source":ranges}})).unwrap();
            assert_eq!(actual.includes(&required), ready);
        }
    }
}
