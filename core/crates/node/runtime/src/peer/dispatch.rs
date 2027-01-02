//! 已鉴权 Link 会话：路由元数据留在标准 args 中，执行仍使用既有 CoreLinkSession。
use super::*;
use super::crypto::EncodedMessage;
use futures_util::{stream::{self, FuturesUnordered}, FutureExt, Stream, StreamExt};

/// Both native maps and MessagePack struct sequences carry payload args in this slot.
/// Move the owned subtree aside while Serde validates the remaining route metadata.
fn routedArgs(value: &mut CoreValue) -> Option<&mut CoreValue> {
    let payload = match value {
        CoreValue::Map(fields) => fields.get_mut("payload"),
        CoreValue::List(fields) if fields.len() == 6 => fields.get_mut(5),
        _ => None,
    }?;
    match payload {
        CoreValue::Map(fields) => fields.get_mut("args"),
        CoreValue::List(fields) if fields.len() == 4 => fields.get_mut(3),
        _ => None,
    }
}
fn encodeRouted<T: Clone + serde::Serialize>(
    mut request: RoutedCoreRequest<T>, args: fn(&mut T) -> &mut CoreValue,
) -> Result<T, CoreLinkError> {
    let payload = std::mem::replace(args(&mut request.payload), CoreValue::Null);
    let mut wire = request.payload.clone();
    let mut envelope = toCoreValue(request).map_err(|failure| error(failure.to_string()))?;
    *routedArgs(&mut envelope).ok_or_else(|| error("Missing routed args"))? = payload;
    *args(&mut wire) = envelope;
    Ok(wire)
}
fn decodeRouted<T: serde::de::DeserializeOwned>(
    mut envelope: CoreValue, args: fn(&mut T) -> &mut CoreValue,
) -> Result<RoutedCoreRequest<T>, CoreLinkError> {
    let payload = routedArgs(&mut envelope).map(|value| std::mem::replace(value, CoreValue::Null));
    let mut request: RoutedCoreRequest<T> = fromCoreValue(envelope).map_err(|failure| error(failure.to_string()))?;
    if let Some(payload) = payload { *args(&mut request.payload) = payload; }
    Ok(request)
}
pub(super) fn routedCall(request: RoutedCoreRequest<CoreCallRequest>) -> Result<CoreCallRequest, CoreLinkError> {
    encodeRouted(request, |request| &mut request.args)
}
pub(super) fn routedWatch(request: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreWatchRequest, CoreLinkError> {
    encodeRouted(request, |request| &mut request.args)
}
fn routedPush(request: RoutedCoreRequest<CorePushRequest>) -> Result<CorePushRequest, CoreLinkError> {
    encodeRouted(request, |request| &mut request.args)
}
struct RoutedClient { router: Weak<dyn PeerRouter>, peer: String }
impl RoutedClient {
    fn router(&self) -> Result<Arc<dyn PeerRouter>, CoreLinkError> {
        self.router.upgrade().ok_or_else(|| CoreLinkError::new("PEER_ROUTER_CLOSED", "Peer router was released"))
    }
}
#[async_trait(?Send)]
impl CoreLinkClient for RoutedClient {
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        let id = request.requestId.clone();
        let routed = decodeRouted::<CoreCallRequest>(request.args, |request| &mut request.args);
        match routed {
            Ok(r) if r.payload.requestId == id => match self.router() {
                Ok(router) => router.routedCall(self.peer.clone(), r).await,
                Err(e) => CoreCallResponse::err(id, e),
            },
            Ok(_) => CoreCallResponse::err(id, error("Routed correlation mismatch")),
            Err(e) => CoreCallResponse::err(id, e),
        }
    }
    async fn watchSnapshot(&mut self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        let r: RoutedCoreRequest<CoreWatchRequest> = decodeRouted(request.args, |request: &mut CoreWatchRequest| &mut request.args)?;
        if r.payload.requestId != request.requestId { return Err(error("Routed correlation mismatch")); }
        self.router()?.routedWatchSnapshot(self.peer.clone(), r).await
    }
    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        let r: RoutedCoreRequest<CoreWatchRequest> = decodeRouted(request.args, |request: &mut CoreWatchRequest| &mut request.args)?;
        if r.payload.requestId != request.requestId { return Err(error("Routed correlation mismatch")); }
        self.router()?.routedWatch(self.peer.clone(), r).await
    }
    async fn openPush(&mut self, request: CorePushRequest) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let r: RoutedCoreRequest<CorePushRequest> = decodeRouted(request.args, |request: &mut CorePushRequest| &mut request.args)?;
        if r.payload.requestId != request.requestId { return Err(error("Routed correlation mismatch")); }
        self.router()?.routedOpenPush(self.peer.clone(), r).await
    }
}
#[derive(Clone, Copy)]
pub(super) enum Authorization { Inbound, Outbound, Space }

/// Shares active inbound operation counts with the connection lifecycle owner.
#[derive(Default)]
pub(super) struct LinkActivity {
    calls: std::sync::atomic::AtomicUsize,
    streams: std::sync::atomic::AtomicUsize,
}
impl LinkActivity {
    /// Keeps long calls, Watches and Pushes attached to their current carrier.
    pub(super) fn isIdle(&self) -> bool {
        self.calls.load(std::sync::atomic::Ordering::Relaxed) == 0
            && self.streams.load(std::sync::atomic::Ordering::Relaxed) == 0
    }
}
struct ActiveCall(Arc<LinkActivity>);
impl Drop for ActiveCall {
    /// Releases operation ownership even when an inbound call is cancelled.
    fn drop(&mut self) { self.0.calls.fetch_sub(1, std::sync::atomic::Ordering::Relaxed); }
}

/// Answers the inbound direction of one authenticated channel: requests are
/// executed here and watch events are flushed by whoever drives the frames.
/// Vendored to both roles so the dialing side can be called back over the
/// connection it opened, instead of dialing an address that may not be
/// routable from here.
pub(super) struct InboundSide {
    service: HostRuntimePeerService, peer: String, sessionId: String, authorization: Authorization,
    session: CoreLinkSession<RoutedClient>,
    pub(super) activity: Arc<LinkActivity>,
}
impl InboundSide {
    /// Identifies the authenticated peer for carrier lifecycle diagnostics.
    pub(super) fn peerNodeId(&self) -> &str {
        &self.peer
    }

    /// Creates one dispatcher bound to the authenticated pairing direction.
    pub(super) fn new(service: HostRuntimePeerService, peer: String, sessionId: String, authorization: Authorization) -> Self {
        let session = CoreLinkSession::new(RoutedClient { router: service.state.router.clone(), peer: peer.clone() }, 32);
        Self { service, peer, sessionId, authorization, session, activity: Arc::new(LinkActivity::default()) }
    }
    /// Re-checks the channel's authorization before one business entry. Every
    /// entry re-confirms it: a revocation must not be bypassed by a connection
    /// that is already open.
    pub(super) fn validate(&self) -> Result<(), CoreLinkError> {
        self.service.requirePeerConnectionAllowed(&self.peer)?;
        let valid = match self.authorization {
            Authorization::Inbound => self.service.inboundCredential(&self.sessionId)?
                .is_some_and(|credential| credential.deviceId == self.peer && credential.pairingServiceVersion == PAIRING_SERVICE_VERSION),
            Authorization::Outbound => self.service.outbound(&self.peer).is_ok_and(|credential| credential.sessionId == self.sessionId),
            Authorization::Space => self.service.validateSpaceCredential(&self.peer, &self.sessionId).is_ok(),
        };
        if !valid { return Err(error("Inbound authorization revoked")); }
        Ok(())
    }


}

/// Drives the authenticated dispatcher directly in transport-independent tests.
#[cfg(test)]
pub(super) async fn serve(service: HostRuntimePeerService, channel: Arc<Channel>, peer: String, sessionId: String) -> Result<(), CoreLinkError> {
    let incoming = stream::unfold(channel.clone(), |channel| async move {
        channel.receive().await.transpose().map(|message| (message.and_then(EncodedMessage::new), channel))
    });
    let side = InboundSide::new(service, peer, sessionId, Authorization::Inbound);
    serveIncoming(side, incoming, |messages| channel.sendEncodedBatch(messages)).await
}

/// Calls have no session stream state. Preserve routing/correlation checks while
/// allowing a constrained local handler to encode its typed result directly.
async fn executeCall(side: &InboundSide, request: CoreCallRequest, compact: bool) -> Result<EncodedMessage<CoreLinkResponse>, CoreLinkError> {
    side.activity.calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _active = ActiveCall(side.activity.clone());
    let id = request.requestId.clone();
    let response = match decodeRouted::<CoreCallRequest>(request.args, |request| &mut request.args) {
        Ok(routed) if routed.payload.requestId == id && routed.payload.target == crate::PeerRouter::SPACE_CONNECTION_TARGET
            && routed.payload.methodName == "topology" => {
            let result = async {
                if routed.targetNodeId != side.service.state.nodeId || routed.originNodeId != side.peer
                    || routed.ttl != 0 || routed.routeKind != RoutedCoreRequestKind::Target
                    || side.service.router()?.spaceChannelScope(&side.peer)?.as_ref() != Some(&routed.spaceId) {
                    return Err(error("Topology exchange requires a direct admitted Space channel"));
                }
                side.service.exchangeConnectionTopology(&side.peer, routed.payload.args).await
            }.await;
            CoreCallResponse { requestId: id, result }
        },
        Ok(routed) if routed.payload.requestId == id => match side.service.state.router.upgrade() {
            Some(router) => {
                if compact {
                    if let Some(encoded) = router.prepareRoutedCall(&side.peer, &routed).await { return encoded.map(EncodedMessage::fromBytes); }
                }
                router.routedCall(side.peer.clone(), routed).await
            },
            None => CoreCallResponse::err(id, CoreLinkError::new("PEER_ROUTER_CLOSED", "Peer router was released")),
        },
        Ok(_) => CoreCallResponse::err(id, error("Routed correlation mismatch")),
        Err(error) => CoreCallResponse::err(id, error),
    };
    EncodedMessage::new(CoreLinkResponse::Call(response))
}

/// Calls have independent correlations and may forward through this same carrier.
/// Serializing them creates wait cycles while routes change. Stream state remains
/// owned by one session so Watch/Push operations retain their connection order.
fn encodeResponses(responses: Vec<CoreLinkResponse>) -> Result<Vec<Vec<u8>>, CoreLinkError> {
    responses.into_iter().map(|response| encodeLink(response).map_err(|failure| error(failure.to_string()))).collect()
}

pub(super) async fn serveIncoming<I, S, F>(
    side: InboundSide, incoming: I, send: S,
) -> Result<(), CoreLinkError>
where
    I: Stream<Item = Result<EncodedMessage<PeerMessage>, CoreLinkError>>,
    S: Fn(Vec<Vec<u8>>) -> F,
    F: std::future::Future<Output = Result<(), CoreLinkError>>,
{
    let scheduler = side.service.state.host.hostRuntimeTaskSchedulerHost.clone()
        .ok_or_else(|| error("Host scheduler is not installed"))?;
    let compact = side.service.state.host.runtimeStorageHost.as_ref().is_some_and(|storage| !storage.retainPreferencesCache());
    // Stream ordering stays independent of Calls, including forwarded Calls that
    // release an opening Watch or a backpressured Push on this same carrier.
    let mut session = InboundSide::new(side.service.clone(), side.peer.clone(), side.sessionId.clone(), side.authorization);
    session.activity = side.activity.clone();
    let (requests, queue) = tokio::sync::mpsc::channel::<EncodedMessage<CoreLinkRequest>>(64);
    let (watch_budget, budget) = tokio::sync::watch::channel(true);
    let sessions = stream::unfold((session, queue, budget), |(mut session, mut queue, mut budget)| async move {
        enum Item { Request(Option<EncodedMessage<CoreLinkRequest>>), Event(Option<Vec<CoreLinkResponse>>) }
        let item = loop {
            if !session.session.hasWatches() { break Item::Request(queue.recv().await); }
            let allow_watch = *budget.borrow_and_update();
            tokio::select! {
                biased;
                request = queue.recv() => break Item::Request(request),
                _ = budget.changed() => continue,
                event = session.session.nextWatchBatch(), if allow_watch => break Item::Event(event),
            }
        };
        let response = match item {
            Item::Request(Some(request)) => match session.validate().and_then(|_| request.decodeWith(decodeLinkRequest)) {
                Err(error) => Err(error),
                Ok(request) => {
                    let mut responses = vec![session.session.dispatch(request).await];
                    if *budget.borrow() {
                        if let Some(Some(events)) = session.session.nextWatchBatch().now_or_never() { responses.extend(events); }
                    }
                    encodeResponses(responses)
                }
            },
            Item::Event(Some(events)) => encodeResponses(events)
                .and_then(|encoded| session.validate().map(|_| encoded)),
            _ => return None,
        };
        session.activity.streams.store(session.session.streamCount(), std::sync::atomic::Ordering::Relaxed);
        Some((response, (session, queue, budget)))
    });
    futures_util::pin_mut!(incoming, sessions);
    type Reply = Result<EncodedMessage<CoreLinkResponse>, CoreLinkError>;
    let mut calls = FuturesUnordered::<tokio::sync::oneshot::Receiver<Reply>>::new();
    let mut writing = FuturesUnordered::new();
    let mut pending = std::collections::VecDeque::<Vec<Vec<u8>>>::new();
    let mut pending_bytes = 0usize;
    loop {
        if writing.is_empty() {
            if let Some(batch) = pending.pop_front() {
                pending_bytes -= batch.iter().map(Vec::len).sum::<usize>();
                writing.push(send(batch));
            }
        }
        watch_budget.send_if_modified(|available| {
            let next = pending_bytes < 256 * 1024 && pending.len() < 32;
            let changed = *available != next; *available = next; changed
        });
        enum Incoming {
            Message(Option<Result<EncodedMessage<PeerMessage>, CoreLinkError>>),
            Response(Result<Reply, tokio::sync::oneshot::error::RecvError>),
            Session(Option<Result<Vec<Vec<u8>>, CoreLinkError>>),
            Written(Result<(), CoreLinkError>),
        }
        let item = tokio::select! {
            message = incoming.next() => Incoming::Message(message),
            Some(response) = calls.next(), if !calls.is_empty() && pending.len() < 64 => Incoming::Response(response),
            response = sessions.next(), if pending.len() < 64 => Incoming::Session(response),
            Some(result) = writing.next(), if !writing.is_empty() => Incoming::Written(result),
        };
        // Queued messages retain only their encoded frame on every Host.
        // Recheck revocation at the original boundary, before any request entry
        // or response transmission, without another full tree in memory.
        side.validate()?;
        let responses = match item {
            Incoming::Message(Some(Ok(mut message))) => {
                if let Some(header) = message.callHeader()?.filter(|header| header.request) {
                    if calls.len() >= 64 { return Err(error("Inbound Call capacity exceeded")); }
                    let service = side.service.clone();
                    let peer = side.peer.clone();
                    let sessionId = side.sessionId.clone();
                    let authorization = side.authorization;
                    let activity = side.activity.clone();
                    let id = header.requestId;
                    let (mut completed, result) = tokio::sync::oneshot::channel();
                    scheduler.scheduleHostRuntimeBlockingAsyncTask("peer-inbound-call", Box::new(move || Box::pin(async move {
                        let mut call = InboundSide::new(service, peer, sessionId, authorization);
                        call.activity = activity;
                        tokio::select! {
                            biased;
                            _ = completed.closed() => {},
                            response = async {
                                if let Err(error) = call.validate() {
                                    return EncodedMessage::new(CoreLinkResponse::Call(CoreCallResponse::err(id, error)));
                                }
                                if compact {
                                    if let Some(router) = call.service.state.router.upgrade() {
                                        if let Some(encoded) = router.prepareEncodedCall(&call.peer, message.bytesMut()).await { return encoded.map(EncodedMessage::fromBytes); }
                                    }
                                }
                                match message.decodeWith(PeerMessage::decode) {
                                    Ok(PeerMessage::Request(CoreLinkRequest::Call(request))) => executeCall(&call, request, compact).await,
                                    Ok(_) => EncodedMessage::new(CoreLinkResponse::Call(CoreCallResponse::err(id, error("Expected inbound Call")))),
                                    Err(error) => EncodedMessage::new(CoreLinkResponse::Call(CoreCallResponse::err(id, error))),
                                }
                            } => { let _ = completed.send(response); },
                        }
                    }))).map_err(|failure| error(failure.to_string()))?;
                    calls.push(result);
                    continue;
                }
                if message.isResponse()? { return Err(error("Unexpected inbound Link response")); }
                requests.try_send(EncodedMessage::fromBytes(message.intoBytes()))
                    .map_err(|_| error("Inbound stream dispatcher capacity exceeded"))?;
                continue;
            },
            Incoming::Message(Some(Err(error))) | Incoming::Session(Some(Err(error))) => return Err(error),
            Incoming::Message(None) | Incoming::Session(None) => break,
            Incoming::Written(result) => { result?; continue; },
            Incoming::Response(response) => vec![response.map_err(|_| error("Inbound Call task stopped"))??.intoBytes()],
            Incoming::Session(Some(Ok(responses))) => responses,
        };
        pending_bytes += responses.iter().map(Vec::len).sum::<usize>();
        pending.push_back(responses);
    }
    Ok(())
}

pub(super) async fn watchSnapshot(service: &HostRuntimePeerService, node: &str, request: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEvent, CoreLinkError> {
    let channel = service.acquireChannel(node).await?;
    let id = request.payload.requestId.clone();
    let result = channel.exchange(CoreLinkRequest::Watch(CoreLinkWatchRequest::Snapshot(routedWatch(request)?))).await?;
    match result {
        CoreLinkResponse::Watch { requestId, result: Ok(CoreLinkWatchResponse::Snapshot(event)) } if requestId == id => Ok(event),
        CoreLinkResponse::Watch { result: Err(error), .. } => Err(error),
        _ => Err(error("Watch snapshot response mismatch")),
    }
}
pub(super) async fn watch(service: &HostRuntimePeerService, node: &str, request: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEventStream, CoreLinkError> {
    let channel = service.acquireChannel(node).await?;
    channel.openWatch(routedWatch(request)?).await
}
// Each synchronization item carries at most 1 MiB. Other Push users need immediate acceptance.
const SYNC_PUSH_WINDOW: usize = 4;

struct Push {
    channel: Option<Arc<MultiplexedChannel>>,
    scheduler: Arc<dyn operit_host_api::HostRuntimeTaskSchedulerHost>,
    id: String,
    next: u64,
    window: usize,
    pending: std::collections::VecDeque<(u64, crypto::PendingReply)>,
}

impl Push {
    /// Keep the oldest reply in the queue across cancellation until it is actually received.
    async fn acceptNext(&mut self) -> Result<(), CoreLinkError> {
        let (sequence, reply) = self.pending.front_mut().unwrap();
        match reply.receive().await? {
            CoreLinkResponse::Push { pushId, result: Ok(CoreLinkPushResponse::ItemAccepted { sequence: accepted }) }
                if pushId == self.id && accepted == *sequence => { self.pending.pop_front(); Ok(()) },
            CoreLinkResponse::Push { result: Err(error), .. } => Err(error),
            _ => Err(error("Push sequence response mismatch")),
        }
    }
}

#[async_trait]
impl CoreLinkPushSession for Push {
    /// Keep writes ordered and let blob data use the link while earlier acknowledgements travel back.
    async fn send(&mut self, args: CoreValue) -> Result<(), CoreLinkError> {
        let sequence = self.next;
        let next = sequence.checked_add(1).ok_or_else(|| error("Push sequence exhausted"))?;
        let channel = self.channel.as_ref().ok_or_else(|| error("Push session is closed"))?;
        let item = CorePushItem { pushId: self.id.clone(), sequence, args };
        let reply = channel.beginExchange(CoreLinkRequest::Push(CoreLinkPushRequestMessage::Item(item)), self.window).await?;
        self.pending.push_back((sequence, reply));
        self.next = next;
        if self.pending.len() >= self.window { self.acceptNext().await?; }
        Ok(())
    }

    /// Drain all item acknowledgements before asking the receiver to commit the stream.
    async fn close(mut self: Box<Self>) -> Result<(), CoreLinkError> {
        while !self.pending.is_empty() { self.acceptNext().await?; }
        let channel = self.channel.take().ok_or_else(|| error("Push session is closed"))?;
        channel.outgoingPushes.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        let result = channel.exchange(CoreLinkRequest::Push(CoreLinkPushRequestMessage::Close {
            pushId: self.id.clone(),
        })).await;
        match result? {
            CoreLinkResponse::Push { pushId, result: Ok(CoreLinkPushResponse::Closed) } if pushId == self.id => Ok(()),
            CoreLinkResponse::Push { result: Err(error), .. } => Err(error),
            _ => Err(error("Push close response mismatch")),
        }
    }
}
impl Drop for Push {
    /// Releases only this logical Push while retaining the peer carrier.
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.outgoingPushes.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            let pushId = self.id.clone();
            let scheduler = self.scheduler.clone();
            let _ = self.scheduler.scheduleHostRuntimeAsyncTask("peer-push-close", Box::new(move || Box::pin(async move {
                // Reserve the close after any abandoned item replies on this same ordered stream.
                let _ = crate::host_time::withScheduler(scheduler.as_ref(), std::time::Duration::from_secs(10), async {
                    let close = CoreLinkRequest::Push(CoreLinkPushRequestMessage::Close { pushId });
                    channel.beginExchange(close, SYNC_PUSH_WINDOW + 1).await?.receive().await
                }).await;
            })));
        }
    }
}
pub(super) async fn openPush(service: &HostRuntimePeerService, node: &str, request: RoutedCoreRequest<CorePushRequest>) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
    let scheduler = service.state.host.hostRuntimeTaskSchedulerHost.clone().ok_or_else(|| error("Host scheduler missing"))?;
    let channel = service.acquireChannel(node).await?;
    openChannelPush(channel, scheduler, request).await
}

/// Open an ordered stream on the carrier selected for this route.
pub(super) async fn openChannelPush(
    channel: Arc<MultiplexedChannel>, scheduler: Arc<dyn operit_host_api::HostRuntimeTaskSchedulerHost>,
    request: RoutedCoreRequest<CorePushRequest>,
) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
    let id = request.payload.requestId.0.clone();
    let window = if request.payload.target == crate::PeerRouter::NODE_SYNC_TARGET { SYNC_PUSH_WINDOW } else { 1 };
    match channel.exchange(CoreLinkRequest::Push(CoreLinkPushRequestMessage::Open(routedPush(request)?))).await? {
        CoreLinkResponse::Push { pushId, result: Ok(CoreLinkPushResponse::Opened) } if pushId == id => {
            channel.outgoingPushes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(Box::new(Push { channel: Some(channel), scheduler, id, next: 0, window, pending: Default::default() }))
        },
        CoreLinkResponse::Push { result: Err(error), .. } => Err(error),
        _ => Err(error("Push open response mismatch")),
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;

    /// Preserves the resolved Binding generation across the actual routed Watch wire envelope.
    #[test]
    fn binding_watch_generation_round_trips_through_link() {
        let route = RoutedCoreRequest {
            spaceId: "space".into(), originNodeId: "leaf".into(), targetNodeId: "owner".into(),
            ttl: 3, routeKind: RoutedCoreRequestKind::BindingWatch { generation: 42 },
            payload: CoreWatchRequest::new("watch", "service", "state", CoreValue::emptyMap()),
        };
        let wire = routedWatch(route.clone()).unwrap();
        let decoded: CoreWatchRequest = decodeLink(&encodeLink(wire).unwrap()).unwrap();
        let request = decodeRouted::<CoreWatchRequest>(decoded.args, |payload| &mut payload.args).unwrap();
        assert_eq!(request, route);
    }

    fn request() -> RoutedCoreRequest<CoreCallRequest> {
        RoutedCoreRequest {
            spaceId: "space".into(), originNodeId: "origin".into(), targetNodeId: "target".into(),
            ttl: 8, routeKind: RoutedCoreRequestKind::Target,
            payload: CoreCallRequest::new("id", "test", "call", CoreValue::List(vec![CoreValue::String("owned payload".repeat(100))])),
        }
    }
    fn pointer(value: &CoreValue) -> *const u8 {
        match value { CoreValue::List(items) => match &items[0] {
            CoreValue::String(value) => value.as_ptr(), _ => panic!("string expected"),
        }, _ => panic!("list expected") }
    }
    #[test]
    fn routing_moves_args_without_changing_wire_or_metadata_validation() {
        let original = request();
        let expected = toCoreValue(original.clone()).unwrap();
        let before = pointer(&original.payload.args);
        let mut encoded = routedCall(original.clone()).unwrap();
        assert_eq!(encoded.args, expected);
        let moved = routedCall(original).unwrap();
        let decoded = decodeRouted::<CoreCallRequest>(moved.args, |r| &mut r.args).unwrap();
        assert_eq!(pointer(&decoded.payload.args), before);
        assert_eq!(decoded, request());
        // Native maps and wire struct sequences must both preserve the subtree.
        let original = request();
        let mut sequence = CoreValue::List(vec![
            CoreValue::String(original.spaceId), CoreValue::String(original.originNodeId), CoreValue::String(original.targetNodeId),
            CoreValue::Unsigned(original.ttl.into()), CoreValue::String("Target".into()),
            CoreValue::List(vec![CoreValue::String(original.payload.requestId.0), CoreValue::String(original.payload.target),
                CoreValue::String(original.payload.methodName), original.payload.args]),
        ]);
        let before = pointer(routedArgs(&mut sequence).unwrap());
        let decoded = decodeRouted::<CoreCallRequest>(sequence, |r| &mut r.args).unwrap();
        assert_eq!(pointer(&decoded.payload.args), before);
        assert_eq!(decoded, request());
        if let CoreValue::Map(fields) = &mut encoded.args { fields.insert("ttl".into(), CoreValue::String("bad ttl".into())); }
        assert!(decodeRouted::<CoreCallRequest>(encoded.args, |r| &mut r.args).is_err());
    }
}
