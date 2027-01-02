//! One production lifecycle for receipt, routing, replay, owner commits and reconciliation.
use std::collections::{BTreeMap, BTreeSet};
use serde::{Deserialize, Serialize};
use futures_util::{future::LocalBoxFuture, FutureExt};
use crate::SyncOperationStore::{PlannedSyncOperation, SyncOperation, SyncOperationStore, SyncReceipt};
use super::{Snapshot, Owner, Revision};

/// One file correction, including the exact history sealed by the authority.
#[derive(Serialize, Deserialize)]
pub struct CorrectionFile {
    pub snapshot: Snapshot,
    pub content: Option<String>,
    pub definition: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Present only when reconstructing an immutable initialization payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initialization_encrypted: Option<bool>,
    #[cfg(feature = "full")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reuse: Option<super::sql_snapshot::Reuse>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnerState {
    /// One-time compatibility input; replay starts from an exported initialization transaction.
    #[serde(default, rename = "baseline", skip_serializing)]
    pub legacy_baseline: Option<Snapshot>,
    pub current: Snapshot,
    pub format_progress: u32,
    pub layout_progress: u32,
}

/// Only the unfinished cross-resource commit is embedded in a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileCommit {
    pub originals: Vec<SyncOperation>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub retired: BTreeSet<String>,
    pub completed: Vec<String>,
    pub covered: BTreeSet<String>,
    pub aliases: BTreeMap<String, String>,
    pub deleted: BTreeSet<String>,
    pub revision: Option<Revision>,
    #[serde(default)]
    pub versions: BTreeMap<String, Revision>,
    #[serde(default)]
    pub additions: BTreeMap<String, Vec<super::Addition>>,
    /// New contributions append to relational state; older file intents contain a complete list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub append_additions: bool,
    /// Scopes whose old contributions must be removed before appending the surviving effects.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub replaced_additions: BTreeSet<String>,
    pub generation: u64,
    #[serde(default, rename = "reset_baseline", skip_serializing_if = "std::ops::Not::not")]
    pub legacy_reset: bool,
    /// Exact plaintext file to publish after the SQL commit; encrypted locally.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

#[derive(Default)]
pub struct ApplyReport {
    pub applied: Vec<SyncOperation>,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub pending: Vec<String>,
    pub failed: Vec<String>,
    pub outcomes: BTreeMap<String, Result<BTreeMap<String,String>,String>>,
}

/// Adapters preserve error provenance before formatting diagnostics.
#[derive(Clone, Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("{0}")] Retry(String),
    #[error("{0}")] Capability(String),
}

impl From<crate::PreferencesDataStore::PreferencesDataStoreError> for ApplyError {
    fn from(error: crate::PreferencesDataStore::PreferencesDataStoreError) -> Self {
        use crate::PreferencesDataStore::PreferencesDataStoreError::*;
        match error {
            Io(_) | Host(_) | Sync(_) | SchemaVersionTooNew { .. } => Self::Retry(error.to_string()),
            _ => Self::Capability(error.to_string()),
        }
    }
}

#[cfg(feature = "full")]
impl From<crate::SqliteStore::SqliteStoreError> for ApplyError {
    fn from(error: crate::SqliteStore::SqliteStoreError) -> Self {
        Self::Capability(error.to_string())
    }
}

type Aliases = BTreeMap<String, String>;

/// The future borrows both the registered owner and the validated prefix for this call.
pub trait Apply {
    /// Commit a single owner, retaining its position in the delivery order while suspended.
    fn run<'s>(&'s self, operations: &'s [SyncOperation], aliases: &'s Aliases)
        -> LocalBoxFuture<'s, Result<Aliases, ApplyError>>;
}

impl<F: AsyncFn(&[SyncOperation], &Aliases) -> Result<Aliases, ApplyError>> Apply for F {
    /// Erase only the future type. Owner resources remain local to the delivery task.
    fn run<'s>(&'s self, operations: &'s [SyncOperation], aliases: &'s Aliases)
        -> LocalBoxFuture<'s, Result<Aliases, ApplyError>> {
        Box::pin(self(operations, aliases))
    }
}

// Each callback can borrow its captures and arguments until the storage operation completes.
macro_rules! storage_callback {
    ($(#[$doc:meta])* $name:ident <$borrow:lifetime> ($($arg:ident: $input:ty),* $(,)?) -> $output:ty) => {
        $(#[$doc])*
        pub trait $name {
            /// Runs the registered storage callback.
            fn run<$borrow>(&$borrow self $(, $arg: $input)*) -> LocalBoxFuture<$borrow, $output>;
        }

        impl<F: for<$borrow> AsyncFn($($input),*) -> $output> $name for F {
            /// Erases the future type while preserving its borrows.
            fn run<$borrow>(&$borrow self $(, $arg: $input)*) -> LocalBoxFuture<$borrow, $output> {
                Box::pin(self($($arg),*))
            }
        }
    };
}

storage_callback!(
    /// Prepares one owner for the current layout and storage format.
    Prepare<'s>() -> Result<(), ApplyError>
);
storage_callback!(
    /// Projects committed aliases into an owner.
    Project<'s>(aliases: &'s Aliases) -> Result<(), String>
);
storage_callback!(
    /// Captures an owner's transferable snapshot.
    ReadSnapshot<'s>() -> Result<Snapshot, String>
);
storage_callback!(
    /// Reads the owner's current state index.
    ReadManifest<'s>() -> Result<super::Manifest, String>
);
storage_callback!(
    /// Captures the metadata needed to reconstruct an owner.
    ReadDefinition<'s>() -> Result<serde_json::Value, String>
);
storage_callback!(
    /// Reads the original operations covered by the owner.
    ReadCoverage<'s>() -> Result<BTreeSet<String>, String>
);
storage_callback!(
    /// Replaces one owner if its current token matches the expected token.
    Repair<'s>(expected: &'s str, snapshot: &'s Snapshot, file: Option<&'s str>,
        definition: Option<&'s serde_json::Value>) -> Result<bool, String>
);
storage_callback!(
    /// Reads one source's durable receipt and diagnostics.
    ReadReceipt<'s>() -> Result<(SyncReceipt, Vec<String>), String>
);
storage_callback!(
    /// Plans one source's missing operations and reports its diagnostics.
    Export<'s>(receipt: &'s SyncReceipt, domains: &'s [String], limit: usize)
        -> Result<(Vec<PlannedSyncOperation>, Vec<String>), String>
);
storage_callback!(
    /// Reads one source's missing operation identities and diagnostics.
    Inventory<'s>(receipt: &'s SyncReceipt, domains: &'s [String])
        -> Result<(BTreeSet<String>, Vec<String>), String>
);

pub struct Participant<'a> {
    pub path: String,
    pub prepare: Box<dyn Prepare + 'a>,
    pub validate: Option<Box<dyn Fn(&SyncOperation) -> Result<(), ApplyError> + 'a>>,
    pub apply: Box<dyn Apply + 'a>,
    pub project: Option<Box<dyn Project + 'a>>,
    pub snapshot: Option<Box<dyn ReadSnapshot + 'a>>,
    /// Reads the current state index independently of transferable snapshot construction.
    pub manifest: Option<Box<dyn ReadManifest + 'a>>,
    /// Owner-specific metadata required to reconstruct a database from its snapshot.
    pub definition: Option<Box<dyn ReadDefinition + 'a>>,
    pub coverage: Box<dyn ReadCoverage + 'a>,
    /// Owner-defined business digest and byte count; CAS and transfer contents remain complete.
    pub content_summary: fn(&Snapshot) -> Result<(String, u64), String>,
    pub repair: Option<Box<dyn Repair + 'a>>,
}

/// Existing SQL business databases expose their originals through the same source contract.
/// Transport pagination and blobs remain outside the owner lifecycle.
pub struct Source<'a> {
    pub receipt: Box<dyn ReadReceipt + 'a>,
    pub export: Box<dyn Export + 'a>,
    pub inventory: Box<dyn Inventory + 'a>,
}

pub struct Registry<'a> {
    pub journal: SyncOperationStore,
    pub domains: BTreeSet<String>,
    pub owners: BTreeMap<String, Participant<'a>>,
    pub sources: Vec<Source<'a>>,
    pub routes: BTreeMap<String, String>,
    pub retired: BTreeSet<String>,
    pub locate: Box<dyn Fn(&SyncOperation) -> Result<String, String> + 'a>,
}

impl<'a> Registry<'a> {
    pub fn register(&mut self, owner: Participant<'a>) -> Result<(), String> {
        if self.is_retired(&owner.path) { return Ok(()); }
        if self.owners.insert(owner.path.clone(), owner).is_some() { return Err("Duplicate transaction owner".into()); }
        Ok(())
    }

    pub fn target(&self, operation: &SyncOperation) -> Result<String, String> {
        super::Migrations::resolve_path(&self.routes, &(self.locate)(operation)?)
    }

    /// Directory declarations include descendants, while file declarations match exactly.
    pub fn is_retired(&self, path: &str) -> bool {
        self.retired.iter().any(|source| path == source || source.ends_with('/')
            && (path.starts_with(source) || path == source.trim_end_matches('/')))
    }

    pub async fn prepare(&self) -> Vec<String> {
        if self.owners.is_empty() { return Vec::new(); }
        let skipped = match self.skipped().await { Ok(skipped) => skipped, Err(error) => return vec![error] };
        let mut errors = Vec::new();
        for owner in self.owners.values().filter(|owner| !skipped.contains_key(&owner.path)) {
            if let Err(error) = owner.prepare.run().await {
                errors.push(format!("{}: {error}", owner.path));
            }
        }
        errors
    }

    /// Coverage, rather than the reception status, determines what still needs application.
    async fn discard_covered(&self, path: &str, operations: &mut Vec<SyncOperation>) -> Result<(),String> {
        if operations.is_empty() { return Ok(()); }
        let covered = match self.owners.get(path) { Some(owner) => owner.coverage.run().await?, None => BTreeSet::new() };
        let retired = operations.iter().filter(|op|covered.contains(&op.opId)).collect::<Vec<_>>();
        if !retired.is_empty() { self.journal.retireCoveredOperations(retired).await.map_err(|e|e.to_string())?; }
        operations.retain(|op| !covered.contains(&op.opId));
        Ok(())
    }

    async fn pending_groups(&self, report: &mut ApplyReport) -> Result<BTreeMap<String, Vec<SyncOperation>>, String> {
        let pending = self.journal.applicationOperations().await.map_err(|e|e.to_string())?;
        self.pending_groups_from(pending, report).await
    }

    /// Routes and orders the pending originals already loaded by the application.
    async fn pending_groups_from(&self, pending: Vec<SyncOperation>, report: &mut ApplyReport) -> Result<BTreeMap<String, Vec<SyncOperation>>, String> {
        let mut groups = BTreeMap::<String, Vec<SyncOperation>>::new();
        for operation in crate::SyncOperationStore::orderForDelivery(pending.into_iter().filter(|op|self.domains.contains(&op.domain)))? {
            match self.target(&operation) {
                Ok(path) => groups.entry(path).or_default().push(operation),
                Err(error) => self.failure(&operation.opId, std::slice::from_ref(&operation), ApplyError::Capability(error), report).await?,
            }
        }
        Ok(groups)
    }

    pub async fn pending_owners(&self) -> Result<BTreeSet<String>, String> {
        let mut pending = BTreeSet::new();
        for (path,operations) in self.pending_groups(&mut ApplyReport::default()).await? {
            if !operations.is_empty() { pending.insert(path); }
        }
        Ok(pending)
    }

    pub async fn skipped(&self) -> Result<BTreeMap<String, Vec<SyncOperation>>, String> {
        let mut groups = BTreeMap::<String, Vec<SyncOperation>>::new();
        for operation in self.journal.skippedOperations().await.map_err(|e|e.to_string())?.into_iter().filter(|op|self.domains.contains(&op.domain)) {
            // Unlocatable originals remain in the journal; only actual owners can be corrected.
            if let Ok(path) = self.target(&operation) { groups.entry(path).or_default().push(operation); }
        }
        Ok(groups)
    }

    async fn failure(&self, path: &str, operations: &[SyncOperation], error: ApplyError, report: &mut ApplyReport) -> Result<(), String> {
        if operations.iter().any(SyncOperation::isSqlOwned) {
            // Legacy pending SQL is parked for correction. New inputs have no shared row.
            self.journal.skipOperations(operations).await.map_err(|e|e.to_string())?;
            report.failed.extend(operations.iter().filter(|operation| operation.isSqlOwned()).map(|operation| operation.opId.clone()));
            report.errors.push(format!("{path}: {error}"));
        } else if operations.is_empty() || matches!(error, ApplyError::Retry(_)) {
            report.errors.push(format!("{path}: {error}"));
        } else {
            self.journal.skipOperations(operations).await.map_err(|e|e.to_string())?;
            report.skipped += operations.len();
            operit_util::AppLogger::AppLogger::w("TransactionSync", &format!(
                "sync_apply.skipped owner={path} kind=capability count={} reason={error}", operations.len()));
        }
        report.outcomes.insert(path.to_owned(), Err(error.to_string()));
        Ok(())
    }

    /// Receives originals once before applying their durable pending work.
    pub async fn receive(&self, incoming: &[SyncOperation]) -> Result<ApplyReport, String> {
        let pending = self.journal.receiveOperations(incoming).await.map_err(|e| e.to_string())?;
        let mut report = self.apply_pending_with(pending).await?;
        let pending = report.pending.iter().collect::<BTreeSet<_>>();
        for operation in incoming.iter().filter(|op| !pending.contains(&op.opId)) {
            if let Ok(path) = self.target(operation) { report.outcomes.entry(path).or_insert_with(|| Ok(BTreeMap::new())); }
        }
        Ok(report)
    }

    /// Retries originals already received before owner discovery and layout preparation.
    pub async fn apply_pending(&self) -> Result<ApplyReport, String> {
        let pending = self.journal.applicationOperations().await.map_err(|e| e.to_string())?;
        self.apply_pending_with(pending).await
    }

    /// Applies a caller-provided pending set without reading the journal a second time.
    pub async fn apply_pending_with(&self, pending: Vec<SyncOperation>) -> Result<ApplyReport, String> {
        let mut report = ApplyReport::default();
        for (path, operations, parked) in self.delivery_groups(pending, &mut report).await? {
            self.apply_group(path, operations, parked, &mut report).await?;
        }
        self.finish_delivery(report).await
    }

    /// Route once, including older pending work, before acquiring any per-owner resources.
    pub async fn delivery_groups(&self, pending: Vec<SyncOperation>, report: &mut ApplyReport)
        -> Result<Vec<(String, Vec<SyncOperation>, bool)>, String> {
        let groups = self.pending_groups_from(pending, report).await?;
        let mut skipped = self.skipped().await?;
        for (path, operations) in &skipped {
            if self.is_retired(path) {
                self.journal.completeOperations(operations).await.map_err(|e|e.to_string())?;
                report.skipped += operations.len();
            }
        }
        skipped.retain(|path,_| !self.is_retired(path));
        // Reference owners consume only alias decisions from committed owners.
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by_key(|(path, operations)| (operations[0].domain != "preferences", path.clone()));
        Ok(groups.into_iter().map(|(path, operations)| {
            let parked = skipped.contains_key(&path);
            (path, operations, parked)
        }).collect())
    }

    /// Apply one ordered owner with the aliases from the preceding committed groups.
    pub async fn apply_group(&self, path: String, mut operations: Vec<SyncOperation>, parked: bool,
        report: &mut ApplyReport) -> Result<(), String> {
        if self.is_retired(&path) {
            report.skipped += self.journal.completeOwnedOperations(operations).await.map_err(|e| e.to_string())?.len();
            report.outcomes.insert(path, Ok(BTreeMap::new()));
            return Ok(());
        }
        let first = &operations[0];
        #[cfg(feature = "full")]
        let nonSpaceFile = first.domain == crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN
            && operit_util::RuntimeStorageLayout::runtimeStorageOwnership(&first.entityId) != Ok(operit_util::RuntimeStorageLayout::RuntimeStorageOwnership::Space);
        #[cfg(not(feature = "full"))]
        let nonSpaceFile = false;
        if first.domain == "preferences" && !self.owners.contains_key(&path) || nonSpaceFile {
            self.journal.ignoreFileOperations(&first.domain, if first.domain == "preferences" { &path } else { &first.entityId }).await.map_err(|e|e.to_string())?;
            report.skipped += operations.len();
            return Ok(());
        }
        // SQL owners validate repeated identities in the same transaction as their receipts.
        if !operations[0].isSqlOwned() {
            if let Err(error) = self.discard_covered(&path,&mut operations).await {
                self.failure(&path, &operations, ApplyError::Capability(error), report).await?;
                return Ok(());
            }
        }
        if operations.is_empty() { return Ok(()); }
        #[cfg(feature = "full")]
        let completeFileStates = operations.iter().all(crate::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState);
        #[cfg(not(feature = "full"))]
        let completeFileStates = false;
        if parked && !completeFileStates
            && !operations.iter().any(|operation|
            operation.operation == "initialize" && operation.entityType == "initialization") {
            self.failure(&path, &operations, ApplyError::Capability("Incremental apply skipped until file correction".into()), report).await?;
            return Ok(());
        }
        let Some(owner) = self.owners.get(&path) else {
            self.failure(&path, &operations, ApplyError::Capability(format!("Unknown transaction owner: {path}")), report).await?;
            return Ok(());
        };
        if let Err(error) = owner.prepare.run().await {
            self.failure(&path, &operations, error, report).await?;
            return Ok(());
        }
        // Validate only up to the first failure. Apply the valid prefix once, never retry a failed batch one by one.
        let invalid = operations.iter().enumerate().find_map(|(index, operation)|
            owner.validate.as_ref()?.as_ref()(operation).err().map(|error|(index,error)));
        let count = invalid.as_ref().map_or(operations.len(), |(index,_)|*index);
        if count > 0 {
            let result = std::panic::AssertUnwindSafe(async {
                owner.apply.run(&operations[..count], &report.aliases).await
            }).catch_unwind().await
                .unwrap_or_else(|_| Err(ApplyError::Capability(format!("Owner panicked: {path}"))));
            match result {
                Ok(aliases) => {
                    report.aliases.extend(aliases.clone());
                    report.outcomes.insert(path.clone(), Ok(aliases));
                }
                Err(error) => {
                    self.failure(&path, &operations, error, report).await?;
                    return Ok(());
                }
            }
        }
        if let Some((index,error)) = invalid {
            self.failure(&path, &operations[index..], error, report).await?;
        }
        report.applied.extend(operations.into_iter().take(count));
        Ok(())
    }

    /// Complete the page and project aliases only after all owner resources are released.
    pub async fn finish_delivery(&self, mut report: ApplyReport) -> Result<ApplyReport, String> {
        // File commits need a journal receipt; SQL owners commit business data and receipt atomically.
        if !report.applied.is_empty() {
            report.applied = self.journal.completeOwnedOperations(report.applied).await.map_err(|e| e.to_string())?;
        }
        if !report.aliases.is_empty() {
            let skipped = self.skipped().await?;
            for (path, owner) in &self.owners {
                if skipped.contains_key(path) || report.outcomes.get(path).is_some_and(Result::is_err) { continue; }
                if let Some(project) = &owner.project {
                    if let Err(error) = project.run(&report.aliases).await { self.failure(path, &[], ApplyError::Retry(error), &mut report).await?; }
                }
            }
        }
        report.pending = self.journal.applicationOperations().await.map_err(|e|e.to_string())?.into_iter().filter(|op|self.domains.contains(&op.domain)).map(|op|op.opId).collect();
        report.pending.extend(report.failed.iter().cloned());
        Ok(report)
    }

    pub async fn receipt(&self) -> Result<(SyncReceipt, Vec<String>), String> {
        let mut receipt = self.journal.receipt().await.map_err(|e| e.to_string())?;
        let mut errors = self.prepare().await;
        for source in &self.sources {
            match source.receipt.run().await { Ok((other, failures)) => { receipt.merge(other); errors.extend(failures); }, Err(error) => errors.push(error) }
        }
        Ok((receipt, errors))
    }

    /// Plans the journal page and optional inventory together without decoding unselected payloads.
    pub async fn export(&self, receipt: &SyncReceipt, domains: &[String], limit: usize, mut inventory: Option<&mut (BTreeSet<String>, Vec<String>)>,
        prepare: impl AsyncFnMut(SyncOperation) -> Result<SyncOperation, String>) -> Result<(Vec<SyncOperation>, Vec<String>), String> {
        let budget = crate::SyncOperationStore::DEFAULT_SYNC_PAGE_BYTES;
        let mut operations = self.journal.planOperationsSinceWithInventory(receipt, domains, limit,
            inventory.as_deref_mut().map(|(ids,_)| ids)).await.map_err(|e| e.to_string())?;
        let mut errors = self.prepare().await;
        for source in &self.sources {
            match source.export.run(receipt, domains, limit).await {
                Ok((page, failures)) => {
                    // A short plan already lists every candidate before the shared byte budget.
                    let complete = failures.is_empty() && page.len() < limit;
                    if complete {
                        if let Some((ids, _)) = inventory.as_deref_mut() { ids.extend(page.iter().map(|op| op.id.clone())); }
                    }
                    operations.extend(page);
                    errors.extend(failures);
                    if complete { continue; }
                }
                Err(error) => errors.push(error),
            }
            if let Some((ids,failures)) = inventory.as_deref_mut() {
                match source.inventory.run(receipt,domains).await {
                    Ok((more,errors)) => { ids.extend(more); failures.extend(errors); },
                    Err(error) => failures.push(error),
                }
            }
        }
        let (operations, failures) = crate::SyncOperationStore::readPlannedSyncOperations(operations, limit, budget, prepare).await?;
        errors.extend(failures);
        Ok((operations, errors))
    }

    pub async fn snapshots(&self) -> Result<(Vec<Snapshot>, BTreeSet<String>, Vec<String>), String> {
        let pending = self.pending_owners().await?;
        let mut errors = self.prepare().await;
        let mut snapshots = Vec::new();
        for (path, owner) in &self.owners {
            if let Some(snapshot) = &owner.snapshot {
                match snapshot.run().await { Ok(value) => snapshots.push(value), Err(error) => errors.push(format!("{path}: {error}")) }
            }
        }
        Ok((snapshots, pending, errors))
    }

    /// Only materialized contents decide whether a dataset needs correction.
    pub async fn manifests(&self) -> Result<(Vec<super::Manifest>, BTreeSet<String>, Vec<String>), String> {
        let pending = self.pending_owners().await?;
        let mut errors = self.prepare().await;
        let mut manifests = Vec::new();
        for (path, owner) in &self.owners {
            let Some(read) = &owner.manifest else { continue; };
            let manifest = match read.run().await {
                Ok(manifest) => manifest,
                Err(error) => { errors.push(format!("{path}: {error}")); continue; }
            };
            manifests.push(manifest);
        }
        Ok((manifests,pending,errors))
    }

    pub async fn snapshot(&self, owner: &Owner) -> Result<Snapshot, String> {
        let participant = self.owners.get(&owner.path).ok_or("Unknown transaction owner")?;
        let snapshot = participant.snapshot.as_ref().ok_or("Owner has no snapshot capability")?.run().await?;
        if &snapshot.data.owner != owner { return Err("Owner format/layout is not ready".into()); }
        Ok(snapshot)
    }

    /// Captures the owner's database definition for initialization and snapshot transfer.
    pub async fn snapshot_definition(&self, owner: &Owner) -> Result<Option<serde_json::Value>, String> {
        let participant = self.owners.get(&owner.path).ok_or("Unknown transaction owner")?;
        match &participant.definition {
            Some(capture) => capture.run().await.map(Some),
            None => Ok(None),
        }
    }

    /// Replaces business history with current owner initializations; immutable receipts remain sealed.
    pub async fn reset_transactions(&self) -> Result<usize, String> {
        let originals = self.journal.writeJournal(move |journal| {
            Ok(journal.headers(None)?.into_iter()
                .filter(|record| matches!(record.domain.as_str(), "preferences" | "chat" | "plugin_storage"))
                .map(|record| record.op_id).collect::<Vec<_>>())
        }).await.map_err(|e| e.to_string())?;
        let mut unapplied = self.skipped().await?;
        for operation in self.journal.pendingOperations().await.map_err(|e|e.to_string())? {
            if let Ok(path) = self.target(&operation) { unapplied.entry(path).or_default().push(operation); }
        }
        // Capture every snapshot and definition before changing any owner's history.
        let mut snapshots = Vec::new();
        for owner in self.owners.values() {
            if let Some(capture) = &owner.snapshot {
                let snapshot = capture.run().await?;
                let definition = self.snapshot_definition(&snapshot.data.owner).await?;
                snapshots.push((snapshot, definition));
            }
        }
        for (snapshot, definition) in &snapshots {
            let mut source = snapshot.clone();
            source.covered.extend(unapplied.get(&source.data.owner.path).into_iter().flatten().map(|op|op.opId.clone()));
            if !self.repair_file(&source.data.owner, &snapshot.token()?, &source, None, definition.as_ref()).await? {
                return Err(format!("File changed while resetting transactions: {}", source.data.owner.path));
            }
        }
        self.journal.writeJournal(move |journal| journal.transaction(|tx| super::Journal::retire_ids(tx, originals))).await
            .map_err(|e|e.to_string())?;
        crate::SyncOperationStore::publishSyncMutation();
        Ok(snapshots.len())
    }

    /// Authority, version checks, CAS and verification are shared by every backend.
    pub async fn repair(&self, owner: &Owner, expected: &str, source: &Snapshot) -> Result<bool, String> {
        self.repair_file(owner, expected, source, None, None).await
    }

    /// Applies the shared authority rule and CAS before atomically publishing a replacement.
    pub async fn repair_file(&self, owner: &Owner, expected: &str, source: &Snapshot, file: Option<&str>, definition: Option<&serde_json::Value>) -> Result<bool, String> {
        self.repair_correction(owner, expected, CorrectionFile {
            snapshot: source.clone(), content: file.map(str::to_owned), definition: definition.cloned(), base: None, initialization_encrypted: None,
            #[cfg(feature = "full")]
            reuse: None,
        }).await
    }

    /// Apply a correction under the same pending-work and retirement rules for every owner.
    pub async fn repair_correction(&self, owner: &Owner, expected: &str, correction: CorrectionFile) -> Result<bool, String> {
        self.commit_correction(owner, correction, async move |correction: &mut CorrectionFile| {
            self.replace_snapshot(owner, expected, correction).await
        }).await
    }

    /// A partition repair verifies its authority and resulting root inside the chat transaction.
    #[cfg(feature = "full")]
    pub async fn repair_chat(&self, owner: &Owner, expected: &str, correction: CorrectionFile,
        chat: &crate::sync::SqlChatSyncStore::SqlChatSyncStore) -> Result<bool, String> {
        self.commit_correction(owner, correction, async move |file: &mut CorrectionFile| {
            let plan = file.reuse.as_ref().ok_or("Missing chat partition plan")?;
            chat.repairChatPartitions(expected, &file.snapshot, plan).await
        }).await
    }

    /// Retire covered work only after the owner has committed and verified the correction.
    async fn commit_correction(&self, owner: &Owner, mut correction: CorrectionFile,
        apply: impl AsyncFnOnce(&mut CorrectionFile) -> Result<bool, String>) -> Result<bool, String> {
        if &correction.snapshot.data.owner != owner { return Err("Snapshot owner differs".into()); }
        let source = &correction.snapshot;
        let mut pending = self.journal.pendingOperations().await.map_err(|e|e.to_string())?.into_iter()
            .filter(|operation|self.target(operation).as_ref() == Ok(&owner.path)).collect::<Vec<_>>();
        self.discard_covered(&owner.path,&mut pending).await?;
        if pending.iter().any(|operation|!source.covered.contains(&operation.opId)) {
            return Err("Dataset has uncovered pending transactions".into());
        }
        if !apply(&mut correction).await? { return Ok(false); }
        let source = &correction.snapshot;
        self.journal.retireCoveredOperations(&pending).await.map_err(|e|e.to_string())?;
        let skipped = self.skipped().await?.remove(&owner.path).unwrap_or_default();
        let covered = skipped.into_iter().filter(|operation|source.covered.contains(&operation.opId)).collect::<Vec<_>>();
        self.journal.retireCoveredOperations(&covered).await.map_err(|e|e.to_string())?;
        Ok(true)
    }

    /// Verify a complete snapshot before and after replacing the owner.
    async fn replace_snapshot(&self, owner: &Owner, expected: &str, correction: &mut CorrectionFile) -> Result<bool, String> {
        let source = &mut correction.snapshot;
        let participant = self.owners.get(&owner.path).ok_or("Unknown transaction owner")?;
        let capture = participant.snapshot.as_ref().ok_or("Owner has no snapshot capability")?;
        if !expected.is_empty() {
            let current = capture.run().await?;
            if current.token()? != expected { return Ok(false); }
            #[cfg(feature = "full")]
            if let Some(reuse) = correction.reuse.take() {
                reuse.complete(source, &current)?;
            }
            if current.damage.is_none() {
                if let Ok(content) = (participant.content_summary)(&current) {
                    let local = current.manifest_with_content(content)?;
                    let remote = source.manifest_with_content((participant.content_summary)(source)?)?;
                    if super::compare_manifests(&local, &remote)? == super::Source::Local {
                        return Err("Snapshot source ranks below the local authority".into());
                    }
                }
            }
        }
        let repair = participant.repair.as_ref().ok_or("Owner cannot replace files")?;
        #[cfg(feature = "full")]
        if correction.reuse.is_some() { return Err("SQL partition reuse requires an existing owner".into()); }
        if !repair.run(expected, source, correction.content.as_deref(), correction.definition.as_ref()).await? { return Ok(false); }
        let verified = capture.run().await?;
        if verified.damage.is_some() || verified.data != source.data { return Err("Snapshot verification failed after replacement".into()); }
        Ok(true)
    }
}
