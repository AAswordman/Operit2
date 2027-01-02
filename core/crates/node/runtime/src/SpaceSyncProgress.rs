use operit_host_api::TimeUtils::currentTimeMillis;
use operit_store::PreferencesDataStore::StateFlow;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpaceSyncStatus {
    Syncing,
    Waiting,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpaceSyncStage {
    Checking,
    Receipts,
    Inventory,
    FileList,
    ChatHistory,
    PreparingBaseline,
    BaselineFiles,
    Installing,
    Records,
    Files,
    Verifying,
    Preferences,
}

/// Local execution progress, independent of membership and replication receipts.
/// `exchangedRecords` counts confirmed exchanges, not materialized chat messages;
/// `completedRecords` counts unique applied operations against the export inventory;
/// `transferredBytes` includes retransmissions. File bytes describe the current transfer group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceSyncProgress {
    pub spaceId: String,
    pub peerNodeId: String,
    pub startedAt: i64,
    pub updatedAt: i64,
    pub status: SpaceSyncStatus,
    pub stage: SpaceSyncStage,
    /// Successful probes in this session, independent of the currently running phase.
    pub completedChecks: Vec<SpaceSyncStage>,
    /// Unique bytes confirmed at the destination, excluding the active batch.
    pub verifiedFileBytes: i64,
    /// Counts content-addressed objects, including separately stored chat blocks.
    pub verifiedFileCount: u64,
    pub batchFileCount: u64,
    /// Prefix bytes reported by the receiver for this batch only.
    pub batchReusedBytes: i64,
    /// Recent uncompressed payload rate, excluding resumed prefixes.
    pub bytesPerSecond: i64,
    pub exchangedRecords: u64,
    pub completedRecords: u64,
    pub totalRecords: Option<u64>,
    pub pendingRecords: u64,
    pub transferredBytes: i64,
    pub fileBytes: i64,
    pub fileSize: i64,
    pub retryAt: Option<i64>,
    pub error: Option<String>,
    /// Structured details from the failing Link call; never infer versions from prose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errorDetails: Option<serde_json::Value>,
}

/// A synchronization reported by a different device in the same Space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceSyncObservation {
    pub deviceId: String,
    pub progress: SpaceSyncProgress,
    pub hasError: bool,
}

const LARGE_SYNC_DELAY_MS: i64 = 3_000;
const LARGE_SYNC_RECORDS: u64 = 256;
const LARGE_SYNC_BYTES: i64 = 1024 * 1024;

impl SpaceSyncProgress {
    fn hasSubstantialWork(&self) -> bool {
        self.exchangedRecords >= LARGE_SYNC_RECORDS
            || self.totalRecords.is_some_and(|total| total >= LARGE_SYNC_RECORDS)
            || self.transferredBytes >= LARGE_SYNC_BYTES
            || self.fileSize >= LARGE_SYNC_BYTES
    }
}

#[derive(Clone, PartialEq)]
struct SyncProgressSession {
    progress: SpaceSyncProgress,
    visible: bool,
    /// Traffic counter at the start of the current transfer group.
    trafficStart: i64,
    sampleAt: i64,
    sampleBytes: i64,
    batch: Arc<BTreeMap<(String, bool), i64>>,
    verified: Arc<BTreeMap<(String, bool), i64>>,
    awaitingOffsets: bool,
    workIds: Arc<BTreeSet<String>>,
    pendingBySide: BTreeMap<String, BTreeSet<String>>,
    errorsBySide: BTreeMap<String, Vec<String>>,
}

pub(crate) struct SyncProgressTracker {
    sessions: StateFlow<Vec<SyncProgressSession>>,
}

impl Default for SyncProgressTracker {
    fn default() -> Self {
        Self {
            sessions: StateFlow::new(Vec::new()),
        }
    }
}

impl SyncProgressTracker {
    /// Never expose an older completed session instead of the current hidden pass.
    pub(crate) fn peer(&self, peer: &str) -> Option<SpaceSyncProgress> {
        self.sessions.value().into_iter().rev().find(|s|s.progress.peerNodeId == peer)
            .filter(|s|s.visible).map(|s|s.progress)
    }

    /// Hidden sessions never cross the proxy or rebuild the UI.
    pub(crate) fn flow(&self) -> StateFlow<Vec<SpaceSyncProgress>> {
        self.sessions.map(|sessions| {
            sessions
                .into_iter()
                .filter(|session| session.visible)
                .map(|session| session.progress)
                .collect()
        })
    }

    /// Exposes pair progress to other members without sharing local diagnostics.
    pub(crate) fn observations(&self, spaceId: &str, deviceId: &str, observer: &str) -> Vec<SpaceSyncObservation> {
        let mut pairs = BTreeMap::new();
        for session in self.sessions.value().into_iter().filter(|session| {
            session.progress.spaceId == spaceId && session.progress.peerNodeId != observer
        }) {
            if session.visible {
                let mut progress = session.progress;
                let hasError = progress.error.take().is_some();
                pairs.insert(progress.peerNodeId.clone(), SpaceSyncObservation {
                    deviceId: deviceId.to_owned(), progress, hasError,
                });
            } else {
                pairs.remove(&session.progress.peerNodeId);
            }
        }
        pairs.into_values().collect()
    }

    fn update(&self, change: impl Fn(&mut Vec<SyncProgressSession>)) {
        loop {
            let previous = self.sessions.value();
            let mut next = previous.clone();
            change(&mut next);
            if next == previous || self.sessions.compare_and_set(previous, next) {
                break;
            }
        }
    }

    pub(crate) fn retain(&self, spaceId: &str, peers: &[String]) {
        self.update(|sessions| {
            sessions.retain(|session| {
                session.progress.spaceId == spaceId && peers.contains(&session.progress.peerNodeId)
            })
        });
    }

    pub(crate) fn remove(&self, peer: &str) {
        self.update(|sessions| sessions.retain(|session| session.progress.peerNodeId != peer));
    }

    pub(crate) fn clear(&self) {
        self.sessions.set_value(Vec::new());
    }

    /// Displays the coordinator's actual work without counting a second local transfer.
    pub(crate) fn mirror(&self, peer: &str, progress: &SpaceSyncProgress) {
        self.update(|sessions| {
            if let Some(session) = sessions.iter_mut().rev().find(|s|s.progress.peerNodeId == peer && s.progress.spaceId == progress.spaceId) {
                let started = session.progress.startedAt;
                session.progress = progress.clone();
                if matches!(progress.error.as_deref(), Some(crate::PeerProtocol::PeerProtocol::MISMATCH | crate::PeerProtocol::PeerProtocol::UPGRADE_REQUIRED)) {
                    session.progress.errorDetails = Some(crate::PeerProtocol::PeerProtocol::receivedProtocolDetails(
                        progress.errorDetails.clone().unwrap_or(serde_json::Value::Null)));
                }
                session.progress.peerNodeId = peer.into();
                session.progress.startedAt = started;
                session.progress.updatedAt = currentTimeMillis();
                session.visible = true;
            }
        });
    }

    pub(crate) fn begin(&self, peer: &str, spaceId: &str) {
        let now = currentTimeMillis();
        self.update(|sessions| {
            sessions.retain(|session| {
                session.progress.spaceId == spaceId
                    && (session.progress.status != SpaceSyncStatus::Completed
                        || now - session.progress.updatedAt < LARGE_SYNC_DELAY_MS)
            });
            if let Some(session) = sessions.iter_mut().find(|session| {
                session.progress.peerNodeId == peer
                    && session.progress.status != SpaceSyncStatus::Completed
            }) {
                session.errorsBySide.retain(|side, _| side == "local" || side == "remote");
                let item = &mut session.progress;
                item.status = SpaceSyncStatus::Syncing;
                item.stage = SpaceSyncStage::Checking;
                item.updatedAt = now;
                item.retryAt = None;
                item.error = None;
                item.errorDetails = None;
                return;
            }
            sessions.push(SyncProgressSession {
                visible: false,
                trafficStart: 0,
                sampleAt: now,
                sampleBytes: 0,
                batch: Default::default(),
                verified: Default::default(),
                awaitingOffsets: false,
                workIds: Arc::new(BTreeSet::new()),
                pendingBySide: BTreeMap::new(),
                errorsBySide: BTreeMap::new(),
                progress: SpaceSyncProgress {
                    spaceId: spaceId.into(),
                    peerNodeId: peer.into(),
                    startedAt: now,
                    updatedAt: now,
                    status: SpaceSyncStatus::Syncing,
                    stage: SpaceSyncStage::Checking,
                    completedChecks: Vec::new(),
                    verifiedFileBytes: 0,
                    verifiedFileCount: 0,
                    batchFileCount: 0,
                    batchReusedBytes: 0,
                    bytesPerSecond: 0,
                    exchangedRecords: 0,
                    completedRecords: 0,
                    totalRecords: None,
                    pendingRecords: 0,
                    transferredBytes: 0,
                    fileBytes: 0,
                    fileSize: 0,
                    retryAt: None,
                    error: None,
                    errorDetails: None,
                },
            });
        });
    }

    /// A newly connected replica has no verified baseline to display yet.
    pub(crate) fn connected(&self, peer: &str) {
        self.changeSession(peer, |session| session.visible = true);
    }

    /// Preserve interrupted work across availability notifications without creating idle sessions.
    pub(crate) fn disconnected(&self, peer: &str) {
        self.changeSession(peer, |session| {
            let item = &mut session.progress;
            if item.status == SpaceSyncStatus::Syncing {
                item.status = SpaceSyncStatus::Waiting;
                item.updatedAt = currentTimeMillis();
            }
        });
    }

    pub(crate) fn revealDelayMs(&self, peer: &str) -> Option<u64> {
        self.sessions
            .value()
            .iter()
            .find(|session| {
                session.progress.peerNodeId == peer
                    && session.progress.status == SpaceSyncStatus::Syncing
                    && !session.visible
            })
            .map(|session| {
                (LARGE_SYNC_DELAY_MS - (currentTimeMillis() - session.progress.startedAt))
                    .clamp(0, LARGE_SYNC_DELAY_MS) as u64
            })
    }

    pub(crate) fn reveal(&self, peer: &str) {
        self.update(|sessions| {
            for session in sessions.iter_mut().filter(|session| {
                session.progress.peerNodeId == peer
                    && session.progress.status != SpaceSyncStatus::Completed
            }) {
                session.visible |= session.progress.hasSubstantialWork();
            }
        });
    }

    fn changePeer(&self, peer: &str, change: impl Fn(&mut SpaceSyncProgress)) {
        self.changeSession(peer, |session| change(&mut session.progress));
    }

    /// Updates receipt-derived work and its visible projection atomically.
    fn changeSession(&self, peer: &str, change: impl Fn(&mut SyncProgressSession)) {
        self.update(|sessions| {
            if let Some(session) = sessions.iter_mut().find(|session| {
                session.progress.peerNodeId == peer
                    && session.progress.status != SpaceSyncStatus::Completed
            }) {
                change(session);
                // A pass can cross the volume threshold after its delay fired.
                session.visible |= (session.progress.hasSubstantialWork()
                    && currentTimeMillis() - session.progress.startedAt >= LARGE_SYNC_DELAY_MS)
                    || session.progress.error.is_some();
            }
        });
    }

    /// Refreshes the total from actual export inventories, not the current page size or sequence maxima.
    pub(crate) fn backlog(&self, peer: &str, remaining: Option<u64>, sharedPending: usize) {
        self.changePeer(peer, |item| {
            item.totalRecords = remaining.map(|remaining| item.completedRecords
                .saturating_add(remaining).saturating_add(sharedPending as u64));
            item.updatedAt = currentTimeMillis();
        });
    }

    /// Keeps each endpoint's unapplied identities and actionable error visible across page retries.
    pub(crate) fn report(&self, peer: &str, side: &str, ids: BTreeSet<String>, count: u64, errors: Vec<String>) {
        self.changeSession(peer, |session| {
            if ids.iter().any(|id| !session.workIds.contains(id)) {
                Arc::make_mut(&mut session.workIds).extend(ids.iter().cloned());
            }
            session.pendingBySide.insert(side.into(), ids.clone());
            if !errors.is_empty() || count == 0 { session.errorsBySide.insert(side.into(), errors.clone()); }
            session.progress.pendingRecords = session.pendingBySide.values().flatten().collect::<BTreeSet<_>>().len() as u64;
            let errors = session.errorsBySide.values().flatten().cloned().collect::<Vec<_>>();
            session.progress.error = (!errors.is_empty()).then(|| errors.join("\n"));
            session.progress.errorDetails = None;
            session.visible |= session.progress.error.is_some();
            session.progress.updatedAt = currentTimeMillis();
        });
    }

    /// Counts each original once and only after neither endpoint reports it as unapplied.
    pub(crate) fn confirmRecords(&self, peer: &str, ids: &[String]) {
        self.changeSession(peer, |session| {
            if ids.iter().any(|id| !session.workIds.contains(id)) {
                Arc::make_mut(&mut session.workIds).extend(ids.iter().cloned());
            }
            let pending = session.pendingBySide.values().flatten().collect::<BTreeSet<_>>();
            session.progress.completedRecords = session.workIds.iter().filter(|id| !pending.contains(id)).count() as u64;
            if let Some(total) = &mut session.progress.totalRecords {
                *total = (*total).max(session.workIds.len() as u64);
            }
            session.progress.updatedAt = currentTimeMillis();
        });
    }

    /// A repeated check contributes once and only after it succeeds.
    pub(crate) fn checked(&self, peer: &str, check: SpaceSyncStage) {
        self.changePeer(peer, |item| {
            if !item.completedChecks.contains(&check) {
                item.completedChecks.push(check.clone());
                item.updatedAt = currentTimeMillis();
            }
        });
    }

    /// Activity changes do not discard the last known transfer range.
    pub(crate) fn stage(&self, peer: &str, stage: SpaceSyncStage) {
        self.changePeer(peer, |item| {
            item.stage = stage.clone();
            item.updatedAt = currentTimeMillis();
        });
    }

    /// Report record application without displacing an active file stream.
    pub(crate) fn records(&self, peer: &str, count: usize) {
        self.changePeer(peer, |item| {
            // The next page may already be streaming while this page commits.
            if !matches!(item.stage, SpaceSyncStage::Files | SpaceSyncStage::BaselineFiles) {
                item.stage = SpaceSyncStage::Records;
            }
            item.exchangedRecords = item.exchangedRecords.saturating_add(count as u64);
            item.updatedAt = currentTimeMillis();
        });
    }

    /// Match retries by content and destination. A new manifest supersedes previous offsets.
    pub(crate) fn beginFile(&self, peer: &str, batch: BTreeMap<(String, bool), i64>, size: i64, baseline: bool) {
        let batch = Arc::new(batch);
        self.changeSession(peer, |session| {
            let item = &mut session.progress;
            if session.batch != batch {
                item.fileBytes = 0;
                item.batchReusedBytes = 0;
                session.batch = batch.clone();
            }
            for key in batch.keys() {
                if !session.verified.contains_key(key) { continue; }
                if let Some(bytes) = Arc::make_mut(&mut session.verified).remove(key) {
                    item.verifiedFileBytes -= bytes;
                }
            }
            item.verifiedFileCount = session.verified.len() as u64;
            item.batchFileCount = batch.len() as u64;
            session.sampleAt = currentTimeMillis();
            session.sampleBytes = 0;
            item.bytesPerSecond = 0;
            session.awaitingOffsets = true;
            session.trafficStart = item.transferredBytes;
            item.stage = if baseline { SpaceSyncStage::BaselineFiles } else { SpaceSyncStage::Files };
            item.fileSize = size;
            item.updatedAt = currentTimeMillis();
        });
    }

    /// A fresh presence probe can confirm part of a batch interrupted before its final reply.
    pub(crate) fn verifiedFiles(&self, peer: &str, present: &BTreeSet<&str>) {
        if present.is_empty() { return; }
        self.changeSession(peer, |session| {
            let item = &mut session.progress;
            let batch = Arc::make_mut(&mut session.batch);
            if batch.is_empty() { return; }
            let verified = Arc::make_mut(&mut session.verified);
            batch.retain(|key, size| {
                if !present.contains(key.0.as_str()) { return true; }
                verified.insert(key.clone(), *size);
                item.verifiedFileBytes = item.verifiedFileBytes.saturating_add(*size);
                item.fileSize = item.fileSize.saturating_sub(*size);
                item.fileBytes = (item.fileBytes - *size).max(0);
                false
            });
            item.verifiedFileCount = verified.len() as u64;
            item.batchFileCount = batch.len() as u64;
            item.batchReusedBytes = 0;
            item.bytesPerSecond = 0;
            if batch.is_empty() && matches!(item.stage, SpaceSyncStage::Files | SpaceSyncStage::BaselineFiles) {
                item.stage = SpaceSyncStage::FileList;
            }
            item.updatedAt = currentTimeMillis();
        });
    }

    /// Report durable prefixes separately from traffic. Concurrent streams can publish out of order.
    pub(crate) fn fileOffset(&self, peer: &str, traffic: i64, reused: i64, flush: bool) {
        let now = currentTimeMillis();
        self.changeSession(peer, |session| {
            let item = &mut session.progress;
            if item.fileSize <= 0 { return; }
            let previous = if session.awaitingOffsets { 0 } else { item.fileBytes };
            let offset = traffic.saturating_add(reused).clamp(previous, item.fileSize);
            if !flush && now - item.updatedAt < 200 && offset != item.fileSize { return; }
            item.transferredBytes = item.transferredBytes.max(session.trafficStart.saturating_add(traffic));
            let elapsed = now - session.sampleAt;
            if elapsed >= 1000 {
                item.bytesPerSecond = (traffic - session.sampleBytes).max(0).saturating_mul(1000) / elapsed;
                session.sampleAt = now;
                session.sampleBytes = traffic;
            }
            item.batchReusedBytes = if session.awaitingOffsets { reused } else { item.batchReusedBytes.max(reused) }.min(offset);
            session.awaitingOffsets = false;
            item.fileBytes = offset;
            item.updatedAt = now;
        });
    }

    /// A completed pass seals every pending record observed during the exchange.
    pub(crate) fn finish(
        &self,
        peer: &str,
        pending: bool,
        retryAt: Option<i64>,
        error: Option<String>,
        errorDetails: Option<serde_json::Value>,
    ) {
        self.changePeer(peer, |item| {
            item.status = if pending || error.is_some() || item.pendingRecords > 0 {
                SpaceSyncStatus::Waiting
            } else {
                SpaceSyncStatus::Completed
            };
            item.retryAt = retryAt;
            if error.is_some() {
                item.error = error.clone();
                item.errorDetails = errorDetails.clone();
            }
            if item.status == SpaceSyncStatus::Completed {
                item.error = None;
                item.errorDetails = None;
                item.totalRecords = Some(item.completedRecords);
            }
            item.updatedAt = currentTimeMillis();
        });
        // Fast successful exchanges have no observable lifecycle at all.
        self.update(|sessions| {
            if let Some(session) = sessions.iter_mut().rev().find(|session| session.progress.peerNodeId == peer) {
                // A moving boundary alone must not leave a short initial check visible between turns.
                if pending && session.progress.pendingRecords == 0 && session.progress.error.is_none() && !session.progress.hasSubstantialWork() {
                    session.visible = false;
                }
                session.visible |= error.is_some() && (retryAt.is_none() || session.progress.hasSubstantialWork());
            }
            sessions.retain(|session| {
                session.visible || session.progress.status != SpaceSyncStatus::Completed
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_check_keeps_confirmed_records_without_stale_file_progress() {
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.records("peer", 256);
        progress.reveal("peer");
        progress.backlog("peer", Some(1), 0);
        progress.confirmRecords("peer", &["origin:1".into()]);
        progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), 1024)]), 1024, false);
        progress.fileOffset("peer", 1024, 0, true);
        progress.verifiedFiles("peer", &BTreeSet::from(["blob"]));
        progress.stage("peer", SpaceSyncStage::Verifying);
        let item = progress.flow().value().remove(0);
        assert_eq!(item.stage, SpaceSyncStage::Verifying);
        assert_eq!(item.status, SpaceSyncStatus::Syncing);
        assert_eq!((item.fileBytes, item.fileSize, item.completedRecords), (0, 0, 1));
        assert_eq!(item.transferredBytes, 1024);
    }

    /// Retried pages cannot inflate confirmed progress or hide a failed materialization at 100 percent.
    #[test]
    fn real_totals_deduplicate_retries_and_keep_failed_records_pending() {
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.backlog("peer", Some(10_000), 0);
        let ids = (1..=512).map(|sequence| format!("origin:{sequence}")).collect::<Vec<_>>();
        let failed = BTreeSet::from(["origin:379".to_owned()]);
        progress.report("peer", "local", failed.clone(), 1, vec!["Invalid or duplicate remote key".into()]);
        progress.report("peer", "remote", failed.clone(), 1, Vec::new());
        assert_eq!(progress.flow().value()[0].pendingRecords, 1, "the same failure on both endpoints is one pending record");
        progress.report("peer", "remote", BTreeSet::new(), 0, Vec::new());
        progress.confirmRecords("peer", &ids);
        progress.confirmRecords("peer", &ids);
        let item = progress.flow().value().remove(0);
        assert_eq!((item.completedRecords, item.totalRecords, item.pendingRecords), (511, Some(10_000), 1));
        progress.finish("peer", true, None, None, None);
        let item = progress.flow().value().remove(0);
        assert_eq!(item.status, SpaceSyncStatus::Waiting);
        assert_eq!(item.error.as_deref(), Some("Invalid or duplicate remote key"));
        progress.begin("peer", "space");
        progress.report("peer", "local", failed, 1, Vec::new());
        assert!(progress.flow().value()[0].error.is_some(), "a receipt probe must not erase the application error");
        progress.backlog("peer", Some(9_488), 1);
        assert_eq!(progress.flow().value()[0].totalRecords, Some(10_000));
        progress.report("peer", "local", BTreeSet::new(), 0, Vec::new());
        progress.confirmRecords("peer", &[]);
        assert_eq!(progress.flow().value()[0].completedRecords, 512);
        assert_eq!(progress.flow().value()[0].pendingRecords, 0);
    }

    /// Failed inventory probes remain explicitly indeterminate rather than inventing a page-sized total.
    #[test]
    fn missing_inventory_is_unknown_and_small_errors_are_visible() {
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.backlog("peer", None, 0);
        progress.report("peer", "local", BTreeSet::new(), 0, vec!["storage unavailable".into()]);
        assert_eq!(progress.flow().value()[0].totalRecords, None);
        progress.finish("peer", true, None, None, None);
        assert_eq!(progress.flow().value()[0].status, SpaceSyncStatus::Waiting);
    }

    #[test]
    fn small_exchanges_emit_no_progress_events() {
        let progress = SyncProgressTracker::default();
        let flow = progress.flow();
        let events = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = events.clone();
        flow.subscribe(move |_| {
            observed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        for _ in 0..20 {
            progress.begin("peer", "space");
            progress.records("peer", 1);
            progress.finish("peer", false, None, None, None);
        }
        assert!(flow.value().is_empty());
        assert_eq!(events.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn slow_small_exchanges_emit_no_progress_events() {
        let progress = SyncProgressTracker::default();
        let flow = progress.flow();
        let events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = events.clone();
        flow.subscribe(move |_| {
            observed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        progress.begin("peer", "space");
        progress.update(|sessions| sessions[0].progress.startedAt -= LARGE_SYNC_DELAY_MS + 1);
        progress.reveal("peer");
        assert!(flow.value().is_empty(), "slow inventory checks must stay hidden");
        progress.backlog("peer", Some(2), 0);
        progress.records("peer", 2);
        progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), 6)]), 6, false);
        progress.fileOffset("peer", 6, 0, true);
        progress.finish("peer", false, None, None, None);
        assert!(flow.value().is_empty());
        assert_eq!(events.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn large_inventory_waits_for_delay_before_revealing() {
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.backlog("peer", Some(LARGE_SYNC_RECORDS), 0);
        assert!(progress.flow().value().is_empty());
        progress.update(|sessions| sessions[0].progress.startedAt -= LARGE_SYNC_DELAY_MS + 1);
        progress.reveal("peer");
        assert_eq!(progress.flow().value().len(), 1);
        progress.finish("peer", false, None, None, None);
        assert_eq!(progress.flow().value()[0].status, SpaceSyncStatus::Completed);
    }

    #[test]
    fn volume_crossing_after_the_delay_reveals_progress() {
        for volume in ["records", "file", "traffic"] {
            let progress = SyncProgressTracker::default();
            progress.begin("peer", "space");
            progress.update(|sessions| sessions[0].progress.startedAt -= LARGE_SYNC_DELAY_MS + 1);
            progress.reveal("peer");
            assert!(progress.flow().value().is_empty());
            match volume {
                "records" => {
                    progress.records("peer", (LARGE_SYNC_RECORDS - 1) as usize);
                    assert!(progress.flow().value().is_empty());
                    progress.records("peer", 1);
                }
                "file" => {
                    progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), LARGE_SYNC_BYTES - 1)]), LARGE_SYNC_BYTES - 1, false);
                    assert!(progress.flow().value().is_empty());
                    progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), LARGE_SYNC_BYTES)]), LARGE_SYNC_BYTES, false);
                }
                "traffic" => {
                    progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), LARGE_SYNC_BYTES / 2)]), LARGE_SYNC_BYTES / 2, false);
                    progress.fileOffset("peer", LARGE_SYNC_BYTES / 2, 0, true);
                    progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), LARGE_SYNC_BYTES / 2)]), LARGE_SYNC_BYTES / 2, false);
                    assert!(progress.flow().value().is_empty());
                    progress.fileOffset("peer", LARGE_SYNC_BYTES / 2, 0, true);
                }
                _ => unreachable!(),
            }
            assert_eq!(progress.flow().value().len(), 1, "{volume}");
        }
    }

    #[test]
    fn pending_passes_and_retries_keep_one_session_and_confirmed_counts() {
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.records("peer", 512);
        progress.reveal("peer");
        let started = progress.flow().value()[0].startedAt;
        progress.finish("peer", true, None, None, None);
        assert_eq!(progress.flow().value()[0].status, SpaceSyncStatus::Waiting);
        progress.begin("peer", "space");
        progress.records("peer", 10);
        progress.finish("peer", false, Some(100), Some("offline".into()), None);
        progress.begin("peer", "space");
        let item = progress.flow().value().remove(0);
        assert_eq!(item.startedAt, started);
        assert_eq!(item.exchangedRecords, 522);
        assert_eq!(item.error, None);
        progress.finish("peer", false, None, None, None);
        assert_eq!(
            progress.flow().value()[0].status,
            SpaceSyncStatus::Completed
        );
        progress.begin("peer", "space");
        assert_eq!(
            progress
                .sessions
                .value()
                .last()
                .unwrap()
                .progress
                .exchangedRecords,
            0
        );
        assert!(!progress.sessions.value().last().unwrap().visible);
    }

    #[test]
    fn file_totals_are_per_file_and_retransmission_counts_as_traffic() {
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.records("peer", 256);
        progress.reveal("peer");
        progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), 1024)]), 1024, false);
        progress.fileOffset("peer", 1024, 0, false);
        progress.beginFile("peer", BTreeMap::from([(("blob".into(), true), 4096)]), 4096, false);
        progress.fileOffset("peer", 1024, 3072, false);
        let item = progress.flow().value().remove(0);
        assert_eq!((item.fileBytes, item.fileSize), (4096, 4096));
        assert_eq!(item.transferredBytes, 2048);
        progress.verifiedFiles("peer", &BTreeSet::from(["blob"]));
        progress.records("peer", 1);
        assert_eq!(progress.flow().value()[0].fileSize, 0);
    }

    #[test]
    fn mirrored_protocol_failures_use_the_receiving_devices_perspective() {
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.records("peer", 256);
        progress.reveal("peer");
        let mut remote = progress.flow().value().remove(0);
        remote.error = Some(crate::PeerProtocol::PeerProtocol::MISMATCH.into());
        remote.errorDetails = Some(serde_json::json!({"localProtocol": 36, "remoteProtocol": 35}));
        progress.mirror("peer", &remote);
        let details = progress.flow().value().remove(0).errorDetails.unwrap();
        assert_eq!(details["localProtocol"], crate::PeerProtocol::VERSION);
        assert_eq!(details["remoteProtocol"], 36);
    }

    /// Retry probes preserve work until the receiver reports its actual persisted range.
    #[test]
    fn reconnect_uses_receiver_offsets_and_unique_verified_bytes() {
        let tracker = SyncProgressTracker::default();
        tracker.begin("p", "s");
        tracker.connected("p");
        let snapshot = || tracker.peer("p").unwrap();
        let started = snapshot().startedAt;
        tracker.checked("p", SpaceSyncStage::Receipts);
        let size = 1024 * LARGE_SYNC_BYTES;
        let batch = BTreeMap::from([(("blob".into(), true), size)]);
        tracker.beginFile("p", batch.clone(), size, true);
        tracker.fileOffset("p", size / 2, 0, true);
        tracker.disconnected("p");
        assert_eq!(snapshot().status, SpaceSyncStatus::Waiting);
        tracker.begin("p", "s");
        tracker.checked("p", SpaceSyncStage::Receipts);
        tracker.stage("p", SpaceSyncStage::Inventory);
        assert_eq!(snapshot().completedChecks, vec![SpaceSyncStage::Receipts]);
        assert_eq!((snapshot().startedAt, snapshot().fileBytes), (started, size / 2));
        tracker.beginFile("p", batch.clone(), size, true);
        assert_eq!(snapshot().fileBytes, size / 2);
        tracker.fileOffset("p", 0, size / 4, true);
        assert_eq!(snapshot().fileBytes, size / 4);
        assert_eq!(snapshot().batchReusedBytes, size / 4);
        assert_eq!(snapshot().batchFileCount, 1);
        tracker.changeSession("p", |s| s.sampleAt = currentTimeMillis() - 1000);
        tracker.fileOffset("p", 3 * size / 4, size / 4, true);
        assert!(snapshot().bytesPerSecond > 0 && snapshot().bytesPerSecond <= 3 * size / 4);
        tracker.verifiedFiles("p", &BTreeSet::from(["blob"]));
        assert_eq!((snapshot().verifiedFileCount, snapshot().batchFileCount), (1, 0));
        assert_eq!((snapshot().batchReusedBytes, snapshot().bytesPerSecond), (0, 0));
        assert_eq!(snapshot().verifiedFileBytes, size);
        assert_eq!(snapshot().transferredBytes, 5 * size / 4);
        tracker.beginFile("p", batch, size, true);
        tracker.fileOffset("p", 0, 0, true);
        assert_eq!((snapshot().verifiedFileBytes, snapshot().fileBytes), (0, 0));
    }

    #[test]
    fn progress_cannot_escape_its_space_or_membership() {
        let progress = SyncProgressTracker::default();
        progress.begin("old-peer", "old-space");
        progress.begin("peer", "space");
        progress.records("peer", 256);
        progress.reveal("peer");
        assert_eq!(progress.flow().value().len(), 1);
        let mirrored = SyncProgressTracker::default();
        let mut remote = progress.flow().value().remove(0);
        mirrored.begin("coordinator", "other-space");
        mirrored.mirror("coordinator", &remote);
        assert!(mirrored.flow().value().is_empty());
        mirrored.begin("coordinator", "space");
        mirrored.mirror("coordinator", &remote);
        assert_eq!(mirrored.flow().value()[0].peerNodeId, "coordinator");
        mirrored.finish("coordinator", false, None, None, None);
        mirrored.begin("coordinator", "space");
        assert!(mirrored.peer("coordinator").is_none());
        remote.status = SpaceSyncStatus::Waiting;
        remote.pendingRecords = 1;
        mirrored.mirror("coordinator", &remote);
        assert_eq!(mirrored.flow().value().last().unwrap().pendingRecords, 1);
        remote.pendingRecords = 0; remote.status = SpaceSyncStatus::Completed;
        mirrored.mirror("coordinator", &remote);
        assert_eq!(mirrored.flow().value().last().unwrap().status, SpaceSyncStatus::Completed);
        progress.retain("space", &[]);
        assert!(progress.flow().value().is_empty());
    }
}
