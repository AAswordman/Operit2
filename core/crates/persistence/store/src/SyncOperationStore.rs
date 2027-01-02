use operit_host_api::AtomicCounter::AtomicU64;
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use tokio::sync::Mutex;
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
pub trait SyncOperationKnowledge: Clone + Send + 'static {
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
    pub read: Box<dyn for<'a> FnOnce(&'a [String]) -> futures_util::future::LocalBoxFuture<'a, Result<Option<SyncOperation>, String>>>,
}

impl PlannedSyncOperation {
    /// Uses the same selection contract for an already available original.
    pub fn ready(operation: SyncOperation) -> Self {
        Self { id: operation.opId.clone(), revision: crate::Transaction::Revision::fromOperation(&operation),
            sqlInitialization: operation.isSqlInitialization(), read: Box::new(move |_| Box::pin(async move { Ok(Some(operation)) })) }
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
pub async fn readPlannedSyncOperations(planned: Vec<PlannedSyncOperation>, limit: usize, maxBytes: usize,
    mut prepare: impl AsyncFnMut(SyncOperation) -> Result<SyncOperation, String>) -> Result<(Vec<SyncOperation>, Vec<String>), String> {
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
                let operation = match (candidate.read)(&ids[index..]).await {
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
            let operation = prepare(operation).await?;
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

type CommitNotice = Box<dyn FnOnce() + Send>;

tokio::task_local! {
    pub(crate) static RESTORING: ();
    static COMMIT_NOTICES: CommitNotices;
}

/// Share one FIFO with Host work that may outlive the requesting future.
#[derive(Clone)]
pub(crate) struct CommitNotices(Arc<NoticeQueue>);

struct NoticeQueue {
    parent: Option<CommitNotices>,
    sender: tokio::sync::mpsc::UnboundedSender<CommitNotice>,
    receiver: tokio::sync::mpsc::UnboundedReceiver<CommitNotice>,
}

impl CommitNotices {
    /// Create before acquiring the owner so its guard is released before notifications.
    pub(crate) fn new() -> Self {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        Self(Arc::new(NoticeQueue { parent: Self::current(), sender, receiver }))
    }

    /// Capture this task's queue without depending on the worker polling it.
    pub(crate) fn current() -> Option<Self> {
        COMMIT_NOTICES.try_with(Clone::clone).ok()
    }

    /// Queue a completed mutation made directly by a reservation holder.
    pub(crate) fn push(&self, notice: impl FnOnce() + Send + 'static) {
        self.0.sender.send(Box::new(notice)).expect("live reservation has a receiver");
    }

    /// Install the queue while polling the owner operation.
    pub(crate) fn scope<T>(&self, work: impl std::future::Future<Output = T>) -> impl std::future::Future<Output = T> {
        COMMIT_NOTICES.scope(self.clone(), work)
    }

}

impl Drop for NoticeQueue {
    /// Forward in order after the owner and every admitted Host operation have released their guards.
    fn drop(&mut self) {
        while let Ok(notice) = self.receiver.try_recv() {
            if let Some(parent) = &self.parent { parent.push(notice); } else { notice(); }
        }
    }
}

/// Capture listeners at commit time and run them after the last enclosing owner releases its locks.
pub(crate) fn afterCommit(notice: impl FnOnce() + Send + 'static) {
    if let Some(queue) = CommitNotices::current() { queue.push(notice); } else { notice(); }
}

/// Publishes that persistent synchronization work is ready for exchange.
#[allow(non_snake_case)]
pub(crate) fn publishSyncMutation() {
    if RESTORING.try_with(|_| ()).is_ok() { return; }
    SYNC_MUTATION_REVISION.fetch_add(1, Ordering::AcqRel);
    if let Some(listeners) = SYNC_MUTATION_LISTENERS.load_full().filter(|values| !values.is_empty()) {
        afterCommit(move || {
            for listener in listeners.values() { listener(); }
        });
    }
}

#[derive(Clone)]
pub struct SyncOperationStore {
    pub(crate) storageHost: Arc<dyn RuntimeStorageHost>,
    rootPath: String,
    pub(crate) sharedState: Arc<SyncOperationStoreSharedState>,
}

type JournalSlot = tokio::sync::OwnedMutexGuard<Option<crate::Transaction::Journal>>;

#[cfg(feature = "sqlite-journal")]
struct LegacyImport {
    received: crate::Transaction::LegacyReceiveState,
    paths: BTreeSet<String>,
    needs_encryption: bool,
}

/// Only contiguous draft and accounting sequences can share a scheduling boundary.
#[cfg(feature = "full")]
#[derive(Clone, Default)]
struct StreamCheckpoints {
    turns: usize,
    tails: BTreeMap<String, (i64, i64)>,
}

#[cfg(feature = "full")]
pub struct StreamTurn(Arc<SyncOperationStoreSharedState>);

#[cfg(feature = "full")]
impl Drop for StreamTurn {
    /// Release unfinished checkpoints on completion, cancellation or task disposal.
    fn drop(&mut self) {
        let previous = self.0.checkpoints.rcu(|state| {
            if state.turns == 1 { return StreamCheckpoints::default(); }
            StreamCheckpoints { turns: state.turns - 1, tails: state.tails.clone() }
        });
        if previous.turns == 1 && !previous.tails.is_empty() { publishSyncMutation(); }
    }
}

#[derive(Default)]
pub(crate) struct SyncOperationStoreSharedState {
    #[cfg(feature = "full")]
    checkpoints: arc_swap::ArcSwap<StreamCheckpoints>,
    #[cfg(feature = "full")]
    pub(crate) bindings: arc_swap::ArcSwapOption<BTreeMap<String, Arc<crate::CoreNodeBindingStore::CoreNodeBindingCommit>>>,
    #[cfg(feature = "full")]
    lastBlobCollection: [arc_swap::ArcSwapOption<i64>; 2],
    #[cfg(feature = "full")]
    chatMaintenance: arc_swap::ArcSwapOption<crate::SqliteStore::ChatMaintenance>,
    pub(crate) preferenceManifests: arc_swap::ArcSwap<BTreeMap<String, ((i64, i64), Option<[u8; 32]>, crate::Transaction::Manifest)>>,
    clock: arc_swap::ArcSwapOption<SyncClock>,
    // A local author holds clockWrite through journal publication and the clock update.
    // Journal initialization owns the legacy generation until its import is committed.
    clockWrite: Arc<Mutex<()>>,
    #[cfg(feature = "full")]
    fileWriters: crate::RuntimeFileSyncStore::FileWriters,
    journal: Arc<Mutex<Option<crate::Transaction::Journal>>>,
    journalOpened: AtomicBool,
    restoreCheckpoint: AtomicBool,
    legacyFiles: Arc<Mutex<()>>,
    entityVersionsReady: AtomicBool,
    exportFloors: arc_swap::ArcSwapOption<BTreeMap<String, i64>>,
    exportWrite: Arc<Mutex<()>>,
    localDeviceId: arc_swap::ArcSwapOption<String>,
    identityWrite: Arc<Mutex<()>>,
    pub(crate) preferenceCommits: Arc<tokio::sync::RwLock<()>>,
    pub(crate) preferenceEncryption: Arc<arc_swap::ArcSwapOption<PreferencesEncryption>>,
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
#[derive(Default)]
struct JournalExportReader {
    originals: HashMap<String, Option<String>>,
    large: Option<crate::Transaction::Journal>,
    encryption: Option<PreferencesEncryption>,
}

impl JournalExportReader {
    /// Loads the selected batch once and decodes only the original requested by the caller.
    fn read(&mut self, store: &SyncOperationStore, id: &str, ids: &[String]) -> Result<SyncOperation, String> {
        if !self.originals.contains_key(id) {
            self.originals = store.openReader().and_then(|mut journal| journal.get_many(ids)).map_err(|e| e.to_string())?;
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
    /// Share mutable path admission with every file store attached to this journal.
    #[cfg(feature = "full")]
    pub(crate) fn fileWriters(&self) -> &crate::RuntimeFileSyncStore::FileWriters {
        &self.sharedState.fileWriters
    }

    pub async fn devices(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        Ok(self.readJournalTask(|journal| journal.headers(None)).await?.into_iter().map(|record| record.origin_device_id)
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
        let (journal, received) = if nodeLocalOnly {
            (Vec::new(), Vec::new())
        } else {
            // Read both sides in a single snapshot so a concurrent completion can never
            // move a command between the two queries and make its revocation disappear.
            self.openReader()?.read_snapshot(|tx| {
                // Hosts can keep SQLite outside the ordinary file namespace. An empty schema
                // means this Core has not authored its first journal entry yet.
                if tx.query("SELECT 1 FROM sqlite_schema WHERE type='table' LIMIT 1", vec![])?.is_empty() {
                    return Ok((Vec::new(), Vec::new()));
                }
                let mut journal = Vec::new();
                let mut received = Vec::new();
                for row in tx.query("SELECT o.original, COALESCE(w.status, 0) FROM originals o
                        LEFT JOIN journal_work w USING(id) WHERE o.domain=?1 AND (w.id IS NULL OR w.status=1) ORDER BY o.id",
                        vec![crate::Transaction::text(NETWORK_CONTROL_SYNC_DOMAIN)])? {
                    let target = if row.valueAt(1)?.asI64()? == 0 { &mut journal } else { &mut received };
                    target.push(serde_json::from_str(&row.valueAt(0)?.asString()?)?);
                }
                Ok((compactSyncOperations(journal), received))
            })?
        };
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
    pub(crate) async fn registerPreferenceOutbox(
        &self,
        path: &str,
        encrypted: bool,
    ) -> Result<(), SyncOperationStoreError> {
        let path = path.to_owned();
        self.writeJournal(move |journal| journal.register_file(&path, encrypted)).await
    }

    /// Publishes only immutable operations whose owning business snapshot has already committed.
    pub async fn publishPreferenceOutboxes(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        let registry = self.preferenceDatasets().await?;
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
            if let Err(error) = store.publishOutbox(self).await {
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
    pub async fn recoverAppendedOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        self.appendOperation(operation).await?;
        self.recordAppliedOperation(operation).await?;
        publishSyncMutation();
        Ok(())
    }

    /// SQL stores initialize this shared author once and follow subsequent rotations.
    pub(crate) fn sqlOrigin(&self) -> String {
        format!("{}:sql", self.sharedState.localDeviceId.load().as_deref().expect("initialized SQL author"))
    }

    /// Returns the stable local device identifier for this sync store.
    pub async fn localDeviceId(&self) -> Result<String, SyncOperationStoreError> {
        if let Some(id) = self.sharedState.localDeviceId.load_full() {
            return Ok((*id).clone());
        }
        let writer = self.sharedState.identityWrite.clone().lock_owned().await;
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.identity.open", move || {
            let _writer = writer;
            let path = store.localDeviceIdPath();
            if let Some(id) = store.sharedState.localDeviceId.load_full() {
                return Ok((*id).clone());
            }
            if let Some(id) = store.readDeviceId(&path)? {
                store.sharedState.localDeviceId.store(Some(Arc::new(id.clone())));
                return Ok(id);
            }
            let now = currentTimeMillis()?;
            // Hosts commonly use the same relative sync root and may initialize
            // within the same millisecond. Their operation origins must be unique.
            let deviceId = format!("core-{now}-{}", uuid::Uuid::new_v4().simple());
            store.storageHost.writeBytesAtomically(&path, deviceId.as_bytes())?;
            store.sharedState.localDeviceId.store(Some(Arc::new(deviceId.clone())));
            Ok(deviceId)
        }).await?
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
    pub async fn replaceLocalDeviceId(&self, deviceId: &str) -> Result<(), SyncOperationStoreError> {
        if deviceId.trim().is_empty() {
            return Err(SyncOperationStoreError::Message("Local device id must not be empty".into()));
        }
        let writer = self.sharedState.identityWrite.clone().lock_owned().await;
        let store = self.clone();
        let id = deviceId.to_owned();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.identity.replace", move || {
            let _writer = writer;
            store.storageHost.writeBytesAtomically(&store.localDeviceIdPath(), id.as_bytes())?;
            store.sharedState.localDeviceId.store(Some(Arc::new(id)));
            Ok(())
        }).await?
    }

    /// Appends an already materialized sync operation to the operation log.
    pub async fn appendOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<(), SyncOperationStoreError> {
        self.appendOperations(std::slice::from_ref(operation)).await
    }

    /// Returns missing operations in the shared deterministic journal order.
    pub async fn operationsSince<K: SyncOperationKnowledge>(
        &self,
        clock: &K,
        domains: &[String],
        limit: usize,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.operationsSinceWithInventory(clock, domains, limit, usize::MAX, None, None).await
    }

    /// Filters before compaction and bounds the combined archived/pending page.
    /// A single oversized first record is retained so the transport can report it.
    pub async fn operationsSinceWithBudget<K: SyncOperationKnowledge>(
        &self,
        clock: &K,
        domains: &[String],
        limit: usize,
        maxBytes: usize,
        retain: impl Fn(&SyncOperation) -> bool,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.operationsSinceWithInventory(clock, domains, limit, maxBytes, None, Some(&retain)).await
    }

    /// Plans the normal bounded export and optionally inventories its compacted missing identities.
    pub async fn operationsSinceWithInventory<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String], limit: usize, maxBytes: usize,
        inventory: Option<&mut BTreeSet<String>>, retain: Option<&dyn Fn(&SyncOperation) -> bool>,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        if domains.is_empty() || domains.iter().any(|domain| domain == "preferences") {
            self.publishPreferenceOutboxes().await?;
        }
        self.readJournalWithInventory(clock, JournalQuery {
            domains, projection: JournalProjection::All, export_floors: true,
            limit, max_bytes: maxBytes, retain,
        }, inventory).await
    }

    /// Supplies journal candidates to the same global selection used by SQL sources.
    pub async fn planOperationsSinceWithInventory<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String], limit: usize, inventory: Option<&mut BTreeSet<String>>,
    ) -> Result<Vec<PlannedSyncOperation>, SyncOperationStoreError> {
        if domains.is_empty() || domains.iter().any(|domain| domain == "preferences") {
            self.publishPreferenceOutboxes().await?;
        }
        #[cfg(feature = "full")]
        if domains.is_empty() || domains.iter().any(|domain| domain == crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN) {
            crate::RuntimeFileSyncStore::RuntimeFileSyncStore::new(self.storageHost.clone(), self.rootPath.clone())
                .reconcileExternalEdits().await.map_err(SyncOperationStoreError::Message)?;
        }
        self.planJournalWithInventory(clock, JournalQuery {
            domains, projection: JournalProjection::Delivery, export_floors: true,
            limit, max_bytes: usize::MAX, retain: None,
        }, inventory).await
    }

    /// Permission replay reads committed authority only. It must not publish
    /// unrelated preference outboxes while checking a pairing or routing a Call.
    /// Preserve the existing control export floors and compaction semantics.
    pub(crate) async fn archivedControlOperations(&self, nodeLocalOnly: bool) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        // A retired endpoint has no archive; inspecting it must not recreate one.
        if nodeLocalOnly && !self.hasTransactionJournal()? { return Ok(Vec::new()); }
        let store = self.clone();
        self.readJournalTask(move |reader| {
            let floors = store.loadCachedJson(&store.sharedState.exportFloors, &store.exportFloorsPath())?;
            let mut operations = Vec::new();
            for header in reader.headers_since(&SyncClock::empty(), &[NETWORK_CONTROL_SYNC_DOMAIN.to_owned()],
                JournalProjection::All.predicate(), true, &floors)? {
                operations.push(reader.get(&header.op_id)?.ok_or_else(|| SyncOperationStoreError::Message(
                    format!("Missing immutable original {}", header.op_id)))?);
            }
            orderForDelivery(compactSyncOperations(operations)).map_err(SyncOperationStoreError::Message)
        }).await
    }

    /// Explicit exhaustive history for provenance consumers; never retained in a cache.
    pub async fn preferenceHistory(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.publishPreferenceOutboxes().await?;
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
        ).await
    }

    /// Loads only cross-dataset declarations and identity decisions, not business history.
    pub async fn preferenceMergeHistory(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.publishPreferenceOutboxes().await?;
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
        ).await
    }

    /// Collects originals only for tests that compare complete archive contents.
    #[cfg(test)]
    pub(crate) async fn archivedPreferenceHistory(
        &self,
        path: &str,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.foldArchivedPreferenceOriginals(path, true, Vec::new(), |history, operation| {
            history.push(operation);
            Ok(())
        }).await
    }

    /// Folds decoded originals in archive order without retaining the owner's history.
    pub(crate) async fn foldArchivedPreferenceOriginals<T: Send + 'static>(
        &self,
        path: &str,
        initializations: bool,
        mut result: T,
        mut fold: impl FnMut(&mut T, SyncOperation) -> Result<(), SyncOperationStoreError> + Send + 'static,
    ) -> Result<T, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        let mut reader = self.journalReader().await?;
        let store = self.clone();
        let path = path.to_owned();
        crate::RuntimeStorageHost::storageFuture(self.storageHost.as_ref(), "sync.preference.archive", async move {
            let routes = crate::PreferenceLayout::routes(store.storageHost.clone()).map_err(SyncOperationStoreError::Message)?;
            let paths = std::iter::once(&path).chain(routes.iter().filter(|(_, target)| *target == &path).map(|(source, _)| source));
            let mut encryption = None;
            for source in paths {
                reader.preference_originals(source, initializations, store.storageHost.as_ref(), |operation| {
                    let operation = store.decodeOperationPayloadWithEncryption(operation, &mut encryption)?;
                    fold(&mut result, operation)
                }).await?;
            }
            Ok(result)
        }).await?
    }

    /// Lists registered owners, including datasets prepared by plugins while their UI is closed.
    pub async fn preferenceDatasets(&self) -> Result<BTreeMap<String, bool>, SyncOperationStoreError> {
        self.readJournalTask(|journal| journal.files()).await
    }

    /// Plans using locations and ordering keys, then opens only the selected page.
    /// All origin guards are acquired in device order. This keeps indexed locations stable
    /// across append/repair and never holds a business dataset lock during export publication.
    async fn readJournal<K: SyncOperationKnowledge>(
        &self,
        clock: &K,
        query: JournalQuery<'_>,
    ) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.readJournalWithInventory(clock, query, None).await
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

    /// Wait for the previous maintenance pass before preparing this receipt.
    #[cfg(feature = "full")]
    pub async fn lockRetention(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.sharedState.retention.lock().await
    }

    /// Serializes receipt and materialization so concurrent peers cannot replay one transaction.
    pub async fn lockApplication(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.sharedState.application.lock().await
    }

    /// Serialize delivery while each owner commits its own durable changes.
    pub async fn applyDeliveryPage<T>(&self, count: usize, apply: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
        let _application = self.lockApplication().await;
        if count < 256 { return apply.await; }
        struct Bulk(Arc<SyncOperationStoreSharedState>);
        impl Drop for Bulk {
            /// Cancellation cannot wait for the writer. Restore its policy before its next use.
            fn drop(&mut self) { self.0.restoreCheckpoint.store(true, Ordering::Release); }
        }
        let state = self.sharedState.clone();
        let guard = self.writeJournal(move |journal| {
            journal.bulk_delivery(true)?;
            Ok(Bulk(state))
        }).await.map_err(|e| e.to_string())?;
        let result = apply.await;
        drop(guard);
        match self.lockJournal().await.map(drop) {
            Ok(()) => result,
            Err(error) => Err(match result {
                Ok(_) => error.to_string(),
                Err(cause) => format!("{cause}; restoring journal checkpoint policy failed: {error}"),
            }),
        }
    }

    /// Reads the local vector clock from storage.
    pub async fn localClock(&self) -> Result<SyncClock, SyncOperationStoreError> {
        self.publishPreferenceOutboxes().await?;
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
    pub async fn synchronizationSummary(&self, sql: Result<SyncClock, String>) -> Result<String, SyncOperationStoreError> {
        Ok(self.synchronizationProbe(sql).await?.0)
    }

    /// Bind draft coalescing to the response lifetime, including pauses for tools.
    #[cfg(feature = "full")]
    pub(crate) fn beginStreamTurn(&self) -> StreamTurn {
        self.sharedState.checkpoints.rcu(|state| StreamCheckpoints { turns: state.turns + 1, tails: state.tails.clone() });
        StreamTurn(self.sharedState.clone())
    }

    /// A sequence gap exposes every intervening ordinary edit immediately.
    #[cfg(feature = "full")]
    pub(crate) fn recordStreamCheckpoint(&self, op: &SyncOperation) {
        self.sharedState.checkpoints.rcu(|state| {
            if state.turns == 0 { return state.clone(); }
            let mut next = (**state).clone();
            let tail = next.tails.entry(op.originDeviceId.clone()).or_default();
            if tail.1 != op.sequence - 1 { tail.0 = op.sequence - 1; }
            tail.1 = op.sequence;
            Arc::new(next)
        });
    }

    /// Coalesce only the scheduling digest. Receipts always use durable ranges.
    #[cfg(feature = "full")]
    pub async fn synchronizationProbe(&self, sql: Result<SyncClock, String>) -> Result<(String, bool), SyncOperationStoreError> {
        let mut clock = self.currentLocalClock()?;
        if let Ok(sql) = &sql {
            for (origin, sequence) in &sql.sequences {
                clock.setSequence(origin.clone(), (*sequence).max(clock.sequenceFor(origin)));
            }
        }
        let deviceId = self.localDeviceId().await?;
        let nodeId = crate::CoreNodeIdentityStore::CoreNodeIdentityStore::new(self.storageHost.clone())
            .initialize().await.map_err(SyncOperationStoreError::Message)?.nodeId;
        clock.retainAuthoredBy(&deviceId, &nodeId);
        let mut streaming = false;
        for (origin, &(before, last)) in &self.sharedState.checkpoints.load().tails {
            if clock.sequenceFor(origin) != last { continue; }
            streaming = true;
            if before == 0 { clock.sequences.remove(origin); }
            else { clock.setSequence(origin, before); }
        }
        let files = crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.rootPath.clone());
        crate::Transaction::digest(&(clock, sql.err(),
            crate::NetworkControlStore::NetworkControlStore::new(self.storageHost.clone())
                .and_then(|store|store.projectionEntryCount()).map_err(SyncOperationStoreError::Message)?,
            crate::DevicePreferencesStore::devicePreferencesMutationRevision(),
            files.subscribedRoots().map_err(SyncOperationStoreError::Message)?,
            files.materializedFilesRevisionFlow().value()))
            .map(|digest| (digest, streaming))
            .map_err(SyncOperationStoreError::Message)
    }

    /// Writes the local vector clock to storage.
    pub async fn writeLocalClock(&self, clock: &SyncClock) -> Result<(), SyncOperationStoreError> {
        let clock = clock.clone();
        let writer = self.sharedState.clockWrite.clone().lock_owned().await;
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.clock.write", move || {
            let _writer = writer;
            store.writeLocalClockValue(&clock)?;
            store.sharedState.clock.store(Some(Arc::new(clock)));
            Ok(())
        }).await?
    }

    /// Writes the local vector clock while its metadata lock is held.
    #[allow(non_snake_case)]
    fn writeLocalClockValue(&self, clock: &SyncClock) -> Result<(), SyncOperationStoreError> {
        self.writeJson(&self.clockPath(), clock)
    }

    /// Marks the current local operations as outside the next Space membership.
    #[allow(non_snake_case)]
    pub async fn markLocalOperationsUnexportable(&self) -> Result<(), SyncOperationStoreError> {
        let deviceId = self.localDeviceId().await?;
        let clock = self.localClock().await?;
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
        let updates = updates.into_iter().map(|(origin, seq)| (origin.to_owned(), seq)).collect::<Vec<_>>();
        let writer = self.sharedState.exportWrite.clone().lock_owned().await;
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.export.floors", move || {
            let _writer = writer;
            let floors = store.loadCachedJson(&store.sharedState.exportFloors, &store.exportFloorsPath())?;
            let mut nextFloors = (*floors).clone();
            for (origin, sequence) in updates {
                if nextFloors.get(&origin).copied().unwrap_or(0) < sequence {
                    nextFloors.insert(origin, sequence);
                }
            }
            if nextFloors == *floors { return Ok(()); }
            store.writeJson(&store.exportFloorsPath(), &nextFloors)?;
            store.sharedState.exportFloors.store(Some(Arc::new(nextFloors)));
            Ok(())
        }).await?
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
    pub(crate) async fn ensureEntityVersions(&self) -> Result<(), SyncOperationStoreError> {
        let ready = &self.sharedState.entityVersionsReady;
        if ready.load(Ordering::Acquire) { return Ok(()); }
        if !self.readJournalTask(|journal| journal.entity_versions_imported()).await? {
            let legacy = self.sharedState.legacyFiles.clone().lock_owned().await;
            let store = self.clone();
            let (versions, damaged) = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.versions.read", move || {
                let _legacy = legacy;
                let path = store.entityVersionsPath();
                let mut versions = BTreeMap::<String, SyncOperationOrder>::new();
                let mut damaged = 0;
                if store.storageHost.exists(&path)? {
                    let mut lines = JournalLines::new(store.storageHost.as_ref(), &path);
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
                Ok::<_, SyncOperationStoreError>((versions, damaged))
            }).await??;
            if self.writeJournal(move |journal| {
                journal.import_entity_versions(&versions, damaged)?;
                journal.entity_versions_cleanup_ready()
            }).await? {
                let legacy = self.sharedState.legacyFiles.clone().lock_owned().await;
                let store = self.clone();
                crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.versions.cleanup", move || {
                    let _legacy = legacy;
                    store.removeLegacyEntityVersions();
                }).await?;
            }
        }
        ready.store(true, Ordering::Release);
        Ok(())
    }

    /// Records bootstrap operations as the current materialized entity versions.
    #[allow(non_snake_case)]
    pub async fn recordBootstrapAppliedOperations(
        &self,
        operations: &[SyncOperation],
    ) -> Result<(), SyncOperationStoreError> {
        if operations.is_empty() {
            return Ok(());
        }
        self.ensureEntityVersions().await?;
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
        self.writeJournal(move |journal| journal.transaction(|tx| {
            for (key, order) in pendingVersions {
                crate::Transaction::Journal::write_entity_version(tx, &key, &order, true)?;
            }
            Ok(())
        })).await
    }

    /// Reports known entity state, including synchronized deletion tombstones.
    pub(crate) async fn hasEntityVersion(&self, domain: &str, entityType: &str, entityId: &str) -> Result<bool, SyncOperationStoreError> {
        self.ensureEntityVersions().await?;
        let key = serde_json::to_string(&(domain, entityType, entityId))?;
        self.readJournalTask(move |journal| Ok(!journal.entity_versions(&[key])?.is_empty())).await
    }

    /// Returns whether an entity operation is newer than the last operation applied locally.
    #[allow(non_snake_case)]
    pub async fn shouldApplyOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<bool, SyncOperationStoreError> {
        Ok(self.shouldApplyOperations(std::slice::from_ref(operation)).await?[0])
    }

    /// Resolves an ordered operation batch against one in-memory entity-version snapshot.
    #[allow(non_snake_case)]
    pub async fn shouldApplyOperations(
        &self,
        operations: &[impl std::borrow::Borrow<SyncOperation>],
    ) -> Result<Vec<bool>, SyncOperationStoreError> {
        if operations.is_empty() { return Ok(Vec::new()); }
        self.ensureEntityVersions().await?;
        let keys = operations.iter().map(|op| syncEntityVersionKey(op.borrow())).collect::<Result<Vec<_>, _>>()?;
        let (mut versions, keys) = self.readJournalTask(move |journal| Ok((journal.entity_versions(&keys)?, keys))).await?;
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
    pub async fn recordAppliedOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<(), SyncOperationStoreError> {
        self.recordAppliedOperations(std::slice::from_ref(operation)).await
    }

    /// Records one applied operation batch with a single entity-version metadata write.
    #[allow(non_snake_case)]
    pub async fn recordAppliedOperations(
        &self,
        operations: &[SyncOperation],
    ) -> Result<(), SyncOperationStoreError> {
        if operations.is_empty() {
            return Ok(());
        }
        let versions = operations.iter().map(|op| Ok((syncEntityVersionKey(op)?, SyncOperationOrder::fromOperation(op))))
            .collect::<Result<Vec<_>, SyncOperationStoreError>>()?;
        self.writeJournal(move |journal| journal.transaction(|tx| {
            for (key, order) in versions {
                crate::Transaction::Journal::write_entity_version(tx, &key, &order, false)?;
            }
            Ok(())
        })).await
    }

    /// Observes received business sequences once without acknowledging owner application.
    /// Control traffic retains its separate clock so missing business predecessors remain visible.
    #[allow(non_snake_case)]
    pub async fn observeOperations<'a>(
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
        self.advanceClock(advances.into_iter().map(|(origin, sequence)| (origin.to_owned(), sequence)).collect()).await
    }

    /// Merge the exact origin maxima after admission so concurrent authors cannot overwrite each other.
    async fn advanceClock(&self, advances: Vec<(String, i64)>) -> Result<(), SyncOperationStoreError> {
        let writer = self.sharedState.clockWrite.clone().lock_owned().await;
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.clock.advance", move || {
            let _writer = writer;
            let mut clock = store.currentLocalClock()?;
            let mut changed = false;
            for (origin, sequence) in advances {
                if sequence > clock.sequenceFor(&origin) {
                    clock.setSequence(origin, sequence);
                    changed = true;
                }
            }
            if changed {
                store.writeLocalClockValue(&clock)?;
                store.sharedState.clock.store(Some(Arc::new(clock)));
            }
            Ok(())
        }).await?
    }

    /// Acknowledges received control operations with one write of their independent clock.
    ///
    /// Control operations are replayed into every peer but must not advance the
    /// origin's business sequence: a later authority command would otherwise
    /// hide an earlier chat or file operation that this device still needs.
    pub async fn observeNetworkControlOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        if operations.iter().any(|operation| operation.domain != NETWORK_CONTROL_SYNC_DOMAIN) {
            return Err(SyncOperationStoreError::Message(format!(
                "network-control acknowledgement requires a {NETWORK_CONTROL_SYNC_DOMAIN} operation"
            )));
        }
        // A replay already covered by the committed vector does not publish a clock.
        if operations.is_empty() || self.sharedState.clock.load().as_ref().is_some_and(|clock| {
            operations.iter().all(|op| clock.sequenceFor(&networkControlClockKey(&op.originDeviceId)) >= op.sequence)
        }) { return Ok(()); }
        self.advanceClock(operations.iter().map(|op| (networkControlClockKey(&op.originDeviceId), op.sequence)).collect()).await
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
    pub(crate) fn decodeOperationPayloadWithEncryption(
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
    pub async fn scanOperationLog(
        &self,
        deviceId: &str,
    ) -> Result<OperationLogScan, SyncOperationStoreError> {
        let mut scan = OperationLogScan {
            deviceId: deviceId.to_string(),
            ..Default::default()
        };
        let path = self.operationsPath(deviceId);
        let _guard = self.sharedState.legacyFiles.lock().await;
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
    pub async fn quarantineOperationLines(
        &self,
        deviceId: &str,
        byteOffsets: &[u64],
    ) -> Result<Vec<QuarantinedOperationLine>, SyncOperationStoreError> {
        let legacy = self.sharedState.legacyFiles.clone().lock_owned().await;
        let store = self.clone();
        let device = deviceId.to_owned();
        let targets = byteOffsets.iter().copied().collect();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.legacy.quarantine", move || {
            store.quarantineLocked(&device, targets, legacy)
        }).await?
    }

    /// Write the quarantine pair under the same legacy generation as the scan.
    fn quarantineLocked(&self, deviceId: &str, targets: BTreeSet<u64>, legacy: tokio::sync::OwnedMutexGuard<()>)
        -> Result<Vec<QuarantinedOperationLine>, SyncOperationStoreError> {
        let path = self.operationsPath(deviceId);
        if !self.storageHost.exists(&path)? { return Ok(Vec::new()); }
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
    /// Opens an independent snapshot of a ledger already initialized by its writer.
    fn openReader(&self) -> Result<crate::Transaction::Journal, SyncOperationStoreError> {
        crate::Transaction::Journal::open_reader(self.storageHost.as_ref(), &self.rootPath)
    }

    /// Open a private WAL reader only after the shared journal has finished its one-time import.
    pub(crate) async fn journalReader(&self) -> Result<crate::Transaction::Journal, SyncOperationStoreError> {
        if !self.sharedState.journalOpened.load(Ordering::Acquire) { drop(self.lockJournal().await?); }
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.journal.reader", move || store.openReader()).await?
    }

    /// Run the complete indexed read on a private WAL connection without borrowing the writer.
    pub(crate) async fn readJournalTask<T: Send + 'static>(
        &self,
        read: impl FnOnce(&mut crate::Transaction::Journal) -> Result<T, SyncOperationStoreError> + Send + 'static,
    ) -> Result<T, SyncOperationStoreError> {
        if !self.sharedState.journalOpened.load(Ordering::Acquire) { drop(self.lockJournal().await?); }
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.journal.read", move || {
            read(&mut store.openReader()?)
        }).await?
    }

    /// Serialize each durable mutation without occupying a worker while the writer is busy.
    #[cfg(test)]
    pub(crate) async fn withJournal<T>(&self, action: impl FnOnce(&mut crate::Transaction::Journal) -> Result<T, SyncOperationStoreError>) -> Result<T, SyncOperationStoreError> {
        let mut journal = self.lockJournal().await?;
        action(&mut journal)
    }

    /// Transfer the writer reservation with the mutation so cancellation cannot release it early.
    pub(crate) async fn writeJournal<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut crate::Transaction::Journal) -> Result<T, SyncOperationStoreError> + Send + 'static,
    ) -> Result<T, SyncOperationStoreError> {
        let mut journal = self.lockJournal().await?;
        let file = crate::PreferencesDataStore::currentFileOwner();
        let owner = self.sharedState.clone();
        let notices = CommitNotices::new();
        notices.scope(crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.journal.write", move || {
            let result = action(&mut journal);
            drop(journal);
            drop(owner);
            drop(file);
            result
        })).await?
    }

    /// Serialize installation with delivery and scans, silencing only this task's local metadata edits.
    #[cfg(feature = "full")]
    pub async fn snapshotInstallation<T>(&self, work: impl std::future::Future<Output = T>) -> T {
        let _retention = self.lockRetention().await;
        let _application = self.lockApplication().await;
        let inventory = crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(
            self.storageHost.clone(), self.rootPath.clone()).reserveInventory().await;
        let _files = self.sharedState.fileWriters.reserve(["runtime"]).await;
        let _preferences = self.sharedState.preferenceCommits.write().await;
        inventory.invalidateScans();
        RESTORING.scope((), async { CommitNotices::new().scope(work).await }).await
    }

    /// Reserve the node sequence and rotate business authors before replacing their journals.
    pub async fn restoreSnapshot(&self, install: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        use crate::NetworkControlStore::{controlWriter, NetworkControlStore};
        let state = &self.sharedState;
        let _control = controlWriter(&self.storageHost).lock_owned().await;
        let _clock = state.clockWrite.lock().await;
        let _export = state.exportWrite.lock().await;
        let mut slot = state.journal.clone().lock_owned().await;
        if self.hasTransactionJournal().map_err(|e| e.to_string())?
            && self.storageHost.exists(operit_util::RuntimeStorageLayout::RUNTIME_LINK_ACCESS_IDENTITY_PATH).map_err(|e| e.to_string())? {
            let identity = crate::CoreNodeIdentityStore::CoreNodeIdentityStore::new(self.storageHost.clone());
            let node = identity.identity()?.nodeId;
            let clock = self.currentLocalClock().map_err(|e| e.to_string())?.sequenceFor(&node);
            if slot.is_none() { slot = self.initializeJournal(slot).await.map_err(|e| e.to_string())?; }
            let mut journal = slot.take().expect("initialized journal");
            state.journalOpened.store(false, Ordering::Release);
            let (sequence, operations) = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.snapshot.reserve", move || {
                // Match live authority, including received revocations awaiting delivery.
                let mut operations = journal.operations_with_status(0, Some(NETWORK_CONTROL_SYNC_DOMAIN))?;
                operations.extend(journal.operations_with_status(1, Some(NETWORK_CONTROL_SYNC_DOMAIN))?);
                Ok::<_, SyncOperationStoreError>((journal.highest(&node)?, operations))
            }).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
            identity.dataStore().setTypedEntry("controlSequence", &sequence.max(clock)).await.map_err(|e| e.to_string())?;
            NetworkControlStore::new(self.storageHost.clone())?.preserveSnapshotAuthority(operations).await?;
        }
        if self.storageHost.exists(&self.localDeviceIdPath()).map_err(|e| e.to_string())? {
            self.replaceLocalDeviceId(&format!("core-{}", uuid::Uuid::new_v4().simple())).await.map_err(|e| e.to_string())?;
        }
        slot.take();
        state.journalOpened.store(false, Ordering::Release);
        let result = install();
        crate::PreferencesDataStore::invalidateRestoredPreferences(&self.storageHost);
        state.preferenceEncryption.store(None);
        state.entityVersionsReady.store(false, Ordering::Release);
        controlModelSlot(&self.storageHost, &self.rootPath).rcu(|model| model.invalidated());
        #[cfg(feature = "full")]
        let reload = state.bindings.swap(None).is_some();
        state.clock.store(None);
        state.exportFloors.store(None);
        state.clock.store(Some(Arc::new(self.readJson(&self.clockPath()).map_err(|e| e.to_string())?)));
        state.exportFloors.store(Some(Arc::new(self.readJson(&self.exportFloorsPath()).map_err(|e| e.to_string())?)));
        #[cfg(feature = "full")]
        if reload {
            let mut slot = self.initializeJournal(slot).await.map_err(|e| e.to_string())?;
            let store = self.clone();
            crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.snapshot.bindings", move || {
                crate::CoreNodeBindingStore::CoreNodeBindingStore::loadBindings(&store, slot.as_mut().expect("journal opened"))
            }).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        }
        result
    }

    /// Admit an atomic SQL owner that also needs durable journal leases.
    pub(crate) async fn lockJournal(&self) -> Result<tokio::sync::OwnedMappedMutexGuard<Option<crate::Transaction::Journal>, crate::Transaction::Journal>, SyncOperationStoreError> {
        let mut state = self.sharedState.journal.clone().lock_owned().await;
        if state.is_none() { state = self.initializeJournal(state).await?; }
        let mut journal = tokio::sync::OwnedMutexGuard::map(state, |slot| slot.as_mut().expect("journal opened"));
        if self.sharedState.restoreCheckpoint.load(Ordering::Acquire) {
            let shared = self.sharedState.clone();
            journal = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.journal.checkpoint", move || {
                journal.bulk_delivery(false)?;
                shared.restoreCheckpoint.store(false, Ordering::Release);
                Ok::<_, SyncOperationStoreError>(journal)
            }).await??;
        }
        Ok(journal)
    }

    /// An endpoint without journal storage cannot publish a business transaction.
    #[cfg(not(feature = "sqlite-journal"))]
    async fn initializeJournal(&self, _state: JournalSlot) -> Result<JournalSlot, SyncOperationStoreError> {
        Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()))
    }

    /// Keep both reservations until the Host finishes import, including after caller cancellation.
    #[cfg(feature = "sqlite-journal")]
    async fn initializeJournal(&self, state: JournalSlot) -> Result<JournalSlot, SyncOperationStoreError> {
        let legacy = self.sharedState.legacyFiles.clone().lock_owned().await;
        let store = self.clone();
        let (mut state, legacy, mut journal, import) = crate::RuntimeStorageHost::storageOperation(
            self.storageHost.as_ref(), "sync.journal.open", move || {
                let mut journal = crate::Transaction::Journal::open(store.storageHost.as_ref(), &store.rootPath)?;
                let import = store.readLegacyJournal(&mut journal);
                Ok::<_, SyncOperationStoreError>((state, legacy, journal, import))
            },
        ).await??;
        let encryption = if matches!(&import, Ok(Some(plan)) if plan.needs_encryption) {
            Some(PreferencesEncryption::load_or_create(self.storageHost.as_ref()).await.map_err(|e| SyncOperationStoreError::Message(e.to_string()))?)
        } else { None };
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.journal.initialize", move || {
            let _legacy = legacy;
            let result = import.and_then(|plan| match plan {
                Some(plan) => store.importLegacyJournal(&mut journal, plan, encryption.as_ref()),
                None => Ok(()),
            });
            if let Err(error) = result {
                // Preserve the legacy recovery protocol and only retire files after a durable marker.
                let clock = store.readJson(&store.clockPath()).unwrap_or_default();
                journal.reset_failed_import(&clock)?;
                operit_util::AppLogger::AppLogger::w("TransactionSync", &format!(
                    "sync_legacy.reset root={} reason={error}; rebuilding baselines from business data",
                    store.rootPath,
                ));
            }
            journal.reclaim_sql_copies()?;
            #[cfg(feature = "full")]
            journal.retire_nonportable_files()?;
            // Retry interrupted post-commit deletion without re-reading the old index.
            store.cleanLegacyEntityVersions(&mut journal);
            // Also clean leftovers from earlier migrations, without importing them again.
            if let Err(error) = store.cleanLegacyJournal() {
                operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_legacy.cleanup: {error}"));
            }
            #[cfg(feature = "full")]
            if let Err(error) = journal.migrate_file_index(store.storageHost.as_ref()).and_then(|_| {
                journal.collect_blobs(store.storageHost.as_ref(), &store.rootPath, currentTimeMillis()?, None)
            }) {
                operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_files.upgrade: {error}"));
            }
            *state = Some(journal);
            store.sharedState.journalOpened.store(true, Ordering::Release);
            Ok(state)
        }).await?
    }

    /// Cleanup is independent of journal availability and can be retried on the next open.
    fn cleanLegacyEntityVersions(&self, journal: &mut crate::Transaction::Journal) {
        match journal.entity_versions_cleanup_ready() {
            Ok(true) => self.removeLegacyEntityVersions(),
            Ok(false) => (),
            Err(error) => operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("entity_versions.cleanup: {error}")),
        }
    }

    /// Deletes only the generation for which the journal has recorded a completed import.
    fn removeLegacyEntityVersions(&self) {
        let path = self.entityVersionsPath();
        if let Err(error) = self.storageHost.exists(&path).and_then(|exists| {
            if exists { self.storageHost.delete(&path, false)?; }
            Ok(())
        }) {
            operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("entity_versions.cleanup: {error}"));
        }
    }

    /// Private legacy files are removed only after the SQL import marker is committed.
    fn cleanLegacyJournal(&self) -> Result<(), SyncOperationStoreError> {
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

    /// Avoid repeating full SQL inventory scans on frequent clock requests.
    #[cfg(feature = "full")]
    pub fn fullBlobSweepDue(&self, now: i64) -> bool {
        self.sharedState.lastBlobCollection[1].load_full().is_none_or(|at| now.saturating_sub(*at) >= 10 * 60_000)
    }

    /// Collection is amortized across writers; a failed deletion remains queued for retry.
    #[cfg(feature = "full")]
    pub async fn collectBlobs(&self, sql_paths: Option<&[String]>) {
        let Ok(now) = currentTimeMillis() else { return; };
        let last = &self.sharedState.lastBlobCollection[usize::from(sql_paths.is_some())];
        let due = |at: &Option<Arc<i64>>| at.as_deref().is_none_or(|at| now.saturating_sub(*at) >= 60_000);
        let stamp = Some(Arc::new(now));
        let previous = last.rcu(|at| if due(at) { stamp.clone() } else { at.clone() });
        if !due(&previous) { return; }
        let store = self.clone();
        let paths = sql_paths.map(<[String]>::to_vec);
        if let Err(error) = self.writeJournal(move |journal| {
            journal.migrate_file_index(store.storageHost.as_ref())?;
            journal.collect_blobs(store.storageHost.as_ref(), &store.rootPath, now, paths.as_deref())
        }).await {
            last.compare_and_swap(&stamp, None);
            operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_files.cleanup: {error}"));
        }
        // Only the background scanner may rebuild a legacy chat file, never a sync manifest request.
        if sql_paths.is_none() {
            let chat = self.sharedState.chatMaintenance.load_full();
            if let Some(chat) = chat {
                if let Err(error) = chat.reclaim().await {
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

    pub(crate) async fn retirementOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        let store = self.clone();
        self.readJournalTask(move |reader| {
            let mut encryption = None;
            reader.headers(None)?.into_iter().map(|header| {
                let stored = reader.get(&header.op_id)?.ok_or_else(|| SyncOperationStoreError::Message(format!("Missing immutable original {}", header.op_id)))?;
                store.decodeOperationPayloadWithEncryption(stored, &mut encryption)
            }).collect()
        }).await
    }

    pub(crate) async fn retireTransactionJournal(&self) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        self.writeJournal(move |journal| journal.transaction(|tx| {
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
        })).await
    }

    /// Decode pending records before requesting a key, without releasing the legacy generation.
    #[cfg(feature = "sqlite-journal")]
    fn readLegacyJournal(&self, journal: &mut crate::Transaction::Journal) -> Result<Option<LegacyImport>, SyncOperationStoreError> {
        use crate::Transaction::LegacyReceiveState;
        if journal.imported()? { return Ok(None); }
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
        // Keep only the serialized ledger across asynchronous key acquisition.
        let mut needs_encryption = false;
        for (id, raw) in &received.pending {
            if encryptedPreferenceSyncOperation(&self.legacyPending(id, raw)?) {
                needs_encryption = true;
                break;
            }
        }
        Ok(Some(LegacyImport { received, paths, needs_encryption }))
    }

    /// Resolve and validate one legacy pending record while the legacy files are reserved.
    #[cfg(feature = "sqlite-journal")]
    fn legacyPending(&self, id: &str, raw: &serde_json::value::RawValue) -> Result<SyncOperation, SyncOperationStoreError> {
        use sha2::{Digest, Sha256};
        let mut pending: Value = serde_json::from_str(raw.get())?;
        let original = if let Some(record) = pending.get_mut("record") {
            let record = serde_json::from_value(record.take())?;
            let key = pending.get("revision").and_then(Value::as_str)
                .map(|revision| format!("{id}:{revision}")).unwrap_or_else(|| id.to_owned());
            let path = format!("{}/pending/{:x}.json", self.rootPath, Sha256::digest(key.as_bytes()));
            self.readRecordAt(&path, &record)?
        } else { self.decodeOperationPayload(serde_json::from_value(pending)?)? };
        if original.opId != id { return Err(SyncOperationStoreError::Message("Invalid legacy pending identity".into())); }
        Ok(original)
    }

    /// Import original identities and receipts under one atomic marker.
    #[cfg(feature = "sqlite-journal")]
    fn importLegacyJournal(&self, journal: &mut crate::Transaction::Journal, plan: LegacyImport,
        encryption: Option<&PreferencesEncryption>) -> Result<(), SyncOperationStoreError> {
        use crate::Transaction::{Journal, text};
        let LegacyImport { received, paths, .. } = plan;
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
            for (id, raw) in received.pending {
                let original = self.legacyPending(&id, &raw)?;
                let stored = self.encodeOperationPayloadWithEncryption(&original, encryption)?;
                Journal::put(tx, &original, &stored, true, |content, fingerprint| self.canonicalStoredFingerprint(content, fingerprint))?;
                tx.execute("INSERT OR REPLACE INTO journal_work SELECT id,1 FROM originals WHERE id=?1", vec![text(&id)])?;
                tx.execute("DELETE FROM preference_unapplied WHERE id=?1", vec![text(&id)])?;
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
        let stored = self.openReader()?.get(id)?
            .ok_or_else(|| SyncOperationStoreError::Message(format!("Missing immutable original {id}")))?;
        self.decodeOperationPayloadWithEncryption(stored, encryption)
    }

    /// Verify references before creating a key and prepare immutable bytes before writer admission.
    async fn prepareOriginals(&self, originals: Vec<SyncOperation>, pending: bool) -> Result<
        impl FnOnce(&mut crate::Transaction::Journal) -> Result<Vec<SyncOperation>, SyncOperationStoreError> + Send + 'static,
        SyncOperationStoreError,
    > {
        use crate::Transaction::Journal;
        let store = self.clone();
        let originals = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.verify", move || {
            for operation in &originals {
                crate::SyncBlobIo::verify_transaction(store.storageHost.as_ref(), &store.rootPath, operation)
                    .map_err(SyncOperationStoreError::Message)?;
            }
            Ok::<_, SyncOperationStoreError>(originals)
        }).await??;
        let encryption = if originals.iter().any(encryptedPreferenceSyncOperation) {
            Some(PreferencesEncryption::load_or_create(self.storageHost.as_ref()).await.map_err(|error| SyncOperationStoreError::Message(error.to_string()))?)
        } else { None };
        let store = self.clone();
        let (originals, entries) = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.encode", move || {
            let mut entries = Vec::with_capacity(originals.len());
            for op in &originals {
                let stored = store.encodeOperationPayloadWithEncryption(op, encryption.as_ref())?;
                entries.push(Journal::prepare(op, &stored)?);
            }
            Ok::<_, SyncOperationStoreError>((originals, entries))
        }).await??;
        let store = self.clone();
        Ok(move |journal: &mut Journal| {
            journal.transaction(|tx| {
                let verify = |content: &str, fingerprint: &str| store.canonicalStoredFingerprint(content, fingerprint);
                let prepared = originals.iter().zip(entries);
                if pending { return Journal::put_received(tx, prepared.collect(), verify); }
                for (op, entry) in prepared { Journal::put_prepared(tx, op, entry, false, verify)?; }
                Ok(())
            })?;
            Ok(originals)
        })
    }

    /// Publish the replacement, coverage and retired originals in one durable journal decision.
    #[cfg(feature = "sqlite-journal")]
    pub(crate) async fn seal_preference_history(&self, operation: SyncOperation, paths: Vec<String>,
        covered: BTreeSet<String>) -> Result<(), SyncOperationStoreError> {
        use crate::Transaction::Journal;
        use operit_host_api::SqliteValue::Text;
        let encryption = if encryptedPreferenceSyncOperation(&operation) {
            Some(PreferencesEncryption::load_or_create(self.storageHost.as_ref()).await.map_err(|error| SyncOperationStoreError::Message(error.to_string()))?)
        } else { None };
        let store = self.clone();
        let (operation, entry, covered, required) = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.preference.encode", move || {
            let entry = Journal::prepare(&operation, store.encodeOperationPayloadWithEncryption(&operation, encryption.as_ref())?.as_ref())?;
            let mut required = SyncReceipt::default();
            for id in &covered { crate::Transaction::compaction::observe_id(&mut required, id); }
            Ok::<_, SyncOperationStoreError>((operation, entry, covered, serde_json::to_string(&required)?))
        }).await??;
        let store = self.clone();
        self.writeJournal(move |j| {
            j.transaction(|tx| {
            Journal::put_prepared(tx, &operation, entry, false, |body, fp| store.canonicalStoredFingerprint(body, fp))?;
            if tx.query("SELECT 1 FROM applied_originals WHERE id=?1", vec![Text(operation.opId.clone())])?.is_empty() {
                return Err(SyncOperationStoreError::Message("Retention initialization was not published".into()));
            }
            tx.execute("INSERT OR IGNORE INTO preference_coverage(path,id) VALUES(?1,?2)",
                vec![Text(operation.entityId.clone()), Text(operation.opId.clone())])?;
            tx.execute("INSERT OR REPLACE INTO preference_retention(id,required) VALUES(?1,?2)",
                vec![Text(operation.opId), Text(required)])?;
            Journal::retire_covered(tx, &paths, &covered)
            })?;
            publishSyncMutation();
            Ok(())
        }).await
    }

    pub async fn appendLocalOperation(&self, originDeviceId: &str, operation: NewSyncOperation) -> Result<SyncOperation, SyncOperationStoreError> {
        let control = operation.domain == NETWORK_CONTROL_SYNC_DOMAIN;
        self.commitLocalOperation(originDeviceId, control, || Ok((operation, ())), |_, ()| {}).await
    }

    /// Derive a local change from the last committed projection and publish it in journal order.
    /// Neither callback may perform I/O or reenter the store.
    pub(crate) async fn commitLocalOperation<T: Send + 'static>(
        &self, originDeviceId: &str, isControl: bool,
        prepare: impl FnOnce() -> Result<(NewSyncOperation, T), String>,
        publish: impl FnOnce(&SyncOperation, T) + Send + 'static,
    ) -> Result<SyncOperation, SyncOperationStoreError> {
        let commit = self.prepareLocalCommit(originDeviceId, isControl, prepare).await?;
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.local.commit", move || {
            let (operation, ()) = commit(publish)?;
            publishSyncMutation();
            Ok(operation)
        }).await?
    }

    /// Reserve the next sequence before entering a synchronous owner transaction. Dropping
    /// the reservation leaves the clock, original and routing snapshot untouched.
    pub(crate) async fn prepareLocalCommit<T: Send + 'static, R, F: FnOnce(&SyncOperation, T) -> R>(
        &self, originDeviceId: &str, isControl: bool,
        prepare: impl FnOnce() -> Result<(NewSyncOperation, T), String>,
    ) -> Result<impl FnOnce(F) -> Result<(SyncOperation, R), SyncOperationStoreError> + Send + 'static, SyncOperationStoreError> {
        let control = beginControlWrite(&self.storageHost, &self.rootPath, isControl)?;
        let cached = self.sharedState.clockWrite.clone().lock_owned().await;
        let mut journal = self.lockJournal().await?;
        let (operation, context) = prepare().map_err(SyncOperationStoreError::Message)?;
        let origin = originDeviceId.to_owned();
        let store = self.clone();
        let (mut journal, mut clock, op) = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.local.reserve", move || {
            let clock = store.currentLocalClock()?;
            let originDeviceId = origin.as_str();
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
            Ok::<_, SyncOperationStoreError>((journal, clock, op))
        }).await??;
        let encryption = if encryptedPreferenceSyncOperation(&op) {
            Some(PreferencesEncryption::load_or_create(self.storageHost.as_ref()).await.map_err(|e| SyncOperationStoreError::Message(e.to_string()))?)
        } else { None };
        let store = self.clone();
        Ok(move |publish: F| {
            let stored = store.encodeOperationPayloadWithEncryption(&op, encryption.as_ref())?;
            journal.transaction(|tx| {
                crate::Transaction::Journal::put(tx, &op, &stored, false, |content, fingerprint| store.canonicalStoredFingerprint(content, fingerprint))?;
                #[cfg(feature = "full")]
                crate::Transaction::Journal::publish_file(tx, &op)?;
                crate::Transaction::Journal::write_entity_version(tx, &syncEntityVersionKey(&op)?,
                    &SyncOperationOrder::fromOperation(&op), false)
            })?;
            let value = publish(&op, context);
            drop(journal);
            if let Some(control) = &control { control.update(|model| model.append_journal([&op]))?; }
            clock.setSequence(&op.originDeviceId, op.sequence);
            store.writeLocalClockValue(&clock)?;
            #[cfg(feature = "full")]
            if crate::repository::UsageStatisticsStore::isUsageRequest(&op) { store.recordStreamCheckpoint(&op); }
            store.sharedState.clock.store(Some(Arc::new(clock)));
            drop(cached);
            Ok((op, value))
        })
    }

    pub async fn appendOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        self.writeOperations(operations, true).await
    }

    /// Defers notification until the binding owner publishes the corresponding snapshot.
    pub(crate) async fn commitOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        self.writeOperations(operations, false).await
    }

    /// Notify from the accepted write, unless the caller owns a subsequent projection.
    async fn writeOperations(&self, operations: &[SyncOperation], notify: bool) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        if operations.is_empty() { return Ok(()); }
        let control = beginControlWrite(&self.storageHost, &self.rootPath, operations.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
        let publish = self.prepareOriginals(operations.to_vec(), false).await?;
        let cached = self.sharedState.clockWrite.clone().lock_owned().await;
        let store = self.clone();
        self.writeJournal(move |journal| {
            let _clock = cached;
            let mut clock = store.currentLocalClock()?;
            let originals = publish(journal)?;
            if let Some(control) = &control { control.update(|model| model.append_journal(&originals))?; }
            let mut changed = false;
            for op in originals {
                if op.sequence > clock.sequenceFor(&op.originDeviceId) {
                    clock.setSequence(&op.originDeviceId, op.sequence);
                    #[cfg(feature = "full")]
                    if op.domain == "preferences" && op.payload["storagePath"] == operit_util::RuntimeStorageLayout::API_PREFERENCES_PATH
                        && (op.operation == "increment" || (op.operation == "transaction" && op.payload["entries"].as_array()
                            .is_some_and(|entries| !entries.is_empty() && entries.iter().all(|entry| entry["operation"] == "increment")))) {
                        store.recordStreamCheckpoint(&op);
                    }
                    changed = true;
                }
            }
            if changed { store.writeLocalClockValue(&clock)?; }
            store.sharedState.clock.store(Some(Arc::new(clock)));
            if notify { publishSyncMutation(); }
            Ok(())
        }).await
    }

    pub async fn appendUnobservedOperation(&self, operation: &SyncOperation) -> Result<(), SyncOperationStoreError> {
        self.appendUnobservedOperations(std::slice::from_ref(operation)).await
    }

    pub async fn appendUnobservedOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        if operations.is_empty() { return Ok(()); }
        let control = beginControlWrite(&self.storageHost, &self.rootPath, operations.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
        let publish = self.prepareOriginals(operations.to_vec(), false).await?;
        self.writeJournal(move |journal| {
            let originals = publish(journal)?;
            if let Some(control) = &control { control.update(|model| model.append_journal(&originals))?; }
            publishSyncMutation();
            Ok(())
        }).await
    }

    /// Copy only when an independent caller retains its originals for later projection.
    pub async fn receiveOperations(&self, operations: &[SyncOperation]) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.receiveOwnedOperations(operations.to_vec()).await
    }

    /// Validate duplicate identities across all domains before publishing any original from this page.
    pub async fn receiveOwnedOperations(&self, operations: Vec<SyncOperation>) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let (operations, mut sql) = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.receive.validate", move || {
            let mut incoming = BTreeMap::new();
            for operation in &operations {
                operation.validateIdentity()?;
                if let Some(previous) = incoming.insert(operation.opId.as_str(), operation) {
                    verifySyncOperation(previous, operation)?;
                }
            }
            let mut sql = BTreeMap::new();
            let mut journalled = Vec::new();
            for op in operations {
                if op.isSqlOwned() { sql.insert(op.opId.clone(), op); } else { journalled.push(op); }
            }
            Ok::<_, SyncOperationStoreError>((journalled, sql))
        }).await??;
        let (ids, originals) = if !operations.is_empty() {
            let control = beginControlWrite(&self.storageHost, &self.rootPath, operations.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
            let publish = self.prepareOriginals(operations, true).await?;
            self.writeJournal(move |journal| {
                let originals = publish(journal)?;
                let ids = journal.pending_ids()?;
                if let Some(control) = control {
                    let pending = ids.iter().collect::<BTreeSet<_>>();
                    control.update(|model| model.receive(originals.iter().filter(|op| pending.contains(&op.opId))))?;
                }
                publishSyncMutation();
                Ok((ids, originals))
            }).await?
        } else { (self.pendingOperationIds().await?, Vec::new()) };
        // Reuse the owned inputs from verification. SQL owners maintain their own receipts.
        let mut received = originals.into_iter().map(|op| (op.opId.clone(), op)).collect::<BTreeMap<_, _>>();
        let missing: Vec<_> = ids.iter().filter(|id| !received.contains_key(*id)).cloned().collect();
        if !missing.is_empty() {
            let store = self.clone();
            let retained = self.readJournalTask(move |journal| {
                let mut encryption = None;
                missing.into_iter().map(|id| {
                    let stored = journal.get(&id)?.ok_or_else(|| SyncOperationStoreError::Message(format!("Missing immutable original {id}")))?;
                    Ok((id, store.decodeOperationPayloadWithEncryption(stored, &mut encryption)?))
                }).collect::<Result<Vec<_>, SyncOperationStoreError>>()
            }).await?;
            received.extend(retained);
        }
        let mut pending = Vec::with_capacity(ids.len());
        for id in ids {
            let original = received.remove(&id).expect("pending original was loaded");
            if let Some(operation) = sql.remove(id.as_str()) {
                verifySyncOperation(&original, &operation)?;
                pending.push(operation);
            } else { pending.push(original); }
        }
        pending.extend(self.fileRetryOperations().await?);
        pending.extend(sql.into_values());
        Ok(pending)
    }

    /// The caller supplies a committed coverage proof for these exact originals.
    pub(crate) async fn retireCoveredOperations<'a>(&self, operations: impl IntoIterator<Item = &'a SyncOperation>) -> Result<(), SyncOperationStoreError> {
        let ids = operations.into_iter().map(|operation| operation.opId.clone()).collect::<Vec<_>>();
        self.writeJournal(move |journal| journal.transaction(|tx| crate::Transaction::Journal::retire_ids(tx, ids))).await
    }

    pub async fn pendingOperationIds(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        self.readJournalTask(|journal| journal.pending_ids()).await
    }

    pub async fn pendingOperationCount(&self) -> Result<usize, SyncOperationStoreError> { Ok(self.pendingOperationIds().await?.len()) }

    /// Retains receipts and identity checks while dropping synchronization work outside declared ownership.
    pub async fn ignoreFileOperations(&self, domain: &str, path: &str) -> Result<(), SyncOperationStoreError> {
        let routes = crate::PreferenceLayout::routes(self.storageHost.clone()).map_err(SyncOperationStoreError::Message)?;
        let target = path.to_owned();
        let domain_name = domain.to_owned();
        self.writeJournal(move |journal| journal.transaction(|tx| {
            let (path, domain) = (target.as_str(), domain_name.as_str());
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
        })).await?;
        operit_util::AppLogger::AppLogger::i("TransactionSync", &format!("sync_file.ignored domain={domain} path={path} reason=excluded"));
        Ok(())
    }

    /// Discovers committed and pending preference owners without decoding transaction payloads.
    pub async fn preferenceOwnerPaths(&self) -> Result<Vec<String>, SyncOperationStoreError> {
        self.readJournalTask(|journal| journal.owner_paths()).await
    }

    /// Release the private reader after decoding the selected status partition with one key.
    async fn operationsWithStatus(&self, status: i64, domain: Option<&'static str>) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let store = self.clone();
        self.readJournalTask(move |journal| {
            let mut encryption = None;
            journal.operations_with_status(status, domain)?.into_iter()
                .map(|op| store.decodeOperationPayloadWithEncryption(op, &mut encryption)).collect()
        }).await
    }

    /// Decodes pending originals from one indexed SQL read.
    pub async fn pendingOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.operationsWithStatus(1, None).await
    }

    /// Complete file replacements can retry directly; structured deltas still require correction.
    pub async fn applicationOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let mut operations = self.pendingOperations().await?;
        operations.extend(self.fileRetryOperations().await?);
        Ok(operations)
    }

    /// Queries only failed ordinary files, without decoding unrelated skipped owner payloads.
    async fn fileRetryOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        #[cfg(not(feature = "full"))]
        { Ok(Vec::new()) }
        #[cfg(feature = "full")]
        { Ok(self.operationsWithStatus(2, Some(crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN)).await?
            .into_iter().filter(crate::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState).collect()) }
    }

    /// Skipped originals still relay normally, but no longer block file correction as pending work.
    pub async fn skippedOperations(&self) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        self.operationsWithStatus(2, None).await
    }

    pub(crate) async fn skipOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        let ids = operations.iter().map(|op| op.opId.clone()).collect();
        self.writeJournal(move |journal| {
            journal.skip(ids)?;
            publishSyncMutation();
            Ok(())
        }).await?;
        Ok(())
    }

    pub async fn visitPendingOperations(&self, domains: &[&str], mut visit: impl FnMut(&SyncOperation)) -> Result<(), SyncOperationStoreError> {
        for header in self.readJournalTask(|journal| journal.headers(Some(true))).await? {
            if domains.is_empty() || domains.contains(&header.domain.as_str()) {
                let store = self.clone();
                let operation = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.pending.read", move || store.original(&header.op_id)).await??;
                visit(&operation);
            }
        }
        #[cfg(feature = "full")]
        if domains.is_empty() || domains.contains(&crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN) {
            for operation in self.fileRetryOperations().await? { visit(&operation); }
        }
        Ok(())
    }

    /// Complete delivery only after the writer can commit its identity checks and receipt together.
    pub async fn completeOperations(&self, operations: &[SyncOperation]) -> Result<(), SyncOperationStoreError> {
        self.completeOwnedOperations(operations.to_vec()).await.map(drop)
    }

    /// Return the same page to its owner after exact verification and journal completion.
    pub(crate) async fn completeOwnedOperations(&self, owned: Vec<SyncOperation>) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let control = beginControlWrite(&self.storageHost, &self.rootPath, owned.iter().any(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN))?;
        let (operations, fingerprints) = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "sync.complete.digest", move || {
            let fingerprints = owned.iter().map(|op| crate::Transaction::operation_digest(op).map_err(SyncOperationStoreError::Message))
                .collect::<Result<Vec<_>, _>>()?;
            Ok::<_, SyncOperationStoreError>((owned, fingerprints))
        }).await??;
        let store = self.clone();
        self.writeJournal(move |journal| {
            journal.complete(&operations, &fingerprints, |content, fingerprint| store.canonicalStoredFingerprint(content, fingerprint))?;
            if let Some(control) = &control { control.update(|model| model.complete(&operations))?; }
            Ok(operations)
        }).await
    }

    pub async fn receipt(&self) -> Result<SyncReceipt, SyncOperationStoreError> { self.readJournalTask(|journal| journal.receipt()).await }

    async fn readJournalWithInventory<K: SyncOperationKnowledge>(&self, clock: &K, query: JournalQuery<'_>, inventory: Option<&mut BTreeSet<String>>) -> Result<Vec<SyncOperation>, SyncOperationStoreError> {
        let (limit, bytes) = (query.limit, query.max_bytes);
        let (page, errors) = readPlannedSyncOperations(self.planJournalWithInventory(clock, query, inventory).await?, limit, bytes, async |op| Ok(op)).await
            .map_err(SyncOperationStoreError::Message)?;
        if !errors.is_empty() { return Err(SyncOperationStoreError::Message(errors.join("; "))); }
        Ok(page)
    }

    /// Resolves routing, compaction and inventory before any page payload is loaded.
    async fn planJournalWithInventory<K: SyncOperationKnowledge>(&self, clock: &K, query: JournalQuery<'_>, mut inventory: Option<&mut BTreeSet<String>>) -> Result<Vec<PlannedSyncOperation>, SyncOperationStoreError> {
        if !cfg!(feature = "sqlite-journal") {
            return Err(SyncOperationStoreError::Message("SQLite transaction journals require the sqlite-journal feature".into()));
        }
        if query.limit == 0 && inventory.is_none() { return Ok(Vec::new()); }
        let floors = if query.export_floors {
            (*self.loadCachedJson(&self.sharedState.exportFloors, &self.exportFloorsPath())?).clone()
        } else { BTreeMap::new() };
        let known = clock.clone();
        let domains = query.domains.to_vec();
        let predicate = query.projection.predicate();
        let export = query.export_floors;
        let (headers, floors) = self.readJournalTask(move |journal| {
            let headers = journal.headers_since(&known, &domains, predicate, export, &floors)?;
            Ok((headers, floors))
        }).await?;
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
                        read: Box::new(move |ids| Box::pin(async move {
                            let mut reader = bodies.take();
                            let batch = if reader.originals.contains_key(&record.op_id) { Vec::new() } else { ids.to_vec() };
                            let host = store.storageHost.clone();
                            let (reader, result) = crate::RuntimeStorageHost::storageOperation(host.as_ref(), "sync.journal.original", move || {
                                let result = reader.read(&store, &record.op_id, &batch);
                                (reader, result)
                            }).await.map_err(|e| e.to_string())?;
                            bodies.replace(reader);
                            result.map(Some)
                        })) }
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
