use super::*;
use tokio::sync::mpsc;

struct Producer(mpsc::UnboundedSender<mpsc::UnboundedSender<CoreEvent>>);

#[async_trait(?Send)]
impl CoreLinkSharedClient for Producer {
    /// Rejects business calls; join admission belongs to the target router.
    async fn call(&self, _: CoreCallRequest) -> CoreCallResponse {
        unreachable!()
    }

    /// Rejects separate snapshot reads that could race the live stream.
    async fn watchSnapshot(&self, _: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        unreachable!()
    }

    /// Exposes the lifetime of each physical producer to the test.
    async fn watch(&self, _: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        let (sender, stream) = CoreEventStream::channel();
        self.0.send(sender).unwrap();
        Ok(stream)
    }

    /// Rejects input streams outside the subscription contract.
    async fn openPush(
        &self,
        _: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        unreachable!()
    }
}

/// Replaces only the producer's business service, retaining real routing and policy at all hops.
async fn distributionMesh() -> (
    Vec<CoreNodeRouter>,
    Vec<Arc<ApprovalMeshPeer>>,
    mpsc::UnboundedReceiver<mpsc::UnboundedSender<CoreEvent>>,
) {
    let (mut routers, peers) = routedMesh("watch-relay").await;
    let (sender, opened) = mpsc::unbounded_channel();
    Arc::make_mut(&mut routers[3].localCore).spaceRuntime = Arc::new(Producer(sender));
    peers[2].link(&routers[3]);
    (routers, peers, opened)
}

/// Opens the resolved physical segment that a logical Binding observer would request.
async fn subscribe(
    router: &CoreNodeRouter,
    request: CoreWatchRequest,
    generation: i64,
) -> Result<CoreEventStream, CoreLinkError> {
    let binding = CoreNodeBindingRecord {
        key: "chat".into(),
        nodeId: "watch-relay-3".into(),
        generation,
    };
    embeddedWatchResult(router.watchBindingNode(&binding, request, router.localNodeId())).await
}

/// Builds one producer event with a correlation that must not escape to downstream clients.
fn event(request: &CoreWatchRequest, kind: CoreEventKind, value: CoreValue) -> CoreEvent {
    CoreEvent {
        requestId: Some(operit_link::CoreRequestId::new("producer")),
        target: request.target.clone(),
        propertyName: request.propertyName.clone(),
        kind,
        value,
    }
}

/// Verifies the per-observer correlation, payload and ordering at the final consumer.
async fn expectEvent(
    stream: &mut CoreEventStream,
    id: &str,
    kind: CoreEventKind,
    value: CoreValue,
) {
    let event = embeddedWatchResult(receiveEvent(stream)).await;
    assert_eq!(event.requestId.unwrap().0, id);
    assert_eq!(event.kind, kind);
    assert_eq!(event.value, value);
}

/// Two leaves and the relay consume one physical segment with independent replay and cancellation.
#[tokio::test]
async fn shared_hop_replays_prefix_and_releases_only_after_last_drop() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, peers, mut opened) = distributionMesh().await;
    let request = embeddedChatWatch("first", "chat", "response");
    let mut first = subscribe(&routers[0], request.clone(), 1).await.unwrap();
    let source = embeddedWatchResult(opened.recv()).await.unwrap();
    for index in 0..3 {
        source
            .send(event(
                &request,
                CoreEventKind::Changed,
                CoreValue::Signed(index),
            ))
            .unwrap();
        expectEvent(
            &mut first,
            "first",
            CoreEventKind::Changed,
            CoreValue::Signed(index),
        )
        .await;
    }
    let mut second = subscribe(
        &routers[1],
        embeddedChatWatch("second", "chat", "response"),
        1,
    )
    .await
    .unwrap();
    let mut local = subscribe(
        &routers[2],
        embeddedChatWatch("local", "chat", "response"),
        1,
    )
    .await
    .unwrap();
    for index in 0..3 {
        expectEvent(
            &mut second,
            "second",
            CoreEventKind::Changed,
            CoreValue::Signed(index),
        )
        .await;
        expectEvent(
            &mut local,
            "local",
            CoreEventKind::Changed,
            CoreValue::Signed(index),
        )
        .await;
    }
    assert_eq!(peers[2].watchOpens.load(Ordering::SeqCst), 1);
    assert_eq!(
        peers[2]
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, method)| method == "authorize")
            .count(),
        2
    );
    drop(first);
    drop(local);
    source
        .send(event(
            &request,
            CoreEventKind::Changed,
            CoreValue::Signed(3),
        ))
        .unwrap();
    expectEvent(
        &mut second,
        "second",
        CoreEventKind::Changed,
        CoreValue::Signed(3),
    )
    .await;
    drop(second);
    embeddedWatchResult(source.closed()).await;
}

/// Concurrent opens collapse, while a new generation or different descriptor opens a new producer.
#[tokio::test]
async fn concurrent_opens_isolate_generation_descriptor_and_completion() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, peers, mut opened) = distributionMesh().await;
    let request = embeddedChatWatch("same-id", "chat", "response");
    let (first, second) = tokio::join!(
        subscribe(&routers[0], request.clone(), 1),
        subscribe(&routers[1], request.clone(), 1)
    );
    let (mut first, mut second) = (first.unwrap(), second.unwrap());
    let source = embeddedWatchResult(opened.recv()).await.unwrap();
    let _next = subscribe(&routers[1], request.clone(), 2).await.unwrap();
    let _other = subscribe(&routers[0], embeddedChatWatch("other", "chat", "other"), 1)
        .await
        .unwrap();
    assert_eq!(peers[2].watchOpens.load(Ordering::SeqCst), 3);
    source
        .send(event(&request, CoreEventKind::Completed, CoreValue::Null))
        .unwrap();
    for stream in [&mut first, &mut second] {
        expectEvent(stream, "same-id", CoreEventKind::Completed, CoreValue::Null).await;
        assert!(embeddedWatchResult(stream.recv()).await.is_none());
    }
    embeddedWatchResult(source.closed()).await;
}

/// A late StateFlow listener starts at the reconstructed snapshot, never at a bare delta.
#[tokio::test]
async fn state_join_uses_current_snapshot_and_target_checks_each_origin() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, peers, mut opened) = distributionMesh().await;
    let state = |id: &str| {
        CoreWatchRequest::new(
            id,
            CORE_INTERNAL_TARGET,
            "chatMessagesFlow",
            CoreValue::Map(BTreeMap::from([(
                "chatId".into(),
                CoreValue::String("chat".into()),
            )])),
        )
    };
    let request = state("first");
    let mut first = subscribe(&routers[0], request.clone(), 1).await.unwrap();
    let source = embeddedWatchResult(opened.recv()).await.unwrap();
    let value = |number| {
        CoreValue::List(vec![
            CoreValue::String("x".repeat(1024)),
            CoreValue::Signed(number),
        ])
    };
    source
        .send(event(&request, CoreEventKind::Snapshot, value(1)))
        .unwrap();
    let (kind, delta) = CoreValue::incrementalEvent(&mut Some(value(1)), value(2));
    assert_eq!(kind, CoreEventKind::Delta);
    source.send(event(&request, kind, delta.clone())).unwrap();
    expectEvent(&mut first, "first", CoreEventKind::Snapshot, value(1)).await;
    expectEvent(&mut first, "first", CoreEventKind::Delta, delta).await;
    let mut late = subscribe(&routers[1], state("late"), 1).await.unwrap();
    expectEvent(&mut late, "late", CoreEventKind::Snapshot, value(2)).await;
    let disconnect = routers[0]
        .networkControlStore
        .disconnectNode(routers[1].localNodeId()).await
        .unwrap();
    routers[3]
        .networkControlStore
        .applySyncedOperation(&disconnect).await
        .unwrap();
    let denied = subscribe(&routers[1], state("denied"), 1)
        .await
        .err()
        .unwrap();
    assert_eq!(denied.code, "ORIGIN_CORE_NODE_REVOKED");
    source
        .send(event(&request, CoreEventKind::Changed, value(3)))
        .unwrap();
    expectEvent(&mut first, "first", CoreEventKind::Changed, value(3)).await;
    assert_eq!(peers[2].watchOpens.load(Ordering::SeqCst), 1);
    drop(source);
    assert!(embeddedWatchResult(first.recv()).await.is_none());
}

/// An exhausted replay budget seals only that group; the next open must receive a complete source.
#[tokio::test]
async fn sealed_prefix_never_joins_a_partial_history() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, peers, mut opened) = distributionMesh().await;
    let request = embeddedChatWatch("source", "chat", "long");
    let mut first = subscribe(&routers[2], request.clone(), 1).await.unwrap();
    let source = embeddedWatchResult(opened.recv()).await.unwrap();
    let large = CoreValue::Bytes(vec![7; 4 * 1024 * 1024].into());
    source
        .send(event(&request, CoreEventKind::Changed, large.clone()))
        .unwrap();
    source
        .send(event(
            &request,
            CoreEventKind::Changed,
            CoreValue::Signed(1),
        ))
        .unwrap();
    expectEvent(&mut first, "source", CoreEventKind::Changed, large).await;
    expectEvent(
        &mut first,
        "source",
        CoreEventKind::Changed,
        CoreValue::Signed(1),
    )
    .await;
    let mut late = subscribe(&routers[2], embeddedChatWatch("late", "chat", "long"), 1)
        .await
        .unwrap();
    assert_eq!(peers[2].watchOpens.load(Ordering::SeqCst), 2);
    let fresh = embeddedWatchResult(opened.recv()).await.unwrap();
    fresh
        .send(event(
            &request,
            CoreEventKind::Changed,
            CoreValue::Signed(2),
        ))
        .unwrap();
    expectEvent(
        &mut late,
        "late",
        CoreEventKind::Changed,
        CoreValue::Signed(2),
    )
    .await;
    drop(first);
    embeddedWatchResult(source.closed()).await;
    assert!(!fresh.is_closed());
}

/// Backpressure terminates only the stalled queue and does not turn EOF into Completed.
#[tokio::test]
async fn slow_listener_does_not_block_or_skip_for_a_live_listener() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, peers, mut opened) = distributionMesh().await;
    let request = CoreWatchRequest::new(
        "slow",
        CORE_INTERNAL_TARGET,
        "chatMessagesFlow",
        CoreValue::Map(BTreeMap::from([(
            "chatId".into(),
            CoreValue::String("chat".into()),
        )])),
    );
    let mut slow = subscribe(&routers[2], request.clone(), 1).await.unwrap();
    let mut fast = subscribe(
        &routers[2],
        CoreWatchRequest {
            requestId: operit_link::CoreRequestId::new("fast"),
            ..request.clone()
        },
        1,
    )
    .await
    .unwrap();
    let source = embeddedWatchResult(opened.recv()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        for number in 0..600 {
            let kind = if number == 0 {
                CoreEventKind::Snapshot
            } else {
                CoreEventKind::Changed
            };
            source
                .send(event(&request, kind, CoreValue::Signed(number)))
                .unwrap();
            assert_eq!(
                receiveEvent(&mut fast).await.value,
                CoreValue::Signed(number)
            );
        }
        assert!(!source.is_closed());
        drop(fast);
        source.closed().await;
        let mut received = 0;
        while let Some(event) = slow.recv().await {
            assert_eq!(event.value, CoreValue::Signed(received));
            received += 1;
        }
        assert!(received > 0 && received < 600);
    })
    .await
    .unwrap();
    assert_eq!(peers[2].watchOpens.load(Ordering::SeqCst), 1);
}
