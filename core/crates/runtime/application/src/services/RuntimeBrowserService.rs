use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::ServiceSnapshot::{OrderedPublications, ServiceSnapshot};

use operit_host_api::HostManager::HostManager;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_host_api::{
    BrowserSessionCommand, BrowserSessionCommandResult, BrowserSessionHost, BrowserSessionInfo,
    BrowserSessionSnapshot,
};
use operit_util::stream::HotStream::MutableSharedStreamImpl;
use operit_util::stream::ReverseStream::ReverseStream;
use operit_util::stream::Stream::{CollectFuture, Stream};
use operit_util::AppLogger::AppLogger;
use serde::{Deserialize, Serialize};

const BROWSER_RUNTIME_LOG_TAG: &str = "RuntimeBrowser";
const BROWSER_RUNTIME_INTERACTION_ACTION: &str = "interact";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Published browser session metadata for attached views.
pub struct RuntimeBrowserSessionInfo {
    pub sessionId: String,
    pub currentUrl: String,
    pub title: String,
    pub userAgent: Option<String>,
    pub active: bool,
    pub canGoBack: bool,
    pub canGoForward: bool,
    pub isLoading: bool,
    pub progress: i32,
}

#[cfg(test)]
mod surface_stream_tests {
    use super::*;
    use std::{future::Future, task::{Context, Poll, Waker}};

    /// Proves pixel audiences are filtered before mailboxes and pixels are never replayed.
    #[test]
    fn compressed_frames_only_enter_the_admitted_consumer_mailbox() {
        let service_session = "browser-audience-test";
        let fast = browser_event_stream(service_session, Some("fast".into()));
        let slow = browser_event_stream(service_session, Some("slow".into()));
        let mut fast_stream = RuntimeBrowserEventStream::new((*fast).clone(), (service_session.into(), Some("fast".into())));
        let mut slow_stream = RuntimeBrowserEventStream::new((*slow).clone(), (service_session.into(), Some("slow".into())));
        let mut fast_values = Vec::new();
        let mut slow_values = Vec::new();
        let mut fast_collector = |value| fast_values.push(value);
        let mut slow_collector = |value| slow_values.push(value);
        let mut fast_future = fast_stream.collect(&mut fast_collector);
        let mut slow_future = slow_stream.collect(&mut slow_collector);
        let mut context = Context::from_waker(Waker::noop());
        assert!(fast_future.as_mut().poll(&mut context).is_pending());
        assert!(slow_future.as_mut().poll(&mut context).is_pending());
        publish_browser_event(RuntimeBrowserSessionEvent {
            sessionId: service_session.into(), eventType: "surfaceFrame".into(), session: None,
            resultJson: String::new(), frameId: Some(1), frameViewers: vec!["fast::viewer".into()],
            frameData: vec![1, 2, 3], frameCodec: Some("image/jpeg".into()),
            frameWidth: Some(1280), frameHeight: Some(720), error: None,
        }).unwrap();
        fast.close(); slow.close();
        assert_eq!(fast_future.as_mut().poll(&mut context), Poll::Ready(()));
        assert_eq!(slow_future.as_mut().poll(&mut context), Poll::Ready(()));
        drop(fast_future); drop(slow_future);
        let frames: Vec<_> = fast_values.iter().filter(|event| event.eventType == "surfaceFrame").collect();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].frameId, Some(1));
        assert_eq!(frames[0].frameViewers, ["fast::viewer"]);
        assert_eq!(frames[0].frameData, [1, 2, 3]);
        assert!(frames[0].resultJson.is_empty());
        assert!(slow_values.iter().all(|event| event.eventType == "surfaceReady"));
        assert!(fast.replay_cache().iter().all(|event| event.frameData.is_empty()));
        assert!(!BROWSER_EVENTS.read().streams.keys().any(|(session, _)| session == service_session));
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Semantic browser command submitted by a remote controller.
pub struct RuntimeBrowserCommand {
    pub action: String,
    pub sessionId: Option<String>,
    pub url: Option<String>,
    pub script: Option<String>,
    pub payloadJson: String,
    pub userAgent: Option<String>,
    pub headers: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Result returned after the owner host executes a browser command.
pub struct RuntimeBrowserCommandResult {
    pub success: bool,
    pub session: Option<RuntimeBrowserSessionInfo>,
    pub sessions: Vec<RuntimeBrowserSessionInfo>,
    pub resultJson: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Latest browser session state used when a controller attaches.
pub struct RuntimeBrowserSessionSnapshot {
    pub session: RuntimeBrowserSessionInfo,
    pub resultJson: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Browser event payload published by the owner host.
pub struct RuntimeBrowserSessionEvent {
    pub sessionId: String,
    pub eventType: String,
    pub session: Option<RuntimeBrowserSessionInfo>,
    pub resultJson: String,
    #[serde(default, with = "serde_bytes")]
    pub frameData: Vec<u8>,
    pub frameId: Option<u64>,
    #[serde(default)]
    pub frameViewers: Vec<String>,
    pub frameCodec: Option<String>,
    pub frameWidth: Option<i32>,
    pub frameHeight: Option<i32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// One framed browser event emitted over the attached Link stream.
pub struct RuntimeBrowserStreamEvent {
    pub sequence: u64,
    pub sessionId: String,
    pub eventType: String,
    pub session: Option<RuntimeBrowserSessionInfo>,
    pub resultJson: String,
    #[serde(default, with = "serde_bytes")]
    pub frameData: Vec<u8>,
    pub frameId: Option<u64>,
    #[serde(default)]
    pub frameViewers: Vec<String>,
    pub frameCodec: Option<String>,
    pub frameWidth: Option<i32>,
    pub frameHeight: Option<i32>,
    pub error: Option<String>,
}

/// Facade over owner-host browser sessions and their Link event streams.
#[derive(Clone)]
pub struct RuntimeBrowserService {
    browserSessionHost: Arc<dyn BrowserSessionHost>,
}

#[derive(Clone, Debug)]
/// Stream wrapper exposing browser events to attached remote controllers.
pub struct RuntimeBrowserEventStream {
    upstream: MutableSharedStreamImpl<RuntimeBrowserStreamEvent>,
    key: (String, Option<String>),
    registration: Option<Arc<MutableSharedStreamImpl<RuntimeBrowserStreamEvent>>>,
}

impl RuntimeBrowserEventStream {
    /// Wraps a shared browser event stream.
    pub fn new(upstream: MutableSharedStreamImpl<RuntimeBrowserStreamEvent>, key: (String, Option<String>)) -> Self {
        let registration = BROWSER_EVENTS.read().streams.get(&key).cloned();
        Self { upstream, key, registration }
    }
}

/// Removes the per-consumer registry entry once collection has released its mailbox.
struct BrowserEventSubscriptionGuard {
    key: (String, Option<String>),
    upstream: MutableSharedStreamImpl<RuntimeBrowserStreamEvent>,
    registration: Option<Arc<MutableSharedStreamImpl<RuntimeBrowserStreamEvent>>>,
}

impl Drop for BrowserEventSubscriptionGuard {
    /// Preserves another active collector sharing the same semantic consumer.
    fn drop(&mut self) {
        if let Some(registration) = &self.registration {
            BROWSER_EVENTS.update(|state| {
                if self.upstream.subscription_count() == 0
                    && state.streams.get(&self.key).is_some_and(|stream| {
                        Arc::ptr_eq(stream, registration) && stream.subscription_count() == 0
                    })
                {
                    state.streams.remove(&self.key);
                }
            });
        }
    }
}

impl Stream for RuntimeBrowserEventStream {
    type Item = RuntimeBrowserStreamEvent;

    /// Collects serialized browser events from the shared stream.
    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(Self::Item)) -> CollectFuture<'a> {
        Box::pin(async move {
            let _guard = BrowserEventSubscriptionGuard { key: self.key.clone(), upstream: self.upstream.clone(), registration: self.registration.clone() };
            self.upstream.collect(collector).await;
        })
    }
}

type BrowserStream = Arc<MutableSharedStreamImpl<RuntimeBrowserStreamEvent>>;

#[derive(Clone)]
struct BrowserPublication {
    event: Arc<RuntimeBrowserStreamEvent>,
    sequence: u64,
    streams: Vec<BrowserStream>,
    close: bool,
}

#[derive(Clone, Default)]
struct BrowserEvents {
    streams: HashMap<(String, Option<String>), BrowserStream>,
    sequence: u64,
    publications: OrderedPublications<BrowserPublication>,
}

static BROWSER_EVENTS: ServiceSnapshot<BrowserEvents> = ServiceSnapshot::empty();

/// Returns the shared stream for one browser session.
fn browser_event_stream(sessionId: &str, consumerId: Option<String>) -> BrowserStream {
    let key = (sessionId.to_string(), consumerId);
    if let Some(existing) = BROWSER_EVENTS.read().streams.get(&key) { return existing.clone(); }
    let stream = Arc::new(MutableSharedStreamImpl::new(1));
    stream.emit(RuntimeBrowserStreamEvent {
        sequence: 0, sessionId: sessionId.to_string(), eventType: "surfaceReady".into(),
        session: None, resultJson: String::new(), frameData: Vec::new(), frameId: None, frameViewers: Vec::new(),
        frameCodec: None, frameWidth: None, frameHeight: None, error: None,
    });
    BROWSER_EVENTS.update(|state| state.streams.entry(key.clone()).or_insert_with(|| stream.clone()).clone())
}

/// Publishes one owner-host browser event to attached controllers.
fn publish_browser_event(event: RuntimeBrowserSessionEvent) -> Result<(), String> {
    publish_browser_event_to_streams(event, false)
}

/// Enqueues delivery and detaches streams when the service closes their session.
fn publish_browser_event_to_streams(event: RuntimeBrowserSessionEvent, close: bool) -> Result<(), String> {
    let targeted = matches!(event.eventType.as_str(), "surfaceFrame" | "surfaceStreamError");
    let sessionId = event.sessionId.clone();
    let framed = Arc::new(RuntimeBrowserStreamEvent {
        sequence: 0,
        sessionId,
        eventType: event.eventType,
        session: event.session,
        resultJson: event.resultJson,
        frameData: event.frameData,
        frameId: event.frameId,
        frameViewers: event.frameViewers,
        frameCodec: event.frameCodec,
        frameWidth: event.frameWidth,
        frameHeight: event.frameHeight,
        error: event.error,
    });
    // Filter before entering a shared-stream mailbox, so another viewer cannot
    // bypass a slow viewer's frame/byte credits by broadcasting its pixels there.
    let drain = BROWSER_EVENTS.update(|state| {
        state.sequence = state.sequence.wrapping_add(1);
        let streams = state.streams.iter()
            .filter(|((session, consumer), _)| {
                session == &framed.sessionId && (!targeted || consumer.as_ref().is_some_and(|id| {
                    framed.frameViewers.iter().any(|viewer| {
                        viewer.split_once("::").is_some_and(|(owner, _)| owner == id)
                    })
                }))
            })
            .map(|(_, stream)| stream.clone())
            .collect();
        if close { state.streams.retain(|(session, _), _| session != &framed.sessionId); }
        state.publications.push(Arc::new(BrowserPublication {
            event: framed.clone(),
            sequence: state.sequence,
            streams,
            close,
        }))
    });
    if drain {
        while let Some(publication) = BROWSER_EVENTS.update(|state| state.publications.pop()) {
            for stream in &publication.streams {
                stream.emit_live(RuntimeBrowserStreamEvent { sequence: publication.sequence, ..(*publication.event).clone() });
                if publication.close { stream.close(); }
            }
        }
    }
    Ok(())
}

/// Builds a runtime command with common empty fields.
fn runtime_browser_command(action: &str) -> RuntimeBrowserCommand {
    RuntimeBrowserCommand {
        action: action.to_string(),
        sessionId: None,
        url: None,
        script: None,
        payloadJson: String::new(),
        userAgent: None,
        headers: BTreeMap::new(),
    }
}

/// Converts a host session into the runtime browser session model.
fn runtime_browser_session_info(session: BrowserSessionInfo) -> RuntimeBrowserSessionInfo {
    RuntimeBrowserSessionInfo {
        sessionId: session.sessionId,
        currentUrl: session.currentUrl,
        title: session.title,
        userAgent: session.userAgent,
        active: session.active,
        canGoBack: session.canGoBack,
        canGoForward: session.canGoForward,
        isLoading: session.isLoading,
        progress: session.progress,
    }
}

/// Converts an optional host session into the runtime browser model.
fn runtime_browser_session_info_option(
    session: Option<BrowserSessionInfo>,
) -> Option<RuntimeBrowserSessionInfo> {
    session.map(runtime_browser_session_info)
}

/// Converts host sessions into runtime browser session models.
fn runtime_browser_session_infos(
    sessions: Vec<BrowserSessionInfo>,
) -> Vec<RuntimeBrowserSessionInfo> {
    sessions
        .into_iter()
        .map(runtime_browser_session_info)
        .collect()
}

/// Converts a runtime browser command into a host browser command.
fn host_browser_session_command(command: RuntimeBrowserCommand) -> BrowserSessionCommand {
    BrowserSessionCommand {
        action: command.action,
        sessionId: command.sessionId,
        url: command.url,
        script: command.script,
        payloadJson: command.payloadJson,
        userAgent: command.userAgent,
        headers: command.headers,
    }
}

/// Converts a host command result into the runtime browser command model.
fn runtime_browser_command_result(
    result: BrowserSessionCommandResult,
) -> RuntimeBrowserCommandResult {
    RuntimeBrowserCommandResult {
        success: result.success,
        session: runtime_browser_session_info_option(result.session),
        sessions: runtime_browser_session_infos(result.sessions),
        resultJson: result.resultJson,
        error: result.error,
    }
}

/// Converts a host browser snapshot into the runtime snapshot model.
fn runtime_browser_session_snapshot(
    snapshot: BrowserSessionSnapshot,
) -> RuntimeBrowserSessionSnapshot {
    RuntimeBrowserSessionSnapshot {
        session: runtime_browser_session_info(snapshot.session),
        resultJson: snapshot.resultJson,
    }
}

impl RuntimeBrowserService {
    /// Creates the browser service facade.
    #[allow(non_snake_case)]
    pub fn getInstance(context: &HostManager) -> Self {
        Self {
            browserSessionHost: context
                .browserSessionHost
                .clone()
                .expect("BrowserSessionHost must be configured for RuntimeBrowserService"),
        }
    }

    /// Lists browser sessions currently owned by the owner host.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn listBrowserSessions(
        &self,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<Vec<RuntimeBrowserSessionInfo>, String>> + 'static
    {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            service
                .browserSessionHost
                .listBrowserSessions()
                .await
                .map(runtime_browser_session_infos)
                .map_err(|error| error.message)
        }
    }

    /// Creates a browser session on the owner host.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn createBrowserSession(
        &self,
        initialUrl: String,
        userAgent: Option<String>,
        headers: BTreeMap<String, String>,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<RuntimeBrowserSessionInfo, String>> + 'static
    {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            let session = service
                .browserSessionHost
                .createBrowserSession(&initialUrl, userAgent.as_deref(), headers)
                .await
                .map(runtime_browser_session_info)
                .map_err(|error| error.message)?;
            publish_browser_event(RuntimeBrowserSessionEvent {
                sessionId: session.sessionId.clone(),
                eventType: "created".to_string(),
                session: Some(session.clone()),
                resultJson: String::new(),
                frameData: Vec::new(), frameId: None, frameViewers: Vec::new(),
                frameCodec: None,
                frameWidth: None,
                frameHeight: None,
                error: None,
            })?;
            Ok(session)
        }
    }

    /// Updates browser session metadata on the owner host.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn updateBrowserSession(
        &self,
        sessionId: String,
        userAgent: Option<String>,
        headers: BTreeMap<String, String>,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<RuntimeBrowserSessionInfo, String>> + 'static
    {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            service
                .browserSessionHost
                .updateBrowserSession(&sessionId, userAgent.as_deref(), headers)
                .await
                .map(runtime_browser_session_info)
                .map_err(|error| error.message)
        }
    }

    /// Returns the shared event stream used by an attached browser controller.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute", stream)]
    pub fn browserSessionEvents(
        &self,
        sessionId: String,
        consumerId: Option<String>,
        targetNodeId: Option<String>,
    ) -> RuntimeBrowserEventStream {
        let _ = targetNodeId;
        let key = (sessionId.clone(), consumerId.clone());
        let registration = browser_event_stream(&sessionId, consumerId);
        RuntimeBrowserEventStream { upstream: (*registration).clone(), key, registration: Some(registration) }
    }

    /// Submits one semantic browser command to the owner host.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn submitBrowserCommand(
        &self,
        command: RuntimeBrowserCommand,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<RuntimeBrowserCommandResult, String>> + 'static
    {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            let startedAtMillis = currentTimeMillis();
            let log_context = (command.action != BROWSER_RUNTIME_INTERACTION_ACTION)
                .then(|| (command.action.clone(), command.sessionId.clone()));
            if let Some((action, session_id)) = log_context.as_ref() {
                AppLogger::v_with_level(
                    BROWSER_RUNTIME_LOG_TAG,
                    &format!("command start action={} session={:?}", action, session_id),
                    operit_util::AppLogger::VERBOSE_LEVEL_3,
                );
            }
            let result = service
                .browserSessionHost
                .submitBrowserCommand(host_browser_session_command(command))
                .await
                .map(runtime_browser_command_result)
                .map_err(|error| error.message)?;
            if let Some((action, session_id)) = log_context.as_ref() {
                AppLogger::v_with_level(
                    BROWSER_RUNTIME_LOG_TAG,
                    &format!(
                        "command done action={} session={:?} elapsedMs={}",
                        action,
                        session_id,
                        currentTimeMillis() - startedAtMillis
                    ),
                    operit_util::AppLogger::VERBOSE_LEVEL_3,
                );
            }
            Ok(result)
        }
    }

    /// Applies ordered compositor interactions supplied by one caller-owned input stream.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn submitBrowserInteractions(
        &self,
        mut commands: ReverseStream<crate::services::RuntimeBrowserService::RuntimeBrowserCommand>,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            let mut interactionError = None;
            while let Some(command) = commands.recv().await {
                if interactionError.is_some() {
                    continue;
                }
                if command.action != BROWSER_RUNTIME_INTERACTION_ACTION {
                    interactionError = Some(
                        "browser interaction stream received a non-interaction command".to_string(),
                    );
                    continue;
                }
                if let Err(error) = service.submitBrowserCommand(command, None).await {
                    interactionError = Some(error);
                }
            }
            match interactionError {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }
    }

    /// Returns the latest browser session snapshot for a controller.
    #[allow(non_snake_case)]
    pub async fn getBrowserSessionSnapshot(
        &self,
        sessionId: String,
    ) -> Result<RuntimeBrowserSessionSnapshot, String> {
        self.browserSessionHost
            .getBrowserSessionSnapshot(&sessionId)
            .await
            .map(runtime_browser_session_snapshot)
            .map_err(|error| error.message)
    }

    /// Publishes one browser session event from the owner host.
    #[allow(non_snake_case)]
    pub fn publishBrowserSessionEvent(
        &self,
        event: RuntimeBrowserSessionEvent,
    ) -> Result<(), String> {
        publish_browser_event(event)
    }

    /// Explicitly closes a browser session on the owner host.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn closeBrowserSession(
        &self,
        sessionId: String,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            let result = service
                .browserSessionHost
                .closeBrowserSession(&sessionId)
                .await
                .map(runtime_browser_command_result)
                .map_err(|error| error.message)?;
            publish_browser_event_to_streams(RuntimeBrowserSessionEvent {
                sessionId: sessionId.clone(),
                eventType: "closed".to_string(),
                session: result.session,
                resultJson: result.resultJson,
                frameData: Vec::new(), frameId: None, frameViewers: Vec::new(),
                frameCodec: None,
                frameWidth: None,
                frameHeight: None,
                error: result.error,
            }, true)?;
            Ok(())
        }
    }
}
