//! Shares physical Space watches after routing, without merging logical Binding lifetimes.
use super::{embeddedStreamArguments, embeddedStreamSourceRoute, CoreNodeRouter};
use crate::RuntimePeerService::RuntimePeerService;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_link::{
    encodeLink, encodedLinkSize, nextCoreRouteRequestId, CoreCallRequest, CoreEvent, CoreEventKind,
    CoreEventStream, CoreLinkError, CoreRequestId, CoreValue, CoreWatchRequest, RoutedCoreRequest,
    RoutedCoreRequestKind, CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT, CORE_STREAM_TARGET,
};
use operit_util::AppLogger::AppLogger;
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use tokio::sync::{mpsc, oneshot, Mutex};

pub(super) const ADMISSION_TARGET: &str = "node.space.watch";
const MAX_PREFIX_EVENTS: usize = 1024;
const MAX_PREFIX_BYTES: usize = 4 * 1024 * 1024;
const LIVE_QUEUE_CAPACITY: usize = 512;

type Watch = RoutedCoreRequest<CoreWatchRequest>;
type Joins = mpsc::UnboundedSender<Subscriber>;
type Output = mpsc::Sender<Arc<CoreEvent>>;
type Routes = BTreeMap<Vec<u8>, Weak<Joins>>;

#[derive(Clone, Default)]
pub(super) struct WatchDistribution {
    routes: Arc<Mutex<Routes>>,
}

struct Subscriber {
    ready: oneshot::Sender<Result<(), CoreLinkError>>,
    events: mpsc::Sender<Arc<CoreEvent>>,
}

enum Replay {
    State(Option<CoreEvent>),
    Prefix {
        events: Vec<Arc<CoreEvent>>,
        bytes: usize,
    },
    Sealed,
}

impl Replay {
    /// Only StateFlow and stable descriptors carried by StateFlow have replay semantics.
    fn forWatch(request: &Watch) -> Option<Self> {
        if !matches!(
            request.routeKind,
            RoutedCoreRequestKind::SpaceRoute | RoutedCoreRequestKind::BindingWatch { .. }
        ) {
            return None;
        }
        let payload = &request.payload;
        if payload.target != CORE_STREAM_TARGET {
            let route = crate::generated_space_watch_route(payload)?;
            return crate::generated_space_state_watch(route.methodName)
                .then_some(Self::State(None));
        }
        let args = embeddedStreamArguments(payload).ok()?;
        let route = embeddedStreamSourceRoute(payload).ok()?;
        (payload.propertyName == "openCoreStream"
            && matches!(args.get("streamId"), Some(CoreValue::String(id)) if !id.is_empty())
            && matches!(args.get(CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT), Some(CoreValue::String(mode)) if mode == "watch")
            && crate::generated_space_state_watch(route.methodName))
            .then(|| Self::Prefix { events: Vec::new(), bytes: 0 })
    }

    /// Reserves replay space only on streams that need the complete ordered prefix.
    fn capacity(&self) -> usize {
        match self {
            Self::Prefix { .. } => MAX_PREFIX_EVENTS + LIVE_QUEUE_CAPACITY,
            Self::State(_) | Self::Sealed => LIVE_QUEUE_CAPACITY,
        }
    }

    /// Advances the join boundary without altering the events sent to existing observers.
    fn record(&mut self, event: &Arc<CoreEvent>) -> Result<(), String> {
        match self {
            Self::State(snapshot) => match event.kind {
                CoreEventKind::Delta => {
                    let base = snapshot.as_mut().ok_or("State delta before snapshot")?;
                    let value = std::mem::replace(&mut base.value, CoreValue::Null);
                    base.value = value
                        .materialize()
                        .map_err(|error| error.to_string())?
                        .intoIncrementalDelta(&event.value)?;
                }
                CoreEventKind::Snapshot | CoreEventKind::Changed => {
                    *snapshot = Some(CoreEvent {
                        kind: CoreEventKind::Snapshot,
                        ..event.as_ref().clone()
                    });
                }
                CoreEventKind::Completed => {}
            },
            Self::Prefix { events, bytes } => {
                *bytes += encodedLinkSize(event.as_ref()).map_err(|error| error.to_string())?;
                events.push(event.clone());
            }
            Self::Sealed => {}
        }
        Ok(())
    }

    /// A closed cohort keeps delivering live events but never offers a truncated prefix.
    fn atLimit(&self) -> bool {
        matches!(self, Self::Prefix { events, bytes } if events.len() >= MAX_PREFIX_EVENTS || *bytes >= MAX_PREFIX_BYTES)
    }

    /// Seeds the private queue before the same worker publishes any later live event.
    fn attach(&self, subscriber: Subscriber, outputs: &mut Vec<Output>) {
        let Subscriber { events, ready } = subscriber;
        if ready.is_closed() {
            return;
        }
        match self {
            Self::State(Some(snapshot)) => {
                if events.try_send(Arc::new(snapshot.clone())).is_err() {
                    return;
                }
            }
            Self::Prefix { events: prefix, .. } => {
                for event in prefix {
                    if events.try_send(event.clone()).is_err() {
                        return;
                    }
                }
            }
            Self::State(None) => {}
            Self::Sealed => unreachable!("sealed cohorts are no longer discoverable"),
        }
        if ready.send(Ok(())).is_ok() {
            outputs.retain(|output| !output.is_closed());
            outputs.push(events);
        }
    }
}

impl CoreNodeRouter {
    /// Checks the joining origin at the producer without opening or reading a second source.
    pub(super) fn authorizeWatchJoin(
        &self,
        request: RoutedCoreRequest<CoreCallRequest>,
    ) -> Result<CoreValue, CoreLinkError> {
        if request.routeKind != RoutedCoreRequestKind::Target
            || request.payload.methodName != "authorize"
        {
            return Err(CoreLinkError::new(
                "WATCH_ADMISSION_INVALID",
                "Expected a watch admission call",
            ));
        }
        let watch = operit_link::fromCoreValue(request.payload.args)
            .map_err(|error| CoreLinkError::new("INVALID_ARGS", error.to_string()))?;
        self.requireWatchPermission(&watch, &request.originNodeId, &self.localNodeId)?;
        Ok(CoreValue::Null)
    }
}

/// Preserves the joining origin and remaining hop budget for the producer's permission check.
fn admission(request: Watch) -> Result<RoutedCoreRequest<CoreCallRequest>, CoreLinkError> {
    let args = operit_link::toCoreValue(request.payload)
        .map_err(|error| CoreLinkError::internal(error.to_string()))?;
    Ok(RoutedCoreRequest {
        spaceId: request.spaceId,
        originNodeId: request.originNodeId,
        targetNodeId: request.targetNodeId,
        ttl: request.ttl,
        routeKind: RoutedCoreRequestKind::Target,
        payload: CoreCallRequest::new(
            nextCoreRouteRequestId("watch-admission"),
            ADMISSION_TARGET,
            "authorize",
            args,
        ),
    })
}

impl WatchDistribution {
    /// Reserves a subscriber on the selected hop; only the first opens the physical watch.
    pub(super) async fn open(
        &self,
        peer: Arc<dyn RuntimePeerService>,
        next: String,
        request: Watch,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let Some(replay) = Replay::forWatch(&request) else {
            return peer.watch(&next, request).await;
        };
        let generation = peer.watchGeneration(&next)?;
        let payload = &request.payload;
        let key = encodeLink((
            &request.spaceId,
            &request.targetNodeId,
            &next,
            generation,
            request.routeKind,
            &payload.target,
            &payload.propertyName,
            &payload.args,
        ))
        .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        let id = payload.requestId.clone();
        let (events, stream) = CoreEventStream::boundedChannel(replay.capacity());
        let (ready, opened) = oneshot::channel();
        let (lease, joining) = self
            .reserve(
                key,
                Subscriber { ready, events },
                replay,
                peer.clone(),
                &next,
                &request,
            )
            .await?;
        if joining {
            let response = peer.call(&next, admission(request)?).await.result?;
            if response != CoreValue::Null {
                return Err(CoreLinkError::new(
                    "WATCH_ADMISSION_INVALID",
                    "Unexpected watch admission response",
                ));
            }
        }
        opened.await.map_err(|_| closed())??;
        if peer.watchGeneration(&next)? != generation {
            return Err(closed());
        }
        Ok(observer(stream, lease, id))
    }

    /// Publishes the opening group before network I/O, so simultaneous opens share one result.
    async fn reserve(
        &self,
        key: Vec<u8>,
        subscriber: Subscriber,
        replay: Replay,
        peer: Arc<dyn RuntimePeerService>,
        next: &str,
        request: &Watch,
    ) -> Result<(Arc<Joins>, bool), CoreLinkError> {
        let mut routes = self.routes.lock().await;
        if let Some(lease) = routes.get(&key).and_then(Weak::upgrade) {
            lease.send(subscriber).map_err(|_| closed())?;
            return Ok((lease, true));
        }
        let (sender, incoming) = mpsc::unbounded_channel();
        let lease = Arc::new(sender);
        lease.send(subscriber).map_err(|_| closed())?;
        let group = Group {
            registry: self.clone(),
            key: key.clone(),
            owner: Arc::downgrade(&lease),
            incoming,
            replay,
            outputs: Vec::new(),
        };
        let hop = next.to_owned();
        let mut physical = request.clone();
        physical.payload.requestId =
            CoreRequestId::new(nextCoreRouteRequestId("distributed-watch"));
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "core-node-watch-distribution",
                Box::new(move || {
                    Box::pin(async move {
                        let source = peer.watch(&hop, physical).await;
                        group.run(source).await;
                    })
                }),
            )
            .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        routes.insert(key, Arc::downgrade(&lease));
        Ok((lease, false))
    }
}

/// Retains the physical watch only while a downstream stream or pending opener owns a lease.
fn observer(
    stream: CoreEventStream<Arc<CoreEvent>>,
    lease: Arc<Joins>,
    id: CoreRequestId,
) -> CoreEventStream {
    stream
        .withOnClose(move || drop(lease))
        .mapWhile(move |event| {
            let mut event = Arc::unwrap_or_clone(event);
            event.requestId = Some(id.clone());
            Some(event)
        })
}

/// Reports a lost physical stream without manufacturing a successful completion.
fn closed() -> CoreLinkError {
    CoreLinkError::new(
        "PEER_WATCH_SOURCE_CLOSED",
        "Shared watch ended during admission",
    )
}

struct Group {
    registry: WatchDistribution,
    key: Vec<u8>,
    owner: Weak<Joins>,
    incoming: mpsc::UnboundedReceiver<Subscriber>,
    replay: Replay,
    outputs: Vec<Output>,
}

/// A stalled observer can retain its handle after eviction, but cannot keep an idle source alive.
async fn allClosed(outputs: &[Output]) {
    for output in outputs {
        output.closed().await;
    }
}

impl Group {
    /// Detaches only this generation and accounts for every join accepted before removal.
    async fn retire(&mut self, failure: Option<&CoreLinkError>) {
        let mut routes = self.registry.routes.lock().await;
        if routes
            .get(&self.key)
            .is_some_and(|owner| owner.ptr_eq(&self.owner))
        {
            routes.remove(&self.key);
        }
        drop(routes);
        while let Ok(subscriber) = self.incoming.try_recv() {
            match failure {
                Some(error) => {
                    let _ = subscriber.ready.send(Err(error.clone()));
                }
                None => self.replay.attach(subscriber, &mut self.outputs),
            }
        }
    }

    /// Serializes joins and updates on one Host worker without waiting on downstream queues.
    async fn run(mut self, source: Result<CoreEventStream, CoreLinkError>) {
        let mut source = match source {
            Ok(source) => source,
            Err(error) => return self.retire(Some(&error)).await,
        };
        loop {
            tokio::select! {
                biased;
                subscriber = self.incoming.recv() => {
                    let Some(subscriber) = subscriber else { break };
                    self.replay.attach(subscriber, &mut self.outputs);
                }
                _ = allClosed(&self.outputs) => break,
                event = source.recv() => {
                    let Some(event) = event else { break };
                    let event = Arc::new(event);
                    let completed = event.kind == CoreEventKind::Completed;
                    if completed { self.retire(None).await; }
                    if let Err(error) = self.replay.record(&event) {
                        AppLogger::e("WatchDistribution", &error);
                        break;
                    }
                    self.outputs.retain(|output| match output.try_send(event.clone()) {
                        Ok(()) => true,
                        Err(mpsc::error::TrySendError::Closed(_)) => false,
                        Err(mpsc::error::TrySendError::Full(_)) => {
                            AppLogger::w("WatchDistribution", "Closing slow watch subscriber: queue full");
                            false
                        }
                    });
                    if completed { return; }
                    if self.replay.atLimit() {
                        self.retire(None).await;
                        self.replay = Replay::Sealed;
                    }
                }
            }
        }
        self.retire(Some(&closed())).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Event-only services and unresolved routes never inherit StateFlow replay behavior.
    #[test]
    fn only_resolved_state_routes_are_shared() {
        let mut watch = Watch {
            spaceId: "space".into(),
            originNodeId: "client".into(),
            targetNodeId: "owner".into(),
            ttl: 1,
            routeKind: RoutedCoreRequestKind::SpaceRoute,
            payload: CoreWatchRequest::new(
                "id",
                operit_link::CORE_INTERNAL_TARGET,
                "chatMessagesFlow",
                CoreValue::emptyMap(),
            ),
        };
        assert!(matches!(
            Replay::forWatch(&watch),
            Some(Replay::State(None))
        ));
        for kind in [
            RoutedCoreRequestKind::Target,
            RoutedCoreRequestKind::SpaceBinding,
        ] {
            watch.routeKind = kind;
            assert!(Replay::forWatch(&watch).is_none());
        }
        watch.routeKind = RoutedCoreRequestKind::SpaceRoute;
        for property in [
            "terminalPtyOutput",
            "browserSessionEvents",
            "watchToolPkgRoute",
        ] {
            watch.payload.propertyName = property.into();
            assert!(Replay::forWatch(&watch).is_none());
        }
    }
}
