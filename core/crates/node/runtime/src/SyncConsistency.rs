//! Final materialized-content correction also seals originals that cannot be replayed.
use super::*;
use operit_store::Transaction::{compare_manifests, digest, Manifest, Source};
use operit_store::RuntimeFileSyncStore::{FileCorrectionReference, SnapshotSource};
use operit_store::SyncOperationStore::SyncReceipt;

/// A stale comparison has no verdict on the contents of the next exchange.
#[derive(PartialEq, Eq)]
pub(super) enum Consistency {
    Complete,
    Stale,
    Unresolved,
}

impl Consistency {
    /// Keep handoffs and outstanding repair evidence in the current pass.
    pub(super) fn canDefer(&self, force: bool, urgent: bool, clean: bool) -> bool {
        *self == Self::Stale && !force && !urgent && clean
    }
}

#[derive(Deserialize)]
struct Report {
    manifests: Vec<Manifest>,
    boundary: String,
    #[serde(default)]
    errors: Vec<String>,
    #[serde(default)]
    pendingOwners: BTreeSet<String>,
    #[serde(default)]
    skipped: BTreeMap<String, BTreeSet<String>>,
}

impl SpacePersistenceSyncService {
    async fn consistencyReports(&self, target: &str) -> Result<(Report, Report), String> {
        let (remote, local) = tokio::join!(
            biased;
            self.callSide(target, false, PeerSyncMethod::SyncConsistency, Value::Null),
            self.callSide(target, true, PeerSyncMethod::SyncConsistency, Value::Null),
        );
        Ok((local?, remote?))
    }

    /// Structural damage selects the complete peer; every correction is verified before completion.
    pub(super) async fn synchronizeConsistency(
        &self,
        target: &str,
        (localClock, remoteClock): (&Value, &Value),
        failed: &mut BTreeMap<String, BTreeSet<String>>,
    ) -> Result<Consistency, String> {
        let startedAt = currentTimeMillis();
        let (local, remote) = self.consistencyReports(target).await?;
        let localReceipt = SyncReceipt::deserialize(localClock).map_err(|e| e.to_string())?;
        let remoteReceipt = SyncReceipt::deserialize(remoteClock).map_err(|e| e.to_string())?;
        if !reportsAtExchange(&local, &remote, &localReceipt, &remoteReceipt)? {
            operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!("sync_consistency.recapture target={target} stage=exchange_boundary"));
            return Ok(Consistency::Stale);
        }
        let plans = correctionPlans(&local, &remote, failed)?;
        let correctionCount = plans.len();
        for (a, b, choice) in plans {
            let source = if choice == Source::Local { a } else { b }.expect("source exists");
            let reason = match (a, b) {
                (None, Some(_)) => "local-missing",
                (Some(_), None) => "remote-missing",
                _ if a.is_some_and(|m|m.damaged) || b.is_some_and(|m|m.damaged) => "damaged",
                _ if a.map(|m| &m.restoration) != b.map(|m| &m.restoration) => "restored-baseline",
                (Some(a), Some(b)) if a.digest == b.digest =>
                    replayReason(&source.owner.path, &local, &remote, failed),
                _ if a.map(|m|m.contentBytes) != b.map(|m|m.contentBytes) => "content-size",
                _ if a.and_then(|m|m.revision.as_ref()) == b.and_then(|m|m.revision.as_ref()) => "equal-revision-drift",
                _ => "revision-drift",
            };
            let digest = |m: Option<&operit_store::Transaction::Manifest>| m.map(|m|
                format!("{}{}", m.digest.get(..12).unwrap_or(&m.digest), if m.damaged {":damaged"} else {""}))
                .unwrap_or_else(|| "missing".to_string());
            operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!(
                "sync_consistency.correct target={target} mode=snapshot owner={} reason={reason} source={choice:?} localDigest={} remoteDigest={} localContentBytes={:?} remoteContentBytes={:?} damaged={} localRevision={:?} remoteRevision={:?}",
                source.owner.path, digest(a), digest(b), a.map(|m|m.contentBytes), b.map(|m|m.contentBytes), a.is_some_and(|m|m.damaged) || b.is_some_and(|m|m.damaged), a.and_then(|m|m.revision.as_ref()), b.and_then(|m|m.revision.as_ref())));
            let correction: Result<bool, String> = async {
                let other = if choice == Source::Local { b } else { a };
                let current = |manifest: &Manifest| SnapshotSource::Current {
                    owner: manifest.owner.clone(), token: manifest.token.clone(),
                };
                let (body, superseded) = self.prepareSnapshot(target, choice == Source::Local,
                    &current(source), other.map(current).as_ref()).await?;
                self.synchronizeBlobReferences(target, vec![body.clone()], &BTreeMap::new()).await?;
                let reference = FileCorrectionReference {
                    source: body, superseded,
                    skipped: local.skipped.get(&source.owner.path).into_iter().chain(remote.skipped.get(&source.owner.path)).chain(failed.get(&source.owner.path))
                        .flat_map(|ids|ids.iter().cloned()).collect(),
                };
                for local in [choice != Source::Local, choice == Source::Local] {
                    if !self.storageReplicationAllowed(target)? { return Err("Storage replication authorization changed".into()); }
                    let destination = if local { a } else { b };
                    let args = json!({"owner":source.owner,"expected":destination.map_or("", |m|m.token.as_str()),"reference":reference});
                    if !self.callSide::<bool>(target, local, PeerSyncMethod::SyncRepairSnapshot, args).await? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }.await;
            match correction {
                Ok(true) => { failed.remove(&source.owner.path); operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!(
                    "sync_consistency.applied target={target} mode=snapshot owner={} source={choice:?}", source.owner.path)); },
                Ok(false) => {
                    operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!("sync_consistency.recapture target={target} owner={} stage=replace", source.owner.path));
                    return Ok(Consistency::Stale);
                },
                Err(error) if snapshotChanged(&error) => {
                    operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!("sync_consistency.recapture target={target} owner={} stage=export", source.owner.path));
                    return Ok(Consistency::Stale);
                },
                Err(error) => return Err(error),
            }
        }
        // Only repairs invalidate the already verified content reports.
        let complete = if correctionCount == 0 {
            checkOwnerErrors(&local, &remote)?;
            true
        } else {
            let (latest_local, latest_remote) = self.consistencyReports(target).await?;
            verifyReports(&latest_local, &latest_remote)?
        };
        operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!(
            "sync_consistency.done target={target} mode=snapshot corrections={correctionCount} complete={complete} elapsedMs={}", currentTimeMillis() - startedAt));
        Ok(if complete { Consistency::Complete } else { Consistency::Unresolved })
    }

    /// Exchange receiver partitions and resolve the exact body for the caller's transfer batch.
    async fn prepareSnapshot(&self, target: &str, local: bool, source: &SnapshotSource,
        receiver: Option<&SnapshotSource>) -> Result<(RuntimeFileSyncReference, Option<RuntimeFileSyncReference>), String> {
        let coverage: Option<RuntimeFileSyncReference> = match receiver {
            None => None,
            Some(peer) => self.callSide(target, !local, PeerSyncMethod::SyncReadCoverage, json!({"source":peer})).await?,
        };
        if let Some(base) = &coverage {
            self.synchronizeBlobReferences(target, vec![base.clone()], &BTreeMap::new()).await?;
        } else if matches!(receiver, Some(SnapshotSource::Current { .. })) {
            return Err("Missing correction coverage".into());
        }
        let body: RuntimeFileSyncReference = self.callSide(target, local, PeerSyncMethod::SyncReadSnapshot,
            json!({"source":source, "superseded":coverage})).await?;
        let (path, kind) = match source {
            SnapshotSource::Current { owner, .. } => (&owner.path, "correction"),
            SnapshotSource::Initialization { operation } => (&operation.entityId, "initialization"),
        };
        operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!(
            "sync_consistency.snapshot target={target} owner={path} kind={kind} localSource={local} coverageBytes={} bytes={} hash={}",
            coverage.as_ref().map_or(0, |r| r.size), body.size, body.contentHash));
        Ok((body, coverage))
    }

    /// Stage a partition delta immediately. A full immutable original travels with its page.
    pub(super) async fn prepareInitialization(&self, target: &str, local: bool,
        operation: &SyncOperation, original: &RuntimeFileSyncReference) -> Result<bool, String> {
        if self.blobPresence(target, std::slice::from_ref(original), !local).await?.remove(0)? {
            return Ok(false);
        }
        let source = SnapshotSource::Initialization { operation: operation.clone() };
        let (delta, coverage) = self.prepareSnapshot(target, local, &source, Some(&source)).await?;
        if let Some(coverage) = coverage {
            self.synchronizeBlobReferences(target, vec![delta.clone()], &BTreeMap::new()).await?;
            self.callSide::<()>(target, !local, PeerSyncMethod::SyncStageInitialization,
                json!({"operation":operation,"coverage":coverage,"delta":delta})).await?;
            return Ok(false);
        }
        if &delta != original { return Err("Full SQL initialization reference changed".into()); }
        Ok(true)
    }

}

/// Matching content can still need a repair to seal unresolved originals.
fn replayReason(path: &str, local: &Report, remote: &Report,
    failed: &BTreeMap<String, BTreeSet<String>>) -> &'static str {
    if failed.contains_key(path) { "failed-original" }
    else if local.pendingOwners.contains(path) || remote.pendingOwners.contains(path) { "pending-owner" }
    else { "skipped-original" }
}

/// Application errors cross the RPC boundary as strings; only these exact retry reasons are quiet.
fn snapshotChanged(error: &str) -> bool {
    let reason = error.lines().next().unwrap_or_default();
    ["Snapshot changed; synchronize again", "File changed before export"].iter()
        .any(|message| reason == *message || reason.ends_with(&format!(": {message}")))
}

/// Each peer must still be at its own empty-export boundary. Their histories may differ.
fn reportsAtExchange(local: &Report, remote: &Report, local_receipt: &SyncReceipt, remote_receipt: &SyncReceipt) -> Result<bool, String> {
    Ok(local.boundary == digest(local_receipt)? && remote.boundary == digest(remote_receipt)?)
}

/// The union of inventories includes files that exist on only one endpoint.
fn correctionPlans<'a>(local: &'a Report, remote: &'a Report, failed: &BTreeMap<String, BTreeSet<String>>) -> Result<Vec<(Option<&'a Manifest>, Option<&'a Manifest>, Source)>, String> {
    let mut files = BTreeMap::new();
    for manifest in &local.manifests { files.entry((&manifest.owner.path,&manifest.owner.backend)).or_insert((None,None)).0 = Some(manifest); }
    for manifest in &remote.manifests { files.entry((&manifest.owner.path,&manifest.owner.backend)).or_insert((None,None)).1 = Some(manifest); }
    for path in failed.keys().chain(&local.pendingOwners).chain(&remote.pendingOwners).chain(local.skipped.keys()).chain(remote.skipped.keys()) {
        if !files.keys().any(|(owner,_)| *owner == path) {
            operit_util::AppLogger::AppLogger::e("CoreSyncTrace", &format!(
                "sync_consistency.missing_owner path={path} failed={} localPending={} remotePending={} localSkipped={} remoteSkipped={} localManifest={} remoteManifest={}",
                failed.contains_key(path), local.pendingOwners.contains(path), remote.pendingOwners.contains(path),
                local.skipped.contains_key(path), remote.skipped.contains_key(path),
                local.manifests.iter().any(|manifest|manifest.owner.path==*path),
                remote.manifests.iter().any(|manifest|manifest.owner.path==*path)));
            return Err(format!("No complete synchronized file for failed owner: {path}"));
        }
    }
    let mut plans = Vec::new();
    for ((path,_),(a,b)) in files {
        let choice = match (a,b) {
            (Some(a),Some(b)) => compare_manifests(a,b)?,
            (Some(_),None) => Source::Local,
            (None,Some(_)) => Source::Remote,
            _ => unreachable!(),
        };
        let choice = if choice == Source::Equal && (failed.contains_key(path) || local.pendingOwners.contains(path) || remote.pendingOwners.contains(path) || local.skipped.contains_key(path) || remote.skipped.contains_key(path)) {
            let (a,b) = (a.expect("equal files exist"),b.expect("equal files exist"));
            if (a.contentBytes,&a.revision,&a.node) >= (b.contentBytes,&b.revision,&b.node) { Source::Local } else { Source::Remote }
        } else { choice };
        if choice != Source::Equal { plans.push((a,b,choice)); }
    }
    Ok(plans)
}

/// Completion requires equal synchronized contents; data failures are never deferred.
fn checkOwnerErrors(local: &Report, remote: &Report) -> Result<(), String> {
    if !local.errors.is_empty() || !remote.errors.is_empty() {
        return Err(format!("Consistency check has owner errors: local={:?}; remote={:?}", local.errors, remote.errors));
    }
    Ok(())
}

/// Recompute plans only for new reports captured after corrections.
fn verifyReports(local: &Report, remote: &Report) -> Result<bool, String> {
    checkOwnerErrors(local, remote)?;
    Ok(correctionPlans(local,remote,&BTreeMap::new())?.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_store::Transaction::{Backend, Data, Owner, Snapshot};

    /// Constructs one complete file inventory independently of its replay state.
    fn report(node: &str, path: &str, value: u64) -> Report {
        let mut data = Data::empty(Owner { backend: Backend::DataStore, path: path.into(), format: 1, layout: 1 });
        data.values.insert("value".into(), json!(value));
        let snapshot = Snapshot { damage: None, node: node.into(), data, covered: BTreeSet::new(), generation: 0 };
        Report { manifests: vec![snapshot.manifest().unwrap()], boundary: Default::default(), errors: vec![],
            pendingOwners: BTreeSet::new(), skipped: BTreeMap::new() }
    }

    /// Damaged state retains a CAS token but cannot become the authority, even with a newer revision.
    #[test]
    fn damaged_files_are_corrected_from_the_complete_peer() {
        let healthy = report("a", "database", 1);
        let mut damaged = report("z", "database", 2);
        damaged.manifests[0].damaged = true;
        damaged.manifests[0].contentBytes = u64::MAX;
        damaged.manifests[0].revision = Some(operit_store::Transaction::Revision {
            createdAt: 999, originDeviceId: "z".into(), sequence: 1 });
        for (a,b,choice) in [(&healthy,&damaged,Source::Local),(&damaged,&healthy,Source::Remote)] {
            let plans = correctionPlans(a,b,&BTreeMap::new()).unwrap();
            assert_eq!(plans.len(),1);
            assert_eq!(plans[0].2,choice);
            assert!(!verifyReports(a,b).unwrap());
        }
        assert!(verifyReports(&damaged,&damaged).is_err());
        assert!(verifyReports(&healthy,&healthy).unwrap());
    }

    /// The fuller older file wins in either coordinator direction, independently for each owner.
    #[test]
    fn correction_prefers_more_content_before_business_revision() {
        let mut phone = report("a", "models", 123456);
        let mut desktop = report("z", "models", 1);
        desktop.manifests[0].revision = Some(operit_store::Transaction::Revision {
            createdAt: 999, originDeviceId: "z".into(), sequence: 1 });
        assert!(phone.manifests[0].contentBytes > desktop.manifests[0].contentBytes);
        phone.manifests.push(report("a", "chats", 1).manifests.remove(0));
        desktop.manifests.push(report("z", "chats", 123456).manifests.remove(0));
        for (local, remote, choices) in [(&phone, &desktop, [Source::Remote, Source::Local]),
            (&desktop, &phone, [Source::Local, Source::Remote])] {
            let plans = correctionPlans(local, remote, &BTreeMap::new()).unwrap();
            assert_eq!(plans.iter().map(|(_,_,choice)| *choice).collect::<Vec<_>>(), choices);
        }
        let manifest = &phone.manifests[0];
        let wire = serde_json::to_value(manifest).unwrap();
        assert_eq!(serde_json::from_value::<Manifest>(wire.clone()).unwrap(), *manifest);
        let mut obsolete = wire;
        obsolete.as_object_mut().unwrap().remove("contentBytes");
        assert!(serde_json::from_value::<Manifest>(obsolete).is_err());
    }

    /// Missing files, unequal contents and skipped originals all require complete-file correction.
    #[test]
    fn correction_covers_the_union_of_files_and_seals_skipped_history() {
        let mut local = report("a", "local", 1);
        let mut remote = report("b", "remote", 2);
        assert_eq!(correctionPlans(&local,&remote,&BTreeMap::new()).unwrap().len(),2);
        assert!(!verifyReports(&local,&remote).unwrap());
        remote.manifests = local.manifests.clone();
        assert!(correctionPlans(&local,&remote,&BTreeMap::new()).unwrap().is_empty());
        local.manifests[0].token = "different replay state".into();
        assert!(verifyReports(&local,&remote).unwrap());
        local.skipped.insert("local".into(), BTreeSet::from(["broken:1".into()]));
        assert_eq!(replayReason("local", &local, &remote, &BTreeMap::new()), "skipped-original");
        assert_eq!(replayReason("local", &remote, &remote, &local.skipped), "failed-original");
        local.manifests.push(report("a", "healthy-chat", 1).manifests.remove(0));
        remote.manifests.push(local.manifests[1].clone());
        assert_eq!(correctionPlans(&local,&remote,&BTreeMap::new()).unwrap().len(),1,"only the failed owner needs a new baseline");
        assert_eq!(correctionPlans(&remote,&remote,&local.skipped).unwrap().len(),1,"transport failures seal only their explicit owner");
        assert!(!verifyReports(&local,&remote).unwrap());
        local.skipped.clear();
        remote.pendingOwners.insert("local".into());
        assert_eq!(replayReason("local", &local, &remote, &BTreeMap::new()), "pending-owner");
        assert_eq!(correctionPlans(&local,&remote,&BTreeMap::new()).unwrap().len(),1);
        assert!(!verifyReports(&local,&remote).unwrap());
        remote.pendingOwners.clear();
        remote.errors.push("unreadable storage".into());
        assert!(verifyReports(&local,&remote).unwrap_err().contains("unreadable storage"));
    }

    /// Concurrent writes resume incremental exchange in the current pass before choosing an authority.
    #[test]
    fn comparison_uses_each_peers_own_export_boundary() {
        let mut local = report("a", "file", 1);
        let mut remote = report("b", "file", 1);
        let localClock = json!({"ranges": {"a": [[17, 17]]}, "stateSummary": "digest:a"});
        let remoteClock = json!({"ranges": {"b": [[29, 29]]}, "pendingBlobs": []});
        validateSyncReceipt(&localClock, "local").unwrap();
        validateSyncReceipt(&remoteClock, "remote").unwrap();
        let mut a = SyncReceipt::deserialize(&localClock).unwrap();
        let b = SyncReceipt::deserialize(&remoteClock).unwrap();
        local.boundary = digest(&a).unwrap(); remote.boundary = digest(&b).unwrap();
        assert!(reportsAtExchange(&local,&remote,&a,&b).unwrap());
        assert!(!reportsAtExchange(&local,&remote,&b,&a).unwrap());
        a.observe("new",1);
        assert!(!reportsAtExchange(&local,&remote,&a,&b).unwrap());
    }

    /// Only stale background comparisons without outstanding failures may yield.
    #[test]
    fn stale_comparisons_yield_only_for_clean_background_work() {
        assert!(Consistency::Stale.canDefer(false, false, true));
        assert!(!Consistency::Stale.canDefer(true, false, true));
        assert!(!Consistency::Stale.canDefer(false, true, true));
        assert!(!Consistency::Stale.canDefer(false, false, false));
        assert!(!Consistency::Unresolved.canDefer(false, false, true));
        assert!(!Consistency::Complete.canDefer(false, false, true));
    }

    /// Only exact snapshot races restart the current exchange; corruption remains an explicit failure.
    #[test]
    fn snapshot_races_are_distinct_from_storage_errors() {
        for reason in ["Snapshot changed; synchronize again", "File changed before export"] {
            assert!(snapshotChanged(reason));
            assert!(snapshotChanged(&format!("remote: COMMAND_ERROR: {reason}\nRust error location: test.rs:1")));
        }
        for error in ["database is corrupt", "permission denied", "Snapshot verification failed after replacement"] {
            assert!(!snapshotChanged(error));
        }
    }

}
