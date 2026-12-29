use super::*;

/// Counts delivered calls for one synchronization method.
fn synchronizedMethodCount(peer: &ApprovalMeshPeer, method: &str) -> usize {
    peer.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, name)| name == method)
        .count()
}

/// Every RPC that only a full synchronization pass issues. Cheap clock probes
/// and bounded pairing headers are excluded: idle cycles keep probing metadata,
/// but must not repeat any authority export or business exchange.
fn fullPassMarkers(peer: &ApprovalMeshPeer) -> usize {
    [
        "snapshot",
        "snapshotControlPage",
        "observeSpaceSnapshot",
        "exchange",
        "protocol",
        "deviceSpace",
        "syncOperationsSince",
        "syncApplyOperations",
    ]
    .iter()
    .map(|method| synchronizedMethodCount(peer, method))
    .sum()
}

/// Creates an observer over the fixture's authoritative stores.
fn idleObserver(
    router: &CoreNodeRouter,
) -> crate::SpacePersistenceSyncService::SpacePersistenceSyncService {
    crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
        router.localCore.clone(),
        router.clone(),
        router.spaceStore.clone(),
    )
}

/// A minimal application for gate tests: serves the synchronization methods
/// from the node's real Space stores so both legs of a business pass run
/// against genuine state, while everything else stays unsupported.
struct GateTestApplicationClient {
    control: operit_store::NetworkControlStore::NetworkControlStore,
    storage: Arc<dyn operit_host_api::RuntimeStorageHost>,
    pendingFailure: Arc<std::sync::atomic::AtomicBool>,
}

impl GateTestApplicationClient {
    /// Reports a recoverable plugin failure independently of the control journal.
    fn gateErrors(&self) -> Vec<&'static str> {
        if self
            .pendingFailure
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            vec!["plugin database is unavailable"]
        } else {
            Vec::new()
        }
    }

    /// Uses the production boundary for both probe and final receipt acknowledgements.
    fn gateSummary(&self) -> Result<String,String> {
        operit_store::SyncOperationStore::SyncOperationStore::new(self.storage.clone(),operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH)
            .synchronizationSummary(Ok(operit_store::SyncOperationStore::SyncClock::empty())).map_err(|e|e.to_string())
    }

    /// Returns exact receipt intervals for the gate fixture.
    fn gateClock(&self) -> Result<operit_store::SyncOperationStore::SyncReceipt, String> {
        let mut clock = operit_store::SyncOperationStore::SyncReceipt::default();
        for operation in self.control.currentSpaceOperations()? {
            clock.observe(&operation.originDeviceId, operation.sequence);
        }
        Ok(clock)
    }
}

#[async_trait(?Send)]
impl operit_link::CoreLinkSharedClient for GateTestApplicationClient {
    async fn call(&self, request: operit_link::CoreCallRequest) -> operit_link::CoreCallResponse {
        let result = (|| -> Result<operit_link::CoreValue, String> {
            match request.methodName.as_str() {
                "coreVersion" => operit_link::toCoreValue(
                    serde_json::json!(env!("CARGO_PKG_VERSION")),
                )
                .map_err(|error| error.to_string()),
                // Match the generated application dispatcher on both sides of the routed call.
                "syncClock" => operit_rslink_runtime::to_core_reply_value(
                    serde_json::json!({"ranges":self.gateClock()?.ranges, "stateSummary":format!("digest:{}",self.gateSummary()?), "pending":0, "pendingBlobs":[], "errors":self.gateErrors()}),
                )
                .map_err(|error| error.to_string()),
                "syncConsistency" => operit_link::toCoreValue(
                    serde_json::json!({"manifests":[], "errors":self.gateErrors(), "pendingOwners":[], "boundary":operit_store::Transaction::digest(&self.gateClock()?)?}),
                ).map_err(|error| error.to_string()),
                "syncClockDigest" => operit_link::toCoreValue(serde_json::json!({
                    "digest": self.gateSummary()?,
                }))
                .map_err(|error| error.to_string()),
                "syncOperationsSince" => {
                    let args: serde_json::Value = operit_link::fromCoreValue(request.args)
                        .map_err(|error| error.to_string())?;
                    let clock: operit_store::SyncOperationStore::SyncReceipt =
                        serde_json::from_value(args.get("clock").cloned().unwrap_or_default())
                            .map_err(|error| error.to_string())?;
                    let limit = args
                        .get("limit")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(512) as usize;
                    let operations: Vec<
                        operit_store::SyncOperationStore::SyncOperation,
                    > = self
                        .control
                        .currentSpaceOperations()?
                        .into_iter()
                        .filter(|operation| {
                            !operit_store::SyncOperationStore::SyncOperationKnowledge::containsSequence(
                                &clock, &operation.originDeviceId, operation.sequence,
                            )
                        })
                        .collect();
                    let covered = args["clock"]["handoff"] == true && operations.len() <= limit;
                    let remaining = (args["clock"]["includeProgress"] == true && self.gateErrors().is_empty())
                        .then_some(operations.len());
                    let page = operations.into_iter().take(limit).collect::<Vec<_>>();
                    operit_link::toCoreValue(
                        serde_json::json!({"operations":page, "remaining":remaining, "inventoryCovered":covered, "errors":self.gateErrors(), "failedDomains":if self.gateErrors().is_empty() { vec![] } else { vec!["plugin_storage"] }}),
                    )
                    .map_err(|error| error.to_string())
                }
                "syncApplyOperations" => {
                    // The generated dispatch passes the named `operations`
                    // parameter, exactly like the real application receives it.
                    let args: serde_json::Value = operit_link::fromCoreValue(request.args)
                        .map_err(|error| error.to_string())?;
                    let operations: Vec<
                        operit_store::SyncOperationStore::SyncOperation,
                    > = serde_json::from_value(args["operations"].clone()).map_err(|error| {
                        format!(
                            "operations shape {}: {error}",
                            serde_json::to_string(&args).unwrap_or_default()
                        )
                    })?;
                    let mut applied = 0_usize;
                    for operation in &operations {
                        self.control.applySyncedOperation(operation)?;
                        applied += 1;
                    }
                    operit_link::toCoreValue(
                        serde_json::json!({ "applied": applied, "pending":0, "errors":self.gateErrors() }),
                    )
                    .map_err(|error| error.to_string())
                }
                other => Err(format!(
                    "gate test application does not implement {other}"
                )),
            }
        })();
        let servedMethod = request.methodName.clone();
        operit_link::CoreCallResponse {
            requestId: request.requestId,
            result: result.map_err(|error| {
                operit_link::CoreLinkError::internal(format!("{servedMethod}: {error}"))
            }),
        }
    }

    async fn watchSnapshot(
        &self,
        _request: operit_link::CoreWatchRequest,
    ) -> Result<operit_link::CoreEvent, operit_link::CoreLinkError> {
        Err(operit_link::CoreLinkError::internal(
            "gate test application has no watch",
        ))
    }

    async fn watch(
        &self,
        _request: operit_link::CoreWatchRequest,
    ) -> Result<operit_link::CoreEventStream, operit_link::CoreLinkError> {
        Err(operit_link::CoreLinkError::internal(
            "gate test application has no watch",
        ))
    }

    /// Rejects inputs because the synchronization gate fixture serves only calls.
    async fn openPush(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
        Err(operit_link::CoreLinkError::methodNotFound(
            &request.methodName,
        ))
    }
}

/// Installs the control journal application used by fixtures that exchange replication calls.
pub(super) fn installControlSyncTestApplication(router: &mut CoreNodeRouter) {
    let control = router.networkControlStore.clone();
    router.installTestApplicationClient(Arc::new(GateTestApplicationClient {
        control,
        storage: router.localCore.runtimeStorageHost(),
        pendingFailure: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    }));
}

/// Builds a two-node authorized Space whose routers carry the minimal gate
/// application, so full passes run their business leg against real stores.
fn gateMesh(
    prefix: &str,
) -> (
    Vec<CoreNodeRouter>,
    Vec<RuntimeRemoteLinkService>,
    Vec<Arc<ApprovalMeshPeer>>,
    Arc<std::sync::atomic::AtomicBool>,
) {
    let services = (0..2)
        .map(|index| approvalService(&format!("{prefix}-{}",1-index)))
        .collect::<Vec<_>>();
    let mut routers = services
        .iter()
        .map(|(router, _)| router.clone())
        .collect::<Vec<_>>();
    let pendingFailure = Arc::new(std::sync::atomic::AtomicBool::new(false));
    for (index, router) in routers.iter_mut().enumerate() {
        if index == 0 {
            let control = router.networkControlStore.clone();
            router.installTestApplicationClient(Arc::new(GateTestApplicationClient {
                control,
                storage: router.localCore.runtimeStorageHost(),
                pendingFailure: pendingFailure.clone(),
            }));
        } else {
            installControlSyncTestApplication(router);
        }
    }
    let access = services
        .iter()
        .map(|(_, service)| service.clone())
        .collect::<Vec<_>>();
    mergedChainFixture(&routers.iter().collect::<Vec<_>>());
    let peers = routers
        .iter()
        .map(|router| ApprovalMeshPeer::new(router.localNodeId()))
        .collect::<Vec<_>>();
    for (a, b) in [(0_usize, 1_usize)] {
        peers[a].link(&routers[b]);
        peers[b].link(&routers[a]);
    }
    for (router, peer) in routers.iter().zip(&peers) {
        router
            .installNodeServices(NodeServices::new(peer.clone()))
            .unwrap();
    }
    publishRevocationFixtureAdjacency(&routers, &peers);
    (routers, access, peers, pendingFailure)
}

/// Verifies the change-gated synchronization floor: after one converging pass,
/// idle cycles only probe the remote clock, one remote authority change costs
/// exactly one more full pass, and the following cycles idle again.
#[tokio::test]
async fn idle_cycles_probe_clocks_without_repeating_full_exchanges() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _pendingFailure) = gateMesh("sync-idle");
    let observer = idleObserver(&routers[1]);

    // The first pass converges with the remote and seeds the clock baseline.
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(synchronizedMethodCount(&peers[1], "syncConsistency"), 1,
        "matching final contents need one full scan; only repairs require another scan");
    let markersAfterFirstPass = fullPassMarkers(&peers[1]);
    let probesAfterFirstPass = synchronizedMethodCount(&peers[1], "syncClockDigest");
    let fullClockCallsAfterFirstPass = synchronizedMethodCount(&peers[1], "syncClock");
    assert!(
        markersAfterFirstPass > 0,
        "the first pass must run the full exchanges"
    );
    assert!(
        probesAfterFirstPass > 0,
        "the settled gate must probe with the compact digest"
    );

    // Idle cycles only probe: no full-exchange RPC is repeated.
    observer.synchronizeOnce().await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(
        fullPassMarkers(&peers[1]),
        markersAfterFirstPass,
        "idle cycles must not repeat full-exchange calls"
    );
    assert!(
        synchronizedMethodCount(&peers[1], "syncClockDigest") > probesAfterFirstPass,
        "idle cycles keep probing the remote clock"
    );
    assert_eq!(
        synchronizedMethodCount(&peers[1], "syncClock"),
        fullClockCallsAfterFirstPass,
        "idle probes must not move the complete per-entity clock"
    );

    // Reconstructing a facade must not construct a second worker or discard
    // the settled gate. Frequent small syncs stay silent at the proxy boundary.
    let reopened = idleObserver(&routers[1]);
    reopened.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), markersAfterFirstPass);
    assert!(access[1].spaceSyncProgressFlow().value().is_empty());

    // A remote authority change moves the remote clock: the next cycle runs a
    // full pass and the operation is applied locally.
    let operationsBefore = routers[1]
        .networkControlStore
        .currentSpaceOperations()
        .unwrap()
        .len();
    access[0]
        .updateDeviceSpacePolicy("sync.idle.probe".into(), "v2".into())
        .unwrap();
    observer.synchronizeOnce().await.unwrap();
    assert!(
        fullPassMarkers(&peers[1]) > markersAfterFirstPass,
        "a detected remote change must run a full pass"
    );
    assert_eq!(
        routers[1]
            .networkControlStore
            .currentSpaceOperations()
            .unwrap()
            .len(),
        operationsBefore + 1,
        "the changed authority operation must arrive exactly once"
    );

    // And the Space returns to idling afterwards.
    let markersAfterChangePass = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), markersAfterChangePass);

    // A delayed small exchange remains silent through completion.
    let reopenedFacade = RuntimeRemoteLinkService::newWithRouter(
        (*routers[1].localCore).clone(),
        routers[1].clone(),
    );
    let progress = reopenedFacade.spaceSyncProgressFlow();
    access[0]
        .updateDeviceSpacePolicy("sync.small.incremental".into(), "v1".into())
        .unwrap();
    let (arrived, resume) = peers[1].pauseResponse("syncApplyOperations");
    let (result, ()) = tokio::join!(observer.synchronizeOnce(), async {
        arrived.await.unwrap();
        assert!(
            progress.value().is_empty(),
            "a new incremental exchange starts silently"
        );
        tokio::time::sleep(Duration::from_millis(3_100)).await;
        assert!(
            progress.value().is_empty(),
            "a small exchange remains silent even when delayed"
        );
        resume.send(()).unwrap();
    });
    result.unwrap();
    assert!(
        progress.value().is_empty(),
        "small completed exchanges remain silent"
    );
}

/// Admitted peers exchange and verify contents without a separate receipt protocol.
#[tokio::test]
async fn the_unified_protocol_admits_receipts_without_secondary_versions() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _) = gateMesh("sync-unified-protocol");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert!(
        synchronizedMethodCount(&peers[1], "syncConsistency") > 0,
        "unified protocol admission must still require content verification"
    );
    assert!(observer.progressFlow().value().is_empty());
}

/// A malformed reply must stop the exchange before repair without scheduling a network retry.
#[tokio::test]
async fn invalid_receipt_stops_exchange_without_network_backoff() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _, peers, _) = gateMesh("sync-invalid-receipt");
    let observer = idleObserver(&routers[1]);
    peers[1].faults.lock().unwrap().insert("syncClock".into(), CallFault::DropReceiptRanges);
    let error = observer.synchronizeOnce().await.unwrap_err();
    assert!(error.contains("PEER_SYNC_RECEIPT_INVALID"), "{error}");
    assert_eq!(synchronizedMethodCount(&peers[1], "syncOperationsSince"), 0);
    assert_eq!(synchronizedMethodCount(&peers[1], "syncConsistency"), 0);
    let progress = observer.progressFlow().value();
    assert_eq!(progress.len(), 1);
    assert_eq!(progress[0].retryAt, None);
}

/// Verifies a failed pass arms the exponential backoff: the immediate retry is
/// suppressed, a pass whose backoff elapsed retries and converges, and the
/// Space returns to idling afterwards.
#[tokio::test]
async fn a_failed_pass_backs_off_before_retrying_the_full_exchange() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _pendingFailure) = gateMesh("sync-backoff");
    let observer = idleObserver(&routers[1]);

    // One-shot fault: the authority page is lost during the member pass.
    // The cycle must fail and arm backoff without switching protocols.
    peers[1]
        .faults
        .lock()
        .unwrap()
        .insert("snapshotControlPage".into(), CallFault::BeforeDelivery);
    assert!(
        observer.synchronizeOnce().await.is_err(),
        "the failed authority page must fail the cycle"
    );
    let markersAfterFailure = fullPassMarkers(&peers[1]);
    assert_eq!(
        synchronizedMethodCount(&peers[1], "syncApplyOperations"),
        0,
        "failed authority validation must stop business replication in the same cycle"
    );

    // The immediate retry is suppressed by the failure backoff.
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(
        fullPassMarkers(&peers[1]),
        markersAfterFailure,
        "the backoff must suppress the next full pass"
    );

    // Once the backoff elapses the pass retries and converges.
    observer.testExpirePeerSyncBackoff(&routers[0].localNodeId());
    observer.synchronizeOnce().await.unwrap();
    assert!(
        fullPassMarkers(&peers[1]) > markersAfterFailure,
        "the expired backoff must allow the retry"
    );

    // Converged again: cycles idle.
    let markersAfterRetry = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), markersAfterRetry);
}

/// The receiver has committed, but the caller has no confirmation. A real
/// disconnect/reconnect must initiate verification without waiting out backoff.
#[tokio::test]
async fn reconnect_after_a_lost_apply_response_rechecks_and_then_idles() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _) = gateMesh("sync-reconnect");
    let observer = idleObserver(&routers[1]);
    let target = routers[0].localNodeId();
    peers[1].failNext("syncApplyOperations", true);
    // Introduce a real original after projection so the business page is not
    // an empty replay. Both directions run despite the lost response.
    let (arrived, release) = peers[1].pauseResponse("syncClock");
    let (result, operation) = tokio::join!(observer.synchronizeOnce(), async {
        arrived.await.unwrap();
        let operation = routers[0].networkControlStore.updatePolicy("sync.reconnect".into(), "v1".into()).unwrap();
        release.send(()).unwrap();
        operation
    });
    assert!(result.is_err());
    let copies = || routers[1].networkControlStore.currentSpaceOperations().unwrap()
        .iter().filter(|op| op.opId == operation.opId).count();
    assert_eq!(copies(), 1);
    let before = synchronizedMethodCount(&peers[1], "syncApplyOperations");
    assert!(before > 0);
    peers[1].disconnectPeer(&target).await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(synchronizedMethodCount(&peers[1], "syncApplyOperations"), before);
    peers[1].link(&routers[0]);
    observer.synchronizeOnce().await.unwrap();
    assert!(synchronizedMethodCount(&peers[1], "syncConsistency") > 0);
    assert_eq!(copies(), 1);
    assert!(observer.progressFlow().value().is_empty());
    let settled = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), settled);
}

#[tokio::test]
async fn cancelled_forced_pass_rechecks_even_when_clocks_are_unchanged() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _) = gateMesh("sync-cancel");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    let (arrived, release) = peers[1].pauseResponse("syncClock");
    let mut request = Box::pin(observer.synchronizeReachablePeer(routers[0].localNodeId(), 512));
    tokio::select! {
        result = &mut request => panic!("pass completed before cancellation: {result:?}"),
        ready = arrived => ready.unwrap(),
    }
    drop(request);
    assert!(release.send(()).is_err());
    let checks = synchronizedMethodCount(&peers[1], "syncConsistency");
    observer.synchronizeOnce().await.unwrap();
    assert!(synchronizedMethodCount(&peers[1], "syncConsistency") > checks);
    assert!(observer.progressFlow().value().is_empty());
}

/// Cancel after dispatch while a second pass is queued and another original
/// has appeared. A missing response cannot authorize a stale snapshot repair.
#[tokio::test]
async fn interrupted_apply_and_queued_sync_reconcile_both_originals_once() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _) = gateMesh("sync-interrupted-apply");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    let target = routers[0].localNodeId();
    let (clock, resume_clock) = peers[1].pauseResponse("syncClock");
    let (applied, resume_apply) = peers[1].pauseResponse("syncApplyOperations");
    let mut first = Box::pin(observer.synchronizeReachablePeer(target.clone(), 512));
    let writes = async {
        clock.await.unwrap();
        let control = &routers[0].networkControlStore;
        let a = control.updatePolicy("sync.before-interrupt".into(), "a".into()).unwrap();
        resume_clock.send(()).unwrap();
        applied.await.unwrap();
        let b = control.updatePolicy("sync.after-interrupt".into(), "b".into()).unwrap();
        [a.opId, b.opId]
    };
    let ids = tokio::select! {
        result = &mut first => panic!("unexpected completion: {result:?}"),
        ids = writes => ids,
    };
    let mut queued = Box::pin(observer.synchronizeRequestedPeer(target, 512, false));
    assert!(futures_util::poll!(&mut queued).is_pending());
    drop(first);
    assert!(resume_apply.send(()).is_err());
    queued.await.unwrap();
    for router in &routers {
        let journal = router.networkControlStore.currentSpaceOperations().unwrap();
        for id in &ids {
            assert_eq!(journal.iter().filter(|op| &op.opId == id).count(), 1);
        }
    }
    assert_eq!(synchronizedMethodCount(&peers[1], "syncRepairSnapshot"), 0);
    let settled = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), settled);
}

/// A lost clock probe must arm the failure backoff instead of forcing a full
/// journal export against a peer whose transport cannot answer probes.
#[tokio::test]
async fn a_lost_clock_probe_backs_off_instead_of_forcing_a_full_exchange() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _pendingFailure) = gateMesh("sync-probe-loss");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    let markersBefore = fullPassMarkers(&peers[1]);

    // Every clock probe is lost: the cycles must idle. The old behavior fell
    // back to a full exchange per cycle, re-exporting the entire journal
    // against an unreachable peer indefinitely.
    for _ in 0..3 {
        {
            let mut faults = peers[1].faults.lock().unwrap();
            faults.insert("syncClockDigest".into(), CallFault::BeforeDelivery);
            faults.insert("syncClock".into(), CallFault::BeforeDelivery);
        }
        observer.synchronizeOnce().await.unwrap();
        assert_eq!(
            fullPassMarkers(&peers[1]),
            markersBefore,
            "a lost probe must not trigger a full exchange"
        );
    }

    // The armed backoff keeps idling even on probe-free cycles.
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(
        fullPassMarkers(&peers[1]),
        markersBefore,
        "the probe-failure backoff must suppress the retry"
    );

    // The probe recovers: once the backoff elapses, the gate reopens and
    // converges without further manual expiry.
    peers[1].faults.lock().unwrap().clear();
    observer.testExpirePeerSyncBackoff(&routers[0].localNodeId());
    observer.synchronizeOnce().await.unwrap();
    assert!(
        fullPassMarkers(&peers[1]) > markersBefore,
        "the recovered probe must reopen the gate"
    );
    let settled = fullPassMarkers(&peers[1]);
    peers[1]
        .faults
        .lock()
        .unwrap()
        .insert("syncClockDigest".into(), CallFault::BeforeDelivery);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(
        fullPassMarkers(&peers[1]),
        settled,
        "the settled gate must stay settled"
    );
}

/// A denied method is a protocol error. Do not bypass it by starting a full exchange.
#[tokio::test]
async fn rejected_digest_probe_reports_the_error_without_exporting() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _) = gateMesh("sync-rejected-probe");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    let before = fullPassMarkers(&peers[1]);
    peers[1].faults.lock().unwrap().insert("syncClockDigest".into(), CallFault::MethodDenied);
    let error = observer.synchronizeOnce().await.unwrap_err();
    assert!(error.contains("PEER_SYNC_METHOD_DENIED"), "{error}");
    assert_eq!(fullPassMarkers(&peers[1]), before);
    assert!(observer.progressFlow().value().is_empty());
}

/// A preference-only edit must reopen a settled storage-provider gate without
/// creating business operations, then return to idling after convergence.
#[tokio::test]
async fn preference_edits_reopen_a_settled_storage_provider_gate() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _pendingFailure) = gateMesh("sync-device-preferences");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    let markersBefore = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), markersBefore);

    let space = routers[1].spaceStore.space().unwrap();
    let target = routers[0].localNodeId();
    let source = operit_store::DevicePreferencesStore::DevicePreferencesStore::new(
        routers[1].localCore.runtimeStorageHost(),
    );
    let destination = operit_store::DevicePreferencesStore::DevicePreferencesStore::new(
        routers[0].localCore.runtimeStorageHost(),
    );
    let clocksBefore: Vec<_> = routers
        .iter()
        .map(|router| {
            GateTestApplicationClient {
                control: router.networkControlStore.clone(),
                storage: router.localCore.runtimeStorageHost(),
                pendingFailure: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            }
            .gateClock()
            .unwrap()
        })
        .collect();
    let notifications = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = notifications.clone();
    let callbackSource = source.clone();
    let callbackSpace = space.spaceId.clone();
    let callbackTarget = target.clone();
    let _subscription = operit_store::SyncOperationStore::subscribeSyncMutations(move || {
        // A subscriber may immediately read back the committed preferences.
        callbackSource
            .read(&callbackSpace, &callbackTarget)
            .unwrap();
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    access[1]
        .setDevicePreference(target.clone(), "volume".into(), Some(serde_json::json!(42)))
        .unwrap();
    assert!(notifications.load(std::sync::atomic::Ordering::Relaxed) > 0);
    observer.synchronizeOnce().await.unwrap();
    assert!(fullPassMarkers(&peers[1]) > markersBefore);
    assert_eq!(
        destination.read(&space.spaceId, &target).unwrap().values()["volume"],
        serde_json::json!(42)
    );
    let notificationsAfterSync = notifications.load(std::sync::atomic::Ordering::Relaxed);
    let state = source.read(&space.spaceId, &target).unwrap();
    source.merge(&state).unwrap();
    assert_eq!(
        notifications.load(std::sync::atomic::Ordering::Relaxed),
        notificationsAfterSync,
        "idempotent preference exchange must not keep rescheduling synchronization"
    );
    // Applying incoming preferences changes the boundary after the business
    // receipt; one following pass verifies that boundary before idling.
    observer.synchronizeOnce().await.unwrap();
    let markersAfterSync = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), markersAfterSync);
    let local = routers[1].localNodeId();
    access[1]
        .setDevicePreference(local.clone(), "volume".into(), Some(serde_json::json!(7)))
        .unwrap();
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(
        destination.read(&space.spaceId, &local).unwrap().values()["volume"],
        serde_json::json!(7),
        "a local device setting must propagate through the same settled gate"
    );
    observer.synchronizeOnce().await.unwrap();
    let markersAfterLocalEdit = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), markersAfterLocalEdit);
    for (router, before) in routers.iter().zip(clocksBefore) {
        assert_eq!(
            GateTestApplicationClient {
                control: router.networkControlStore.clone(),
                storage: router.localCore.runtimeStorageHost(),
                pendingFailure: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            }
            .gateClock()
            .unwrap(),
            before
        );
    }
}

/// An edit during business replication must reach the peer before that pass can settle.
#[tokio::test]
async fn preference_edit_during_business_receipt_is_delivered_before_the_gate_settles() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _) = gateMesh("sync-preference-boundary");
    let observer = idleObserver(&routers[1]);
    let target = routers[0].localNodeId();
    let local = routers[1].localNodeId();
    let space = access[1].deviceSpace().unwrap().spaceId;
    let (arrived, release) = peers[1].pauseResponse("syncClock");
    let (result, ()) = tokio::join!(observer.synchronizeOnce(), async {
        arrived.await.unwrap();
        access[1].setDevicePreference(local.clone(), "during-pass".into(), Some(serde_json::json!(42))).unwrap();
        access[0].setDevicePreference(target.clone(), "during-pass".into(), Some(serde_json::json!(7))).unwrap();
        release.send(()).unwrap();
    });
    result.unwrap();
    let destination = operit_store::DevicePreferencesStore::DevicePreferencesStore::new(
        routers[0].localCore.runtimeStorageHost());
    assert_eq!(destination.read(&space, &local).unwrap().values()["during-pass"], serde_json::json!(42));
    assert_eq!(access[1].devicePreferences(target.clone()).unwrap()["during-pass"], serde_json::json!(7));
    observer.synchronizeOnce().await.unwrap();
    let settled = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), settled);
    assert_eq!(access[1].deviceSpace().unwrap().members, access[0].deviceSpace().unwrap().members);
    assert!(access[1].deviceSpace().unwrap().members.contains(&target));
}

/// Deliver healthy work once, report the failing source and reopen only for changed or explicit inputs.
#[tokio::test]
async fn partial_plugin_failure_keeps_healthy_replication_moving() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, pendingFailure) = gateMesh("sync-partial-plugin");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    pendingFailure.store(true, std::sync::atomic::Ordering::SeqCst);
    let before = routers[1]
        .networkControlStore
        .currentSpaceOperations()
        .unwrap()
        .len();
    access[0]
        .updateDeviceSpacePolicy("sync.partial.plugin".into(), "v1".into())
        .unwrap();
    observer.testExpirePeerSyncBackoff(&routers[0].localNodeId());
    assert!(observer.synchronizeOnce().await.is_err());
    assert_eq!(
        routers[1]
            .networkControlStore
            .currentSpaceOperations()
            .unwrap()
            .len(),
        before + 1
    );
    let markers = fullPassMarkers(&peers[1]);
    let exports = synchronizedMethodCount(&peers[1], "syncOperationsSince");
    let peer = routers[0].localNodeId();
    let error = observer.synchronizeRequestedPeer(peer, 512, false).await.err().unwrap();
    assert!(error.to_string().contains("plugin database is unavailable"));
    assert_eq!(synchronizedMethodCount(&peers[1], "syncOperationsSince"), exports,
        "a peer wakeup with unchanged inputs must not repeat the failing export");
    observer.testExpirePeerSyncBackoff(&routers[0].localNodeId());
    assert!(observer.synchronizeOnce().await.is_err());
    assert!(fullPassMarkers(&peers[1]) > markers, "correction failures must not close the gate");
    access[0]
        .updateDeviceSpacePolicy("sync.partial.plugin".into(), "v2".into())
        .unwrap();
    let error = observer.synchronizeRequestedPeer(routers[0].localNodeId(), 512, false).await.err().unwrap();
    assert!(error.to_string().contains("plugin database is unavailable"));
    assert_eq!(
        routers[1]
            .networkControlStore
            .currentSpaceOperations()
            .unwrap()
            .len(),
        before + 2
    );
    pendingFailure.store(false, std::sync::atomic::Ordering::SeqCst);
    observer.synchronizeReachablePeer(routers[0].localNodeId(), 512).await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    let settled = fullPassMarkers(&peers[1]);
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), settled);
}

/// Verifies progress this device only received from peers does not reopen a
/// settled gate: the local-state summary counts work this device still owes
/// its peers, not every origin whose ranges advanced when remote operations
/// applied here.
#[tokio::test]
async fn applied_remote_progress_does_not_reopen_a_settled_gate() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _access, peers, _pendingFailure) = gateMesh("sync-remote-progress");
    let observer = idleObserver(&routers[1]);
    observer.synchronizeOnce().await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    let settled = fullPassMarkers(&peers[1]);

    // Model an applied peer operation: the clock gains a remote origin this
    // device never authored anything under.
    let store = operit_store::SyncOperationStore::SyncOperationStore::new(
        routers[1].localCore.runtimeStorageHost(),
        operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH.to_string(),
    );
    let mut clock = store.currentLocalClock().unwrap();
    clock.setSequence("core-remote-applied-peer", 9);
    store.writeLocalClock(&clock).unwrap();

    observer.synchronizeOnce().await.unwrap();
    assert_eq!(
        fullPassMarkers(&peers[1]),
        settled,
        "received progress must not start a pass this device owes nothing to"
    );
}


// Number of independent background passes in which the test writer races repair.
const BACKGROUND_WRITE_PASSES: usize = 3;

/// Injects snapshot races at the application boundary while using real peer routing and sync gates.
struct CorrectionRaceApplication {
    inner: GateTestApplicationClient,
    snapshot: Arc<StdMutex<operit_store::Transaction::Snapshot>>,
    fault: &'static str,
    reports: std::sync::atomic::AtomicUsize,
    authority: Arc<StdMutex<operit_store::Transaction::Snapshot>>,
    faultPending: std::sync::atomic::AtomicBool,
}

#[async_trait(?Send)]
impl operit_link::CoreLinkSharedClient for CorrectionRaceApplication {
    async fn call(&self, request: operit_link::CoreCallRequest) -> operit_link::CoreCallResponse {
        let result = match request.methodName.as_str() {
            "syncClock" if self.fault == "metadata-relay" => {
                operit_link::toCoreValue(serde_json::json!({
                    "ranges": self.inner.gateClock().unwrap().ranges,
                    "stateSummary": format!("digest:{}", self.inner.gateSummary().unwrap()),
                    "pending": 0, "errors": [],
                    "pendingBlobs": [{"contentHash": "a".repeat(64), "size": 1}],
                })).map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            }
            "syncConsistency" => {
                let mut snapshot = self.snapshot.lock().unwrap();
                let report = self.reports.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if self.fault == "manifest" && report == 1 { snapshot.generation += 1; }
                if self.fault == "new-write" && report == 0 && snapshot.node == "z" {
                    self.inner.control.updatePolicy("async-boundary".into(), "new".into()).unwrap();
                }
                let content = operit_store::sync::SqlChatSyncStore::SqlChatSyncStore::snapshotContentSummary(&snapshot).unwrap();
                let manifest = snapshot.manifest_with_content(content).unwrap();
                let pending = self.fault == "pending" && self.faultPending.load(std::sync::atomic::Ordering::SeqCst);
                operit_link::toCoreValue(serde_json::json!({"manifests":[manifest],"pendingOwners":if pending {vec![snapshot.data.owner.path.clone()]} else {vec![]},"errors":[],"boundary":operit_store::Transaction::digest(&self.inner.gateClock().unwrap()).unwrap()}))
                    .map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            }
            "syncOperationsSince" if matches!(self.fault, "stage" | "missing-blob") && self.snapshot.lock().unwrap().node == "a" => {
                let initialization = self.fault == "stage";
                let origin = format!("~init:{}", "1".repeat(64));
                operit_link::toCoreValue(serde_json::json!({"errors":[],"operations":[{
                    "opId":format!("{origin}:1"),"originDeviceId":origin,"sequence":1,"domain":"chat",
                    "entityType":if initialization { "initialization" } else { "message" },
                    "entityId":operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH,
                    "operation":if initialization { "initialize" } else { "upsert" },
                    "semantics":"transaction","createdAt":1,"schemaVersion":1,
                    "payload":{"transactionBlob":{"contentHash":"2".repeat(64),"size":65536}}
                }]})).map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            }
            "syncStageInitialization" if self.fault == "stage" => {
                Err(operit_link::CoreLinkError::internal("Invalid initialization transaction identity"))
            }
            "syncOperationsSince" if self.fault == "incremental" && self.faultPending.swap(false, std::sync::atomic::Ordering::SeqCst) => {
                Err(operit_link::CoreLinkError::internal("invalid incremental payload"))
            }
            "syncOperationsSince" if self.fault == "hydrate" && self.faultPending.load(std::sync::atomic::Ordering::SeqCst) => {
                let path = self.snapshot.lock().unwrap().data.owner.path.clone();
                operit_link::toCoreValue(serde_json::json!({"owners":{"broken:1":path},"errors":[],"operations":[{
                    "opId":"broken:1","originDeviceId":"broken","sequence":1,"domain":"chat","entityType":"message","entityId":"chat",
                    "operation":"upsert","semantics":"transaction","payload":{},"createdAt":1,"schemaVersion":1}]}))
                    .map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            }
            "syncApplyOperations" if self.fault == "hydrate" && self.faultPending.load(std::sync::atomic::Ordering::SeqCst) => {
                operit_link::toCoreValue(serde_json::json!({"failedOperationIds":["broken:1"],"errors":["transaction blob is missing"]}))
                    .map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            }
            "syncReadSnapshot" | "syncReadCoverage" if request.methodName == self.fault && self.faultPending.swap(false, std::sync::atomic::Ordering::SeqCst) => {
                Err(operit_link::CoreLinkError::internal("Snapshot changed; synchronize again"))
            }
            "syncReadSnapshot" if self.fault == "storage" => {
                Err(operit_link::CoreLinkError::internal("database is corrupt"))
            }
            "syncReadSnapshot" | "syncReadCoverage" => {
                // Both peers already hold this blob; only correction control flow is exercised here.
                operit_link::toCoreValue(serde_json::json!({"contentHash":"0".repeat(64),"size":0}))
                    .map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            }
            "syncBlobExists" => {
                let args: serde_json::Value = operit_link::fromCoreValue(request.args).unwrap();
                operit_link::toCoreValue(args["references"].as_array().unwrap().iter().map(|reference| {
                    Ok::<_, String>(!matches!(self.fault, "metadata-relay" | "missing-blob") && !(self.fault == "stage" && reference["size"] == 65536))
                }).collect::<Vec<_>>())
            }
                .map_err(|error| operit_link::CoreLinkError::internal(error.to_string())),
            "syncRepairSnapshot" => {
                let args: serde_json::Value = operit_link::fromCoreValue(request.args).unwrap();
                let mut snapshot = self.snapshot.lock().unwrap();
                let applied = args["expected"] == snapshot.token().unwrap()
                    && !(self.fault == "repeated-writes" && self.reports.load(std::sync::atomic::Ordering::SeqCst) <= 4)
                    && !(self.fault == "continuous-writes" && self.reports.load(std::sync::atomic::Ordering::SeqCst)
                        <= BACKGROUND_WRITE_PASSES)
                    && !(self.fault == "syncRepairSnapshot" && self.faultPending.swap(false, std::sync::atomic::Ordering::SeqCst));
                if applied {
                    snapshot.data = self.authority.lock().unwrap().data.clone();
                    if self.fault == "hydrate" { assert_eq!(args["reference"]["skipped"], serde_json::json!(["broken:1"])); }
                    if matches!(self.fault, "pending" | "hydrate") { self.faultPending.store(false, std::sync::atomic::Ordering::SeqCst); }
                }
                operit_link::toCoreValue(applied).map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            },
            "syncApplyOperations" if self.fault == "new-write" && self.reports.load(std::sync::atomic::Ordering::SeqCst) > 0 => {
                let args: serde_json::Value = operit_link::fromCoreValue(request.args.clone()).unwrap();
                if !args["operations"].as_array().unwrap().is_empty() {
                    self.snapshot.lock().unwrap().data.values = self.authority.lock().unwrap().data.values.clone();
                }
                return self.inner.call(request).await;
            },
            _ => return self.inner.call(request).await,
        };
        operit_link::CoreCallResponse { requestId: request.requestId, result }
    }

    async fn watchSnapshot(&self, request: operit_link::CoreWatchRequest) -> Result<operit_link::CoreEvent, operit_link::CoreLinkError> {
        self.inner.watchSnapshot(request).await
    }
    async fn watch(&self, request: operit_link::CoreWatchRequest) -> Result<operit_link::CoreEventStream, operit_link::CoreLinkError> {
        self.inner.watch(request).await
    }
    async fn openPush(&self, request: operit_link::CorePushRequest) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
        self.inner.openPush(request).await
    }
}

/// Explicit repairs recapture in one pass. Clean background reads defer stale snapshots once.
#[tokio::test]
async fn snapshot_changes_finish_in_the_same_pass_and_storage_errors_do_not_retry() {
    use operit_store::Transaction::{Backend, Data, Owner, Revision, Snapshot};
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    for fault in ["stage", "missing-blob", "syncReadSnapshot", "syncReadCoverage", "manifest", "syncRepairSnapshot", "repeated-writes", "continuous-writes", "incremental", "hydrate", "pending", "storage", "larger-older"] {
        let (mut routers, _access, peers, _) = gateMesh(&format!("sync-quiet-{fault}"));
        let snapshots = ["z", "a"].map(|node| {
            let mut data = Data::empty(Owner { backend: Backend::Sql,
                path: operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into(), format: 1, layout: 1 });
            data.values.insert("record".into(), serde_json::json!({"columns":["value"],"rows":[[{"Text":if fault == "hydrate" {"same"} else {node}}]]}));
            if fault == "larger-older" {
                if node == "a" { data.values.get_mut("record").unwrap()["rows"].as_array_mut().unwrap().push(serde_json::json!([{"Text":"phone-history"}])); }
                data.revision = Some(Revision { createdAt: if node == "a" {10} else {999}, originDeviceId: node.into(), sequence: 1 });
            }
            Arc::new(StdMutex::new(Snapshot { damage: None, node: node.into(), data, covered: BTreeSet::new(), generation: 0 }))
        });
        for (index, router) in routers.iter_mut().enumerate() {
            router.installTestApplicationClient(Arc::new(CorrectionRaceApplication {
                inner: GateTestApplicationClient { control: router.networkControlStore.clone(),
                storage: router.localCore.runtimeStorageHost(),
                    pendingFailure: Arc::new(std::sync::atomic::AtomicBool::new(false)) },
                snapshot: snapshots[index].clone(), fault, reports: std::sync::atomic::AtomicUsize::new(0),
                authority: Arc::new(StdMutex::new(snapshots[usize::from(fault == "larger-older")].lock().unwrap().clone())), faultPending: std::sync::atomic::AtomicBool::new(true),
            }));
        }
        peers[1].link(&routers[0]);
        peers[0].link(&routers[1]);
        let observer = idleObserver(&routers[1]);
        let result = match fault {
            "syncReadSnapshot" | "syncReadCoverage" => {
                observer.synchronizeOnce().await.unwrap();
                assert_ne!(snapshots[0].lock().unwrap().data, snapshots[1].lock().unwrap().data,
                    "{fault} must defer a stale background read");
                assert_eq!(synchronizedMethodCount(&peers[1], "syncConsistency"), 1, "{fault}");
                observer.synchronizeOnce().await
            }
            "syncRepairSnapshot" | "repeated-writes" => {
                observer.synchronizeReachablePeer(routers[0].localNodeId(), 512).await
            }
            _ => observer.synchronizeOnce().await,
        };
        if fault == "incremental" {
            assert!(result.unwrap_err().contains("invalid incremental payload"));
            assert_eq!(synchronizedMethodCount(&peers[1], "syncConsistency"), 0);
            continue;
        }
        if matches!(fault, "stage" | "missing-blob") {
            assert!(result.is_err(), "{fault}");
            assert_eq!(synchronizedMethodCount(&peers[1], "syncStageInitialization"), usize::from(fault == "stage"));
            for method in ["syncApplyOperations", "syncConsistency", "syncRepairSnapshot"] {
                assert_eq!(synchronizedMethodCount(&peers[1], method), 0, "failed reconstruction reached {method}");
            }
            continue;
        }
        if fault == "storage" {
            assert!(result.is_err());
            assert!(observer.progressFlow().value().iter().any(|item| item.error.is_some()), "real storage failures must remain visible");
            let before = synchronizedMethodCount(&peers[1], "syncReadSnapshot");
            assert!(observer.synchronizeOnce().await.is_err());
            assert!(synchronizedMethodCount(&peers[1], "syncReadSnapshot") > before, "storage errors must not strand correction behind a gate");
            continue;
        }
        assert!(result.is_ok(), "{fault}: {result:?}");
        if fault == "continuous-writes" {
            // A clean background pass defers each stale boundary. Pending work
            // alone must reopen the peer even without a new clock mutation.
            for pass in 1..=BACKGROUND_WRITE_PASSES {
                assert_eq!(synchronizedMethodCount(&peers[1], "syncConsistency"), pass);
                assert_ne!(snapshots[0].lock().unwrap().data, snapshots[1].lock().unwrap().data);
                observer.synchronizeOnce().await.unwrap();
            }
        }
        if fault == "larger-older" {
            assert_eq!(synchronizedMethodCount(&peers[1], "syncReadSnapshot"), 0, "the newer, smaller remote file must not be exported as authority");
            assert!(synchronizedMethodCount(&peers[1], "syncReadCoverage") > 0, "only its covered history is imported");
        }
        assert!(observer.progressFlow().value().is_empty(), "a snapshot race must stay quiet: {fault}");
        let before = synchronizedMethodCount(&peers[1], "syncConsistency");
        assert_eq!(snapshots[0].lock().unwrap().data, snapshots[1].lock().unwrap().data);
        observer.synchronizeOnce().await.unwrap();
        assert_eq!(synchronizedMethodCount(&peers[1], "syncConsistency"), before, "a completed correction must idle: {fault}");
        assert!(observer.progressFlow().value().is_empty(), "{fault}");
    }
}

/// A metadata relay can settle its exchange while another Space member holds the requested body.
#[tokio::test]
async fn metadata_relays_do_not_claim_missing_bodies_or_repeat_business_exchange() {
    use operit_store::Transaction::{Backend, Data, Owner, Snapshot};
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (mut routers, access, peers, _) = gateMesh("sync-body-relay");
    for router in &mut routers {
        let snapshot = Snapshot { damage: None, node: router.localNodeId(),
            data: Data::empty(Owner { backend: Backend::DataStore, path: "files.preferences.json".into(), format: 1, layout: 1 }),
            covered: BTreeSet::new(), generation: 0 };
        router.installTestApplicationClient(Arc::new(CorrectionRaceApplication {
            inner: GateTestApplicationClient { control: router.networkControlStore.clone(),
                storage: router.localCore.runtimeStorageHost(), pendingFailure: Arc::new(false.into()) },
            snapshot: Arc::new(StdMutex::new(snapshot.clone())), authority: Arc::new(StdMutex::new(snapshot)),
            fault: "metadata-relay", reports: 0.into(), faultPending: false.into(),
        }));
    }
    peers[0].link(&routers[1]);
    peers[1].link(&routers[0]);
    let workers = routers.iter().map(idleObserver).collect::<Vec<_>>();
    for worker in &workers { worker.synchronizeOnce().await.unwrap(); }
    let before = fullPassMarkers(&peers[1]);
    assert!(before > 0);
    for _ in 0..2 {
        for worker in &workers { worker.synchronizeOnce().await.unwrap(); }
    }
    assert_eq!(fullPassMarkers(&peers[1]), before);
    assert!(workers.iter().all(|worker| worker.progressFlow().value().is_empty()));
    access[0].updateDeviceSpacePolicy("sync.body_relay".into(), "edit".into()).unwrap();
    workers[1].synchronizeOnce().await.unwrap();
    assert!(fullPassMarkers(&peers[1]) > before);
    assert!(workers[1].progressFlow().value().is_empty());
}


#[tokio::test]
async fn metadata_differences_and_new_incremental_writes_never_start_a_full_transfer() {
    use operit_store::Transaction::{Backend, Data, Owner, Revision, Snapshot};
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    for scenario in ["metadata", "local-row-ids", "new-write"] {
        let (mut routers, _access, peers, _) = gateMesh(&format!("sync-no-full-{scenario}"));
        let snapshots = ["z", "a"].map(|node| {
            let mut data = Data::empty(Owner { backend: Backend::Sql,
                path: operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into(), format: 1, layout: 1 });
            data.values.insert("record".into(), serde_json::json!({"columns":["value"],"rows":[[{"Text":if scenario == "new-write" {node} else {"same"}}]]}));
            if scenario == "local-row-ids" {
                data.values.insert("messages".into(), serde_json::json!({
                    "columns":["messageId","chatId","timestamp","sender"],
                    "rows":[[{"Integer":if node == "z" {1} else {100}}, {"Text":"same-chat"}, {"Integer":1000}, {"Text":"user"}]]
                }));
            }
            data.revision = Some(Revision { createdAt: if node == "z" { 900 } else { 100 }, originDeviceId: node.into(), sequence: 1 });
            data.deleted.insert(format!("old-{node}"));
            Arc::new(StdMutex::new(Snapshot { damage: None, node: node.into(), data,
                covered: BTreeSet::from([format!("{node}:1")]), generation: if node == "z" { 7 } else { 2 } }))
        });
        for (index, router) in routers.iter_mut().enumerate() {
            router.installTestApplicationClient(Arc::new(CorrectionRaceApplication {
                inner: GateTestApplicationClient { control: router.networkControlStore.clone(),
                storage: router.localCore.runtimeStorageHost(),
                    pendingFailure: Arc::new(std::sync::atomic::AtomicBool::new(false)) },
                snapshot: snapshots[index].clone(),
                fault: if scenario == "new-write" { "new-write" } else { "" },
                reports: std::sync::atomic::AtomicUsize::new(0),
                authority: Arc::new(StdMutex::new(snapshots[0].lock().unwrap().clone())), faultPending: std::sync::atomic::AtomicBool::new(true),
            }));
        }
        peers[1].link(&routers[0]);
        peers[0].link(&routers[1]);
        let observer = idleObserver(&routers[1]);
        observer.synchronizeOnce().await.unwrap();
        for method in ["syncReadSnapshot", "syncReadCoverage", "syncRepairSnapshot"] {
            assert_eq!(synchronizedMethodCount(&peers[1], method), 0, "{scenario}: {method}");
        }
        assert!(observer.progressFlow().value().is_empty(), "{scenario}");
        if scenario == "new-write" {
            let new = routers[0].networkControlStore.currentSpaceOperations().unwrap().into_iter()
                .find(|op|op.payload.to_string().contains("async-boundary")).expect("a real commit occurred after the empty export");
            snapshots[1].lock().unwrap().data.values = snapshots[0].lock().unwrap().data.values.clone();
            observer.synchronizeOnce().await.unwrap();
            assert!(routers[1].networkControlStore.currentSpaceOperations().unwrap().iter().any(|op|op.opId == new.opId));
            assert_eq!(synchronizedMethodCount(&peers[1], "syncReadSnapshot"), 0);
            assert!(observer.progressFlow().value().is_empty());
        }
    }
}

/// Concurrent wakeups share one bidirectional exchange and preserve edits from either endpoint.
#[tokio::test]
async fn concurrent_peer_wakeups_use_one_coordinator_and_verified_boundaries() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers,access,peers,_) = gateMesh("sync-one-coordinator");
    let promoted = routers[0].networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
        nodeId: routers[1].localNodeId(), roleId: "admin".into() }).unwrap();
    routers[1].networkControlStore.applySyncedOperation(&promoted).unwrap();
    let workers = routers.iter().map(idleObserver).collect::<Vec<_>>();
    for round in 0..2 {
        for service in &access { service.updateDeviceSpacePolicy(format!("both-{round}"),"written".into()).unwrap(); }
        let (a,b) = tokio::join!(workers[0].synchronizeOnce(),workers[1].synchronizeOnce());
        a.unwrap(); b.unwrap();
        assert_eq!(synchronizedMethodCount(&peers[0],"syncOperationsSince"),0);
        assert!(synchronizedMethodCount(&peers[0],"syncRequest") > 0);
        let before = fullPassMarkers(&peers[1]);
        let (a,b) = tokio::join!(workers[0].synchronizeOnce(),workers[1].synchronizeOnce());
        a.unwrap(); b.unwrap();
        assert_eq!(fullPassMarkers(&peers[1]),before,"a verified boundary must not start an empty pass");
        let histories = routers.iter().map(|r| r.networkControlStore.currentSpaceOperations().unwrap().into_iter()
            .map(|op|op.opId).collect::<BTreeSet<_>>()).collect::<Vec<_>>();
        assert_eq!(histories[0],histories[1]);
    }
}


#[tokio::test]
async fn different_software_versions_still_synchronize_with_one_protocol_version() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, _, peers, _) = gateMesh("protocol-release-independence");
    for (index, router) in routers.iter().enumerate() {
        router.spaceStore.writeLocalDeviceProfile(format!("device-{index}"), "test".into(), "test".into(),
            format!("{}.0.0", index + 2), None).unwrap();
        router.spaceStore.writeLocalProtocol(crate::PeerProtocol::VERSION).unwrap();
    }
    routers[0].networkControlStore.updatePolicy("release-independent".into(), "synced".into()).unwrap();
    idleObserver(&routers[1]).synchronizeOnce().await.unwrap();
    assert!(synchronizedMethodCount(&peers[1], "protocol") > 0);
    assert_eq!(routers[1].networkControlStore.currentState().unwrap().policies.get("release-independent"), Some(&"synced".to_owned()));
}

/// A full page advances the exchange cursor, but only the final real clocks close the gate.
#[tokio::test]
async fn paged_exchange_reuses_receipts_and_verifies_the_final_boundary() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _) = gateMesh("sync-page-cursor");
    let worker = idleObserver(&routers[1]);
    worker.synchronizeOnce().await.unwrap();
    let calls = |method| synchronizedMethodCount(&peers[1], method);
    let clocks = calls("syncClock");
    let pages = calls("syncOperationsSince");
    // Publish after the authority projection so these records exercise business paging.
    let (arrived, resume) = peers[1].pauseResponse("syncClock");
    let (result, ()) = tokio::join!(worker.synchronizeReachablePeer(routers[0].localNodeId(), 1), async {
        arrived.await.unwrap();
        for i in 0..5 {
            access[0].updateDeviceSpacePolicy(format!("cursor-{i}"), "written".into()).unwrap();
        }
        resume.send(()).unwrap();
    });
    result.unwrap();
    assert!(calls("syncOperationsSince") - pages >= 5);
    assert_eq!(calls("syncClock") - clocks, 2);
    let ids = |index: usize| routers[index].networkControlStore.currentSpaceOperations().unwrap()
        .into_iter().map(|op| op.opId).collect::<BTreeSet<_>>();
    assert_eq!(ids(0), ids(1));
    let settled = fullPassMarkers(&peers[1]);
    worker.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), settled);
}

/// A capped exchange must resume delivery before starting a content comparison.
#[tokio::test]
async fn page_budget_keeps_unfinished_history_out_of_correction() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _) = gateMesh("sync-page-budget");
    let worker = idleObserver(&routers[1]);
    let peer = routers[0].localNodeId();
    let calls = |method| synchronizedMethodCount(&peers[1], method);
    let (clock, resume) = peers[1].pauseResponse("syncClock");
    let (result, ()) = tokio::join!(worker.synchronizeRequestedPeer(peer.clone(), 1, false), async {
        clock.await.unwrap();
        for index in 0..65 {
            access[0].updateDeviceSpacePolicy(format!("page-{index}"), "written".into()).unwrap();
        }
        resume.send(()).unwrap();
    });
    let status = serde_json::to_value(result.unwrap()).unwrap();
    assert_eq!(status["pending"], true);
    assert_eq!(calls("syncConsistency"), 0);
    assert_eq!(calls("syncRepairSnapshot"), 0);
    worker.synchronizeRequestedPeer(peer, 1, false).await.unwrap();
    assert_eq!(calls("syncConsistency"), 1);
    assert_eq!(routers[1].networkControlStore.currentState().unwrap().policies["page-64"], "written");
}

/// A write after export belongs to the next pass, not the waiting route change.
#[tokio::test]
async fn handoff_releases_after_apply_and_leaves_verification_to_background() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _) = gateMesh("handoff-boundary");
    let worker = idleObserver(&routers[1]);
    let peer = routers[0].localNodeId();
    let calls = |method| synchronizedMethodCount(&peers[1], method);
    let (clock, resume_clock) = peers[1].pauseResponse("syncClock");
    let (result, ()) = tokio::join!(worker.synchronizeForHandoff(&peer), async {
        clock.await.unwrap();
        access[0].updateDeviceSpacePolicy("required".into(), "v1".into()).unwrap();
        let (applied, resume_apply) = peers[1].pauseResponse("syncApplyOperations");
        resume_clock.send(()).unwrap();
        applied.await.unwrap();
        access[0].updateDeviceSpacePolicy("later".into(), "v2".into()).unwrap();
        resume_apply.send(()).unwrap();
    });
    result.unwrap();
    let policies = || routers[1].networkControlStore.currentState().unwrap().policies;
    assert_eq!(policies()["required"], "v1");
    assert!(!policies().contains_key("later"));
    assert_eq!(calls("syncClock"), 1);
    assert_eq!(calls("syncConsistency"), 0);
    worker.synchronizeOnce().await.unwrap();
    assert_eq!(policies()["later"], "v2");
    assert!(calls("syncConsistency") > 0);
}

/// A forwarded handoff must deliver every page and cannot acknowledge an application failure.
#[tokio::test]
async fn handoff_requires_complete_pages_and_successful_application() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, failure) = gateMesh("handoff-pages");
    let worker = idleObserver(&routers[1]);
    let peer = routers[0].localNodeId();
    let (clock, resume) = peers[1].pauseResponse("syncClock");
    let (result, ()) = tokio::join!(worker.synchronizeRequestedPeer(peer.clone(), 1, true), async {
        clock.await.unwrap();
        for key in ["first", "second", "third"] {
            access[0].updateDeviceSpacePolicy(key.into(), "written".into()).unwrap();
        }
        resume.send(()).unwrap();
    });
    result.unwrap();
    assert!(synchronizedMethodCount(&peers[1], "syncOperationsSince") >= 3);
    assert_eq!(synchronizedMethodCount(&peers[1], "syncConsistency"), 0);
    let policies = routers[1].networkControlStore.currentState().unwrap().policies;
    for key in ["first", "second", "third"] {
        assert_eq!(policies[key], "written");
    }

    let (exported, resume) = peers[1].pauseResponse("syncOperationsSince");
    let (result, ()) = tokio::join!(worker.synchronizeForHandoff(&peer), async {
        exported.await.unwrap();
        failure.store(true, std::sync::atomic::Ordering::SeqCst);
        resume.send(()).unwrap();
    });
    assert!(result.unwrap_err().contains("plugin database is unavailable"));
}

/// A full last page ends a confirmed background inventory even while each apply races another write.
#[tokio::test]
async fn background_inventory_yields_without_sealing_an_unverified_idle_boundary() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _) = gateMesh("background-inventory");
    let worker = idleObserver(&routers[1]);
    let peer = routers[0].localNodeId();
    worker.synchronizeOnce().await.unwrap();
    let baseline = serde_json::to_value(worker.synchronizeRequestedPeer(peer.clone(), 1, false).await.unwrap()).unwrap();
    let calls = |method| synchronizedMethodCount(&peers[1], method);
    let before = (calls("syncClock"), calls("syncOperationsSince"), calls("syncConsistency"));
    access[0].updateDeviceSpacePolicy("wake".into(), "written".into()).unwrap();
    let (clock, resume_clock) = peers[1].pauseResponse("syncClock");
    let (result, ()) = tokio::time::timeout(Duration::from_secs(15), async {
        tokio::join!(worker.synchronizeRequestedPeer(peer.clone(), 1, false), async {
            clock.await.unwrap();
            for index in 0..3 {
                access[0].updateDeviceSpacePolicy(format!("inventory-{index}"), "written".into()).unwrap();
            }
            let (mut applied, mut resume_apply) = peers[1].pauseResponse("syncApplyOperations");
            resume_clock.send(()).unwrap();
            for index in 0..3 {
                applied.await.unwrap();
                access[0].updateDeviceSpacePolicy(format!("deferred-{index}"), "later".into()).unwrap();
                if index == 2 {
                    resume_apply.send(()).unwrap();
                    break;
                }
                let next = peers[1].pauseResponse("syncApplyOperations");
                resume_apply.send(()).unwrap();
                (applied, resume_apply) = next;
            }
        })
    }).await.expect("background sync must release the peer turn");
    let status = serde_json::to_value(result.unwrap()).unwrap();
    assert_eq!(calls("syncClock") - before.0, 2, "one durable boundary check after the last page");
    assert_eq!(calls("syncOperationsSince") - before.1, 4, "three pages and one final export probe");
    assert_eq!(calls("syncConsistency") - before.2, 0, "new writes must not be treated as drift");
    assert_eq!(status["pending"], true);
    assert_eq!(status["local"], baseline["local"], "no empty export verified a new local baseline");
    assert_eq!(status["remote"], baseline["remote"], "no empty export verified a new remote baseline");
    let policies = routers[1].networkControlStore.currentState().unwrap().policies;
    for index in 0..3 {
        assert_eq!(policies[&format!("inventory-{index}")], "written");
        assert!(!policies.contains_key(&format!("deferred-{index}")));
    }
    worker.synchronizeOnce().await.unwrap();
    let policies = routers[1].networkControlStore.currentState().unwrap().policies;
    for index in 0..3 { assert_eq!(policies[&format!("deferred-{index}")], "later"); }
    assert!(calls("syncConsistency") > before.2);
    let settled = fullPassMarkers(&peers[1]);
    worker.synchronizeOnce().await.unwrap();
    assert_eq!(fullPassMarkers(&peers[1]), settled);
}

/// The requesting endpoint must retain the coordinator's pending work and continue on its next cycle.
#[tokio::test]
async fn forwarded_background_inventory_continues_before_returning_to_idle() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, access, peers, _) = gateMesh("background-forwarded");
    let workers = routers.iter().map(idleObserver).collect::<Vec<_>>();
    for worker in &workers { worker.synchronizeOnce().await.unwrap(); }
    let calls = |method| synchronizedMethodCount(&peers[1], method);
    let before = (calls("syncClock"), calls("syncConsistency"));
    access[0].updateDeviceSpacePolicy("wake".into(), "written".into()).unwrap();
    let (clock, resume_clock) = peers[1].pauseResponse("syncClock");
    let (result, ()) = tokio::time::timeout(Duration::from_secs(15), async {
        tokio::join!(workers[0].synchronizeOnce(), async {
            clock.await.unwrap();
            access[0].updateDeviceSpacePolicy("inventory".into(), "written".into()).unwrap();
            let (applied, resume_apply) = peers[1].pauseResponse("syncApplyOperations");
            resume_clock.send(()).unwrap();
            applied.await.unwrap();
            access[0].updateDeviceSpacePolicy("deferred".into(), "later".into()).unwrap();
            resume_apply.send(()).unwrap();
        })
    }).await.expect("a forwarded background sync must return after its inventory");
    result.unwrap();
    assert_eq!(calls("syncClock") - before.0, 2);
    assert_eq!(calls("syncConsistency") - before.1, 0);
    assert_eq!(routers[1].networkControlStore.currentState().unwrap().policies["inventory"], "written");
    assert!(!routers[1].networkControlStore.currentState().unwrap().policies.contains_key("deferred"));
    workers[0].synchronizeOnce().await.unwrap();
    assert_eq!(routers[1].networkControlStore.currentState().unwrap().policies["deferred"], "later");
    assert!(calls("syncConsistency") > before.1);
    let settled = fullPassMarkers(&peers[1]);
    for worker in &workers { worker.synchronizeOnce().await.unwrap(); }
    assert_eq!(fullPassMarkers(&peers[1]), settled);
}
