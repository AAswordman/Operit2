#![allow(non_snake_case)]

use async_trait::async_trait;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventKind, CoreEventStream, CoreLinkError,
    CoreLinkPushSession, CoreRouteRuntime, CoreStreamAttachment, CoreStreamDescriptor,
    CoreStreamSource, CoreValue, CoreWatchRequest, CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT,
    CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT, CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT,
    CORE_STREAM_TARGET,
};
use operit_store::PreferencesDataStore::{Flow, FlowCancellation, StateFlow};
use operit_util::stream::ReverseStream::{ReverseStream, ReverseStreamSender};
use operit_util::stream::Stream::Stream;
use operit_util::AppLogger::{AppLogger, VERBOSE_LEVEL_5, VERBOSE_LEVEL_6};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use tokio::sync::oneshot;

/// Receives stream attachments captured while generated Link values are encoded.
pub type CoreStreamAttachmentAdopter = Arc<dyn Fn(Vec<CoreStreamAttachment>) + Send + Sync>;

/// Owns the in-process sources referenced by serialized `CoreStream` handles.
pub struct CoreStreamPool {
    sources: StdMutex<HashMap<String, Arc<CoreStreamSource>>>,
}

impl CoreStreamPool {
    /// Creates an empty local stream source pool.
    pub fn new() -> Self {
        Self {
            sources: StdMutex::new(HashMap::new()),
        }
    }

    /// Adopts every source captured while Core values were serialized.
    pub fn adoptAll(&self, attachments: Vec<operit_link::CoreStreamAttachment>) {
        for attachment in attachments {
            self.adopt(attachment);
        }
    }

    /// Opens one anonymous stream source from the rslinkrs-owned stream pool.
    pub fn openCoreStreamWatch(
        self: &Arc<Self>,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        if request.propertyName != "openCoreStream" {
            return Err(CoreLinkError::watchNotFound(&request.registryKey()));
        }
        let mut args = object_args(request.args.clone())?;
        let streamId: String = decode_core_arg(&mut args, "streamId")?;
        AppLogger::trace(
            "CoreRouteStream",
            &format!(
                "pool.open requestId={} property={} streamId={}",
                request.requestId.0, request.propertyName, streamId
            ),
        );
        let source = self
            .sources
            .lock()
            .expect("core stream pool mutex poisoned")
            .get(&streamId)
            .cloned()
            .ok_or_else(|| {
                AppLogger::e(
                    "CoreStreamTrace",
                    &format!(
                        "pool.open.missing requestId={} property={} streamId={}",
                        request.requestId.0, request.propertyName, streamId
                    ),
                );
                CoreLinkError::watchNotFound(&request.registryKey())
            })?;
        AppLogger::trace(
            "CoreRouteStream",
            &format!(
                "pool.source.found requestId={} property={} streamId={}",
                request.requestId.0, request.propertyName, streamId
            ),
        );
        source.open(request)
    }

    /// Adopts one source captured while a Core value was serialized.
    fn adopt(&self, attachment: operit_link::CoreStreamAttachment) {
        let mut sources = self
            .sources
            .lock()
            .expect("core stream pool mutex poisoned");
        if let Some(existing) = sources.get(&attachment.streamId) {
            if !Arc::ptr_eq(existing, &attachment.source) {
                AppLogger::trace(
                    "CoreRouteStream",
                    &format!("pool.adopt.duplicate streamId={}", attachment.streamId),
                );
            }
        } else {
            AppLogger::trace(
                "CoreRouteStream",
                &format!("pool.adopt.insert streamId={}", attachment.streamId),
            );
            sources.insert(attachment.streamId, attachment.source);
        }
    }
}

/// Owns the runtime-side endpoints for one generated reverse stream invocation.
pub struct CoreReverseStreamSession {
    sender: Box<dyn CoreReverseStreamSender>,
    completion: Option<oneshot::Receiver<Result<(), CoreLinkError>>>,
}

/// Accepts Link values for one typed reverse stream item channel.
#[async_trait]
trait CoreReverseStreamSender: Send {
    /// Reports delivery separately from a consumer that has already completed.
    async fn send(&self, value: CoreValue) -> Result<bool, CoreLinkError>;

    /// Completes the typed stream consumer input.
    fn close(&mut self);
}

/// Bridges one typed reverse stream producer to Link values.
struct TypedCoreReverseStreamSender<T> {
    sender: ReverseStreamSender<T>,
    decode: fn(CoreValue) -> Result<T, operit_link::CoreLinkCodecError>,
}

#[async_trait]
impl<T> CoreReverseStreamSender for TypedCoreReverseStreamSender<T>
where
    T: DeserializeOwned + Send + 'static,
{
    /// Decodes one Link item and forwards it to the typed stream.
    async fn send(&self, value: CoreValue) -> Result<bool, CoreLinkError> {
        let value = (self.decode)(value).map_err(|error| {
            CoreLinkError::new("INVALID_REVERSE_STREAM_ITEM", error.to_string())
        })?;
        Ok(self.sender.send(value).await.is_ok())
    }

    /// Closes the typed sender after the Link input completes.
    fn close(&mut self) {
        self.sender.close();
    }
}

impl CoreReverseStreamSession {
    /// Creates one Link session over a typed reverse stream sender and completion receiver.
    pub fn new<T>(
        sender: ReverseStreamSender<T>,
        completion: oneshot::Receiver<Result<(), CoreLinkError>>,
    ) -> Self
    where
        T: DeserializeOwned + Send + 'static,
    {
        Self::newWithDecoder(sender, completion, operit_link::fromCoreValue)
    }

    /// Reuses the same stream lifecycle with a decoder for native wire representations.
    pub fn newWithDecoder<T: DeserializeOwned + Send + 'static>(
        sender: ReverseStreamSender<T>, completion: oneshot::Receiver<Result<(), CoreLinkError>>,
        decode: fn(CoreValue) -> Result<T, operit_link::CoreLinkCodecError>,
    ) -> Self {
        Self { sender: Box::new(TypedCoreReverseStreamSender { sender, decode }), completion: Some(completion) }
    }

    /// Delivers one ordered Link item into the reverse stream.
    pub async fn pushItem(&mut self, value: CoreValue) -> Result<(), CoreLinkError> {
        if self.sender.send(value).await? {
            return Ok(());
        }
        self.close().await?;
        Err(CoreLinkError::new(
            "REVERSE_STREAM_CLOSED",
            "The reverse stream consumer completed before accepting this item",
        ))
    }

    /// Completes the reverse stream and waits for its runtime consumer.
    pub async fn close(&mut self) -> Result<(), CoreLinkError> {
        self.sender.close();
        self.completion
            .take()
            .ok_or_else(|| {
                CoreLinkError::new("REVERSE_STREAM_CLOSED", "reverse stream is already closed")
            })?
            .await
            .map_err(|error| CoreLinkError::internal(error.to_string()))?
    }
}

#[async_trait]
impl CoreLinkPushSession for CoreReverseStreamSession {
    /// Delivers one Link value into the generated typed reverse stream.
    async fn send(&mut self, value: CoreValue) -> Result<(), CoreLinkError> {
        self.pushItem(value).await
    }

    /// Closes the generated typed reverse stream and awaits its service result.
    async fn close(mut self: Box<Self>) -> Result<(), CoreLinkError> {
        CoreReverseStreamSession::close(&mut self).await
    }
}

/// Extracts a string-keyed argument map from a CoreValue request payload.
pub fn object_args(args: CoreValue) -> Result<BTreeMap<String, CoreValue>, CoreLinkError> {
    match args {
        CoreValue::Map(value) => Ok(value),
        CoreValue::Null => Ok(BTreeMap::new()),
        _ => Err(CoreLinkError::new(
            "INVALID_ARGS",
            "core call args must be a map",
        )),
    }
}

/// Decodes and removes one named argument from a CoreValue argument map.
pub fn decode_core_arg<T: DeserializeOwned>(
    args: &mut BTreeMap<String, CoreValue>,
    name: &str,
) -> Result<T, CoreLinkError> {
    let value = args.remove(name).unwrap_or(CoreValue::Null);
    operit_link::fromCoreValue(value)
        .map_err(|error| CoreLinkError::new("INVALID_ARGS", format!("{name}: {error}")))
}

/// Converts a serializable runtime value into the native Link value model.
pub fn to_core_value(value: impl serde::Serialize) -> Result<CoreValue, CoreLinkError> {
    operit_link::toCoreValue(value).map_err(|error| CoreLinkError::internal(error.to_string()))
}

/// Converts a serializable caller argument into a Link request value.
pub fn to_core_arg_value(value: impl serde::Serialize) -> Result<CoreValue, CoreLinkError> {
    operit_link::toCoreValue(value)
        .map_err(|error| CoreLinkError::new("INVALID_ARGS", error.to_string()))
}

/// Moves an owned JSON response into Link, reusing its string and map-key allocations.
pub fn into_core_json_value(value: serde_json::Value) -> Result<CoreValue, CoreLinkError> {
    Ok(match value {
        serde_json::Value::Null => CoreValue::Null,
        serde_json::Value::Bool(value) => CoreValue::Bool(value),
        serde_json::Value::Number(value) => return to_core_value(value),
        serde_json::Value::String(value) => CoreValue::String(value),
        serde_json::Value::Array(values) => CoreValue::List(values.into_iter()
            .map(into_core_json_value).collect::<Result<_, _>>()?),
        serde_json::Value::Object(values) => CoreValue::Map(values.into_iter()
            .map(|(key, value)| Ok((key, into_core_json_value(value)?)))
            .collect::<Result<_, CoreLinkError>>()?),
    })
}

/// Converts one named caller argument into a Link request value.
pub fn to_named_core_arg_value(
    name: &str,
    value: impl serde::Serialize,
) -> Result<CoreValue, CoreLinkError> {
    operit_link::toCoreValue(value)
        .map_err(|error| CoreLinkError::new("INVALID_ARGS", format!("{name}: {error}")))
}

/// Converts one named caller argument into a map entry for a generated Link request.
pub fn core_arg_entry(
    name: &str,
    value: impl Serialize,
) -> Result<(String, CoreValue), CoreLinkError> {
    Ok((name.to_string(), to_named_core_arg_value(name, value)?))
}

/// Decodes a Link response value into the generated caller return type.
pub fn from_core_response_value<T: DeserializeOwned>(value: CoreValue) -> Result<T, CoreLinkError> {
    operit_link::fromCoreValue(value)
        .map_err(|error| CoreLinkError::new("INVALID_RESPONSE", error.to_string()))
}

/// Creates a command error with native Link details.
pub fn core_call_error(message: String, details: CoreValue) -> CoreLinkError {
    CoreLinkError::withDetails("COMMAND_ERROR", message, details)
}

/// Builds a string-keyed CoreValue map for generated Link payloads.
pub fn core_value_map(fields: impl IntoIterator<Item = (String, CoreValue)>) -> CoreValue {
    CoreValue::Map(fields.into_iter().collect())
}

/// Builds route arguments; transport optimization is owned by Link.
pub fn core_route_args(fields: impl IntoIterator<Item = (String, CoreValue)>) -> CoreValue {
    core_value_map(fields)
}

/// Builds the internal Link call request used by annotation-generated routes.
pub fn core_route_call_request(method_name: &str, args: CoreValue) -> CoreCallRequest {
    CoreCallRequest::new(
        operit_link::nextCoreRouteRequestId(method_name),
        operit_link::CORE_INTERNAL_TARGET,
        method_name,
        args,
    )
}

/// Builds the internal Link watch request used by annotation-generated routes.
pub fn core_route_watch_request(method_name: &str, args: CoreValue) -> CoreWatchRequest {
    CoreWatchRequest::new(
        operit_link::nextCoreRouteRequestId(method_name),
        operit_link::CORE_INTERNAL_TARGET,
        method_name,
        args,
    )
}

/// Routes a typed ReverseStream through the existing Push transport and preserves completion errors.
pub async fn core_route_reverse_stream<T>(
    runtime: &dyn CoreRouteRuntime,
    method_name: &str,
    args: CoreValue,
    mut input: ReverseStream<T>,
) -> Result<(), CoreLinkError>
where
    T: serde::Serialize + Send,
{
    let request = operit_link::CorePushRequest::new(
        operit_link::nextCoreRouteRequestId(method_name), operit_link::CORE_INTERNAL_TARGET, method_name,
    ).withArgs(args);
    let mut session = runtime.openPush(request).await?;
    while let Some(value) = input.recv().await {
        let value = operit_link::toCoreValue(value).map_err(|error| CoreLinkError::internal(error.to_string()))?;
        session.send(value).await?;
    }
    session.close().await
}

/// Routes one annotation-generated call through the installed Core route runtime.
pub async fn core_route_call_response(
    runtime: &dyn CoreRouteRuntime,
    method_name: &str,
    args: CoreValue,
) -> CoreCallResponse {
    let request = core_route_call_request(method_name, args);
    let requestId = request.requestId.0.clone();
    AppLogger::trace(
        "CoreRouteTrace",
        &format!(
            "wrapper.call requestId={} method={}",
            requestId, method_name
        ),
    );
    let response = runtime.call(request).await;
    AppLogger::trace(
        "CoreRouteTrace",
        &format!(
            "wrapper.call.result requestId={} method={} success={}",
            requestId,
            method_name,
            response.result.is_ok()
        ),
    );
    response
}

/// Decodes one Core call response into the generated caller return type.
pub fn decode_core_call_response<T: DeserializeOwned>(
    response: CoreCallResponse,
) -> Result<T, CoreLinkError> {
    from_core_response_value(response.result?)
}

/// Reports whether a route open error should leave execution on the local source.
pub fn core_route_error_uses_local_source(error: &CoreLinkError) -> bool {
    matches!(
        error.code.as_str(),
        "CORE_NODE_UNREACHABLE"
            | "PEER_LINK_CLOSED"
            | "PEER_RESPONSE_CLOSED"
            | "PEER_SEND_FAILED"
            | "PEER_WATCH_SOURCE_CLOSED"
    )
}

/// Decodes one Core call response whose generated caller return type is unit.
pub fn decode_core_call_unit_response(response: CoreCallResponse) -> Result<(), CoreLinkError> {
    response.result.map(|_| ())
}

/// Creates one unbounded Core event stream channel pair.
pub fn core_event_stream_channel() -> (
    tokio::sync::mpsc::UnboundedSender<CoreEvent>,
    CoreEventStream,
) {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    (sender, CoreEventStream::new(receiver))
}

/// Adopts only empty attachment batches for route-owned values.
pub fn require_empty_core_stream_attachments() -> CoreStreamAttachmentAdopter {
    Arc::new(|attachments| {
        assert!(
            attachments.is_empty(),
            "route values must not capture anonymous Core streams"
        );
    })
}

/// Captures stream attachments while encoding one ordered watch update.
fn send_core_watch_value_with_attachments<T: Serialize>(
    sender: &tokio::sync::mpsc::UnboundedSender<CoreEvent>,
    previous_value: &StdMutex<Option<CoreValue>>,
    request_id: &operit_link::CoreRequestId,
    target_route: String,
    property_name: &str,
    attachment_adopter: &CoreStreamAttachmentAdopter,
    value: T,
) {
    let (encoded_value, attachments) = operit_link::withCoreStreamCaptureSync(|| {
        to_core_value(value).expect("Core watch value must serialize")
    });
    attachment_adopter(attachments);
    let (kind, value) = CoreValue::incrementalEvent(
        &mut *previous_value
            .lock()
            .expect("Core watch previous value mutex must not be poisoned"),
        encoded_value,
    );
    let _ = sender.send(CoreEvent {
        requestId: Some(request_id.clone()),
        target: target_route.clone(),
        propertyName: property_name.to_string(),
        kind,
        value,
    });
}

/// Converts a preferences Flow into a Link Core event stream.
pub fn core_flow_event_stream<T>(
    flow: Flow<T>,
    request: CoreWatchRequest,
    attachment_adopter: CoreStreamAttachmentAdopter,
) -> Result<CoreEventStream, CoreLinkError>
where
    T: Serialize + Clone + Send + 'static,
{
    let (sender, receiver) = core_event_stream_channel();
    let request_id = request.requestId;
    let target_route = request.target.clone();
    let property_name = request.propertyName;
    let previous_value = Arc::new(StdMutex::new(None::<CoreValue>));
    let previous_for_subscriber = previous_value.clone();
    let subscription = flow
        .subscribeWithCancellation(FlowCancellation::new(), move |value| {
            send_core_watch_value_with_attachments(
                &sender,
                previous_for_subscriber.as_ref(),
                &request_id,
                target_route.clone(),
                &property_name,
                &attachment_adopter,
                value,
            );
        })
        .map_err(|error| CoreLinkError::internal(error.to_string()))?;
    Ok(receiver.withOnClose(move || subscription.cancel()))
}

/// Converts a preferences StateFlow into a Link Core event stream.
pub fn core_state_flow_event_stream<T>(
    state_flow: StateFlow<T>,
    request: CoreWatchRequest,
    attachment_adopter: CoreStreamAttachmentAdopter,
) -> Result<CoreEventStream, CoreLinkError>
where
    T: Serialize + Clone + PartialEq + Send + 'static,
{
    let (sender, receiver) = core_event_stream_channel();
    let request_id = request.requestId;
    let target_route = request.target.clone();
    let property_name = request.propertyName;
    let previous_value = Arc::new(StdMutex::new(None::<CoreValue>));
    let previous_for_subscriber = previous_value.clone();
    let subscription_state_flow = state_flow.clone();
    let subscription_id = state_flow.subscribe(move |value| {
        send_core_watch_value_with_attachments(
            &sender,
            previous_for_subscriber.as_ref(),
            &request_id,
            target_route.clone(),
            &property_name,
            &attachment_adopter,
            value,
        );
    });
    Ok(receiver.withOnClose(move || subscription_state_flow.unsubscribe(subscription_id)))
}

/// Converts a local route StateFlow into a Link Core event stream.
pub fn core_route_state_flow_event_stream<T>(
    state_flow: StateFlow<T>,
    request: CoreWatchRequest,
) -> Result<CoreEventStream, CoreLinkError>
where
    T: Serialize + Clone + PartialEq + Send + 'static,
{
    core_state_flow_event_stream(state_flow, request, require_empty_core_stream_attachments())
}

/// Reconstructs a local StateFlow from a remote Link Core event stream.
pub async fn core_state_flow_from_stream<T>(
    stream: CoreEventStream,
) -> Result<StateFlow<T>, CoreLinkError>
where
    T: DeserializeOwned + Clone + PartialEq + Send + 'static,
{
    core_state_flow_from_stream_with_decoder(stream, Arc::new(from_core_response_value::<T>)).await
}

/// Reconstructs a local StateFlow using a caller-provided value decoder.
async fn core_state_flow_from_stream_with_decoder<T>(
    mut stream: CoreEventStream,
    decoder: Arc<dyn Fn(CoreValue) -> Result<T, CoreLinkError> + Send + Sync>,
) -> Result<StateFlow<T>, CoreLinkError>
where
    T: Clone + PartialEq + Send + 'static,
{
    AppLogger::trace("CoreRouteStream", "state_flow.wait_snapshot");
    let first = match stream.recv().await {
        Some(first) => first,
        None => {
            AppLogger::e("CoreRouteStream", "state_flow.closed_before_snapshot");
            return Err(CoreLinkError::new(
                "WATCH_STREAM_EMPTY",
                "Core watch stream completed before its snapshot",
            ));
        }
    };
    AppLogger::trace(
        "CoreRouteStream",
        &format!(
            "state_flow.initial_event requestId={} target={} property={} kind={:?} value={} summary={}",
            first
                .requestId
                .as_ref()
                .map(|requestId| requestId.0.as_str())
                .unwrap_or("<none>"),
            first.target,
            first.propertyName,
            first.kind,
            core_value_shape(&first.value),
            core_value_trace_summary(&first.value)
        ),
    );
    AppLogger::trace(
        "CoreRouteStream",
        &format!(
            "state_flow.first requestId={} target={} property={} kind={:?} value={} summary={}",
            first
                .requestId
                .as_ref()
                .map(|requestId| requestId.0.as_str())
                .unwrap_or("<none>"),
            first.target,
            first.propertyName,
            first.kind,
            core_value_shape(&first.value),
            core_value_trace_summary(&first.value)
        ),
    );
    if first.kind == CoreEventKind::Completed {
        AppLogger::e("CoreRouteStream", "state_flow.completed_before_snapshot");
        return Err(CoreLinkError::new(
            "WATCH_STREAM_COMPLETED",
            "Core watch stream completed before its snapshot",
        ));
    }
    if first.kind == CoreEventKind::Delta {
        AppLogger::e("CoreRouteStream", "state_flow.delta_before_snapshot");
        return Err(CoreLinkError::new(
            "WATCH_STREAM_DELTA_FIRST",
            "Core watch stream delivered a delta before its snapshot",
        ));
    }
    let initial_value = first.value.clone();
    let initial = decoder(initial_value.clone())?;
    let state_flow = operit_store::PreferencesDataStore::mutableStateFlow(initial).asStateFlow();
    let cancellation = FlowCancellation::new();
    let (cancel, mut cancelled) = oneshot::channel();
    let cancel = StdMutex::new(Some(cancel));
    let cancel_hook = cancellation.addCancelHook(move || {
        if let Some(cancel) = cancel
            .lock()
            .expect("watch cancellation mutex poisoned")
            .take()
        {
            let _ = cancel.send(());
        }
    });
    let collect = state_flow.upstreamCollector(cancellation);
    let decoder_for_task = decoder.clone();
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            "core-rslinkrs-state-flow",
            Box::new(move || {
                Box::pin(async move {
                    let _cancel_hook = cancel_hook;
                    let mut previous_value = Some(initial_value);
                    let mut event_count = 0_u64;
                    loop {
                        let event = tokio::select! {
                            biased;
                            _ = &mut cancelled => break,
                            event = stream.recv() => event,
                        };
                        let Some(event) = event else { break; };
                        event_count += 1;
                        let completed = event.kind == CoreEventKind::Completed;
                        AppLogger::v_with_level(
                            "CoreRouteStream",
                            &format!(
                                "state_flow.event requestId={} target={} property={} kind={:?} value={} count={} summary={}",
                                event
                                    .requestId
                                    .as_ref()
                                    .map(|requestId| requestId.0.as_str())
                                    .unwrap_or("<none>"),
                                event.target,
                                event.propertyName,
                                event.kind,
                                core_value_shape(&event.value),
                                event_count,
                                core_value_trace_summary(&event.value)
                            ),
                            VERBOSE_LEVEL_6,
                        );
                        if completed {
                            break;
                        }
                        let value = if event.kind == CoreEventKind::Delta {
                            previous_value
                                .as_ref()
                                .expect("Core watch delta requires a previous value")
                                .applyIncrementalDelta(&event.value)
                                .expect("Core watch delta must apply to previous value")
                        } else {
                            event.value.clone()
                        };
                        previous_value = Some(value.clone());
                        let decoded = decoder_for_task(value)
                            .expect("Core watch value must decode into StateFlow item");
                        if !collect(decoded) { break; }
                    }
                })
            }),
        )
        .map_err(|error| CoreLinkError::internal(error.to_string()))?;
    Ok(state_flow)
}

/// Registers routed sources from a typed watch value before exposing its wire event.
fn adopt_routed_watch_value<T: Serialize>(
    value: T,
    adopter: &CoreStreamAttachmentAdopter,
) -> Result<(), CoreLinkError> {
    let (encoded, attachments) = operit_link::withCoreStreamCaptureSync(|| to_core_value(value));
    encoded?;
    adopter(attachments);
    Ok(())
}

/// Opens a routed proxy watch and registers embedded sources before forwarding events.
pub async fn core_route_proxy_watch<T>(
    runtime: Arc<dyn CoreRouteRuntime>,
    request: CoreWatchRequest,
    adopter: CoreStreamAttachmentAdopter,
    snapshot: bool,
) -> Result<CoreEventStream, CoreLinkError>
where
    T: Serialize + DeserializeOwned + Send + 'static,
{
    let decoder = core_route_state_flow_value_decoder::<T>(
        runtime.clone(), request.propertyName.clone(), request.args.clone(),
    );
    let routed_request = CoreWatchRequest {
        target: operit_link::CORE_INTERNAL_TARGET.to_string(),
        ..request.clone()
    };
    let mut upstream = runtime.watch(routed_request).await?;
    let mut first = upstream.recv().await.ok_or_else(|| CoreLinkError::new(
        "WATCH_STREAM_EMPTY", "Core watch stream completed before its snapshot",
    ))?;
    if first.kind != CoreEventKind::Snapshot {
        return Err(CoreLinkError::new("WATCH_SNAPSHOT_REQUIRED", "Routed watch must begin with a snapshot"));
    }
    adopt_routed_watch_value(decoder(first.value.clone())?, &adopter)?;
    let mut previous = first.value.clone();
    first.requestId = Some(request.requestId.clone());
    first.target = request.target.clone();
    let (sender, receiver) = core_event_stream_channel();
    sender.send(first).map_err(|error| CoreLinkError::internal(error.to_string()))?;
    if snapshot {
        return Ok(receiver);
    }
    let (cancel, mut cancelled) = oneshot::channel();
    defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
        "core-routed-proxy-watch",
        Box::new(move || Box::pin(async move {
            loop {
                let next = tokio::select! {
                    biased;
                    _ = &mut cancelled => break,
                    next = upstream.recv() => next,
                };
                let Some(mut event) = next else { break; };
                let completed = event.kind == CoreEventKind::Completed;
                if !completed {
                    let value = if event.kind == CoreEventKind::Delta {
                        previous.applyIncrementalDelta(&event.value)
                    } else {
                        Ok(event.value.clone())
                    };
                    let result = value.map_err(|error| CoreLinkError::internal(error.to_string()))
                        .and_then(|value| {
                            adopt_routed_watch_value(decoder(value.clone())?, &adopter)?;
                            previous = value;
                            Ok(())
                        });
                    if let Err(error) = result {
                        AppLogger::e("CoreRouteStream", &format!("proxy.watch.decode_failed requestId={} error={error}", request.requestId.0));
                        break;
                    }
                }
                event.requestId = Some(request.requestId.clone());
                event.target = request.target.clone();
                if sender.send(event).is_err() || completed { break; }
            }
        })),
    ).map_err(|error| CoreLinkError::internal(error.to_string()))?;
    Ok(receiver.withOnClose(move || { let _ = cancel.send(()); }))
}

/// Routes one annotation-generated StateFlow watch through the Core route runtime.
pub async fn core_route_state_flow<T>(
    runtime: Arc<dyn CoreRouteRuntime>,
    method_name: &str,
    args: CoreValue,
) -> Result<StateFlow<T>, CoreLinkError>
where
    T: DeserializeOwned + Clone + PartialEq + Send + 'static,
{
    AppLogger::trace(
        "CoreRouteStream",
        &format!("wrapper.watch method={}", method_name),
    );
    let decoder = core_route_state_flow_value_decoder::<T>(
        runtime.clone(),
        method_name.to_string(),
        args.clone(),
    );
    let request = core_route_watch_request(method_name, args);
    AppLogger::trace(
        "CoreRouteStream",
        &format!(
            "wrapper.watch.open requestId={} method={}",
            request.requestId.0, method_name
        ),
    );
    let requestId = request.requestId.0.clone();
    let stream = match runtime.watch(request).await {
        Ok(stream) => {
            AppLogger::trace(
                "CoreRouteStream",
                &format!(
                    "wrapper.watch.stream_opened requestId={} method={}",
                    requestId, method_name
                ),
            );
            AppLogger::trace(
                "CoreRouteStream",
                &format!(
                    "wrapper.watch.wait_snapshot requestId={} method={}",
                    requestId, method_name
                ),
            );
            stream
        }
        Err(error) => {
            AppLogger::e(
                "CoreRouteStream",
                &format!(
                    "wrapper.watch.failed requestId={} method={} error={}",
                    requestId, method_name, error
                ),
            );
            return Err(error);
        }
    };
    core_state_flow_from_stream_with_decoder(stream, decoder).await
}

/// Routes one annotation-generated StateFlow watch with an already opened local source stream.
pub async fn core_route_state_flow_with_local_source<T>(
    runtime: Arc<dyn CoreRouteRuntime>,
    method_name: &str,
    args: CoreValue,
    local_state_flow: StateFlow<T>,
) -> Result<StateFlow<T>, CoreLinkError>
where
    T: Serialize + DeserializeOwned + Clone + PartialEq + Send + 'static,
{
    AppLogger::trace(
        "CoreRouteStream",
        &format!("wrapper.watch.local_source method={}", method_name),
    );
    let request = core_route_watch_request(method_name, args.clone());
    let sources = Arc::new(StdMutex::new(
        HashMap::<String, Arc<CoreStreamSource>>::new(),
    ));
    let sources_for_local_stream = sources.clone();
    let adopter: CoreStreamAttachmentAdopter = Arc::new(move |attachments| {
        adopt_core_stream_attachments(sources_for_local_stream.clone(), attachments);
    });
    let local_stream = core_state_flow_event_stream(local_state_flow, request.clone(), adopter)?;
    let decoder = core_route_state_flow_value_decoder_with_sources::<T>(
        runtime.clone(),
        method_name.to_string(),
        args,
        sources,
    );
    AppLogger::trace(
        "CoreRouteStream",
        &format!(
            "wrapper.watch.local_source.open requestId={} method={}",
            request.requestId.0, method_name
        ),
    );
    let stream = runtime.watchWithLocalSource(request, local_stream).await?;
    core_state_flow_from_stream_with_decoder(stream, decoder).await
}

/// Creates a decoder that attaches routed stream sources to decoded CoreStream descriptors.
fn core_route_state_flow_value_decoder<T>(
    runtime: Arc<dyn CoreRouteRuntime>,
    source_method: String,
    source_args: CoreValue,
) -> Arc<dyn Fn(CoreValue) -> Result<T, CoreLinkError> + Send + Sync>
where
    T: DeserializeOwned + Send + 'static,
{
    let sources = Arc::new(StdMutex::new(
        HashMap::<String, Arc<CoreStreamSource>>::new(),
    ));
    core_route_state_flow_value_decoder_with_sources(runtime, source_method, source_args, sources)
}

/// Creates a decoder over a caller-owned stream source registry.
fn core_route_state_flow_value_decoder_with_sources<T>(
    runtime: Arc<dyn CoreRouteRuntime>,
    source_method: String,
    source_args: CoreValue,
    sources: Arc<StdMutex<HashMap<String, Arc<CoreStreamSource>>>>,
) -> Arc<dyn Fn(CoreValue) -> Result<T, CoreLinkError> + Send + Sync>
where
    T: DeserializeOwned + Send + 'static,
{
    Arc::new(move |value| {
        let runtime_for_resolver = runtime.clone();
        let source_method_for_resolver = source_method.clone();
        let source_args_for_resolver = source_args.clone();
        let sources_for_resolver = sources.clone();
        let resolver = Arc::new(move |descriptor: &CoreStreamDescriptor| {
            routed_core_stream_source_for_descriptor(
                sources_for_resolver.clone(),
                runtime_for_resolver.clone(),
                &source_method_for_resolver,
                source_args_for_resolver.clone(),
                descriptor,
            )
        });
        operit_link::withCoreStreamSourceResolverSync(resolver, || {
            from_core_response_value::<T>(value)
        })
    })
}

/// Adopts captured stream sources into one routed stream source registry.
fn adopt_core_stream_attachments(
    sources: Arc<StdMutex<HashMap<String, Arc<CoreStreamSource>>>>,
    attachments: Vec<CoreStreamAttachment>,
) {
    if !attachments.is_empty() {
        AppLogger::trace(
            "CoreRouteStream",
            &format!("route.attachments.adopt count={}", attachments.len()),
        );
    }
    let mut sources = sources
        .lock()
        .expect("routed core stream source registry mutex poisoned");
    for attachment in attachments {
        if let Some(existing) = sources.get(&attachment.streamId) {
            let relation = if Arc::ptr_eq(existing, &attachment.source) {
                "same"
            } else {
                "duplicate"
            };
            AppLogger::trace(
                "CoreRouteStream",
                &format!(
                    "route.attachments.{relation} streamId={}",
                    attachment.streamId
                ),
            );
        } else {
            AppLogger::trace(
                "CoreRouteStream",
                &format!("route.attachments.insert streamId={}", attachment.streamId),
            );
            sources.insert(attachment.streamId, attachment.source);
        }
    }
}

/// Resolves one routed embedded stream descriptor into a stable local source.
fn routed_core_stream_source_for_descriptor(
    sources: Arc<StdMutex<HashMap<String, Arc<CoreStreamSource>>>>,
    runtime: Arc<dyn CoreRouteRuntime>,
    source_method: &str,
    source_args: CoreValue,
    descriptor: &CoreStreamDescriptor,
) -> Option<Arc<CoreStreamSource>> {
    if descriptor.target != CORE_STREAM_TARGET
        || descriptor.propertyName != "openCoreStream"
    {
        AppLogger::trace(
            "CoreRouteStream",
            &format!(
                "route.descriptor.skip streamId={} target={} property={}",
                descriptor.streamId, descriptor.target, descriptor.propertyName
            ),
        );
        return None;
    }
    let mut sources = sources
        .lock()
        .expect("routed core stream source registry mutex poisoned");
    if let Some(source) = sources.get(&descriptor.streamId) {
        AppLogger::trace(
            "CoreRouteStream",
            &format!(
                "route.descriptor.existing streamId={} sourceMethod={}",
                descriptor.streamId, source_method
            ),
        );
        return Some(source.clone());
    }
    AppLogger::trace(
        "CoreRouteStream",
        &format!(
            "route.descriptor.create streamId={} sourceMethod={}",
            descriptor.streamId, source_method
        ),
    );
    let source = Arc::new(core_route_embedded_stream_source(
        runtime,
        "watch",
        source_method.to_string(),
        source_args,
    ));
    sources.insert(descriptor.streamId.clone(), source.clone());
    Some(source)
}

/// Creates a local stream source that opens an embedded stream through route watch.
fn core_route_embedded_stream_source(
    runtime: Arc<dyn CoreRouteRuntime>,
    source_mode: &'static str,
    source_method: String,
    source_args: CoreValue,
) -> CoreStreamSource {
    CoreStreamSource::new(move |open_request| {
        let mut routed_open_request = open_request;
        let streamId = core_stream_id_argument(&routed_open_request.args);
        AppLogger::trace(
            "CoreRouteStream",
            &format!(
                "embedded.open.prepare requestId={} streamId={} sourceMode={} sourceMethod={} property={}",
                routed_open_request.requestId.0,
                streamId.as_deref().unwrap_or("<missing>"),
                source_mode,
                source_method,
                routed_open_request.propertyName
            ),
        );
        routed_open_request.args = core_route_embedded_stream_open_args(
            routed_open_request.args,
            source_mode,
            source_method.clone(),
            source_args.clone(),
        )?;
        let runtime = runtime.clone();
        let (sender, receiver) = core_event_stream_channel();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "core-rslinkrs-routed-embedded-stream",
                Box::new(move || {
                    Box::pin(async move {
                        tokio::select! {
                            biased;
                            _ = sender.closed() => {},
                            _ = async {
                                let request_id = routed_open_request.requestId.clone();
                                let target_route = routed_open_request.target.clone();
                                let property_name = routed_open_request.propertyName.clone();
                                let stream_id = core_stream_id_argument(&routed_open_request.args)
                                    .unwrap_or_else(|| "<missing>".to_string());
                                AppLogger::trace(
                                    "CoreRouteStream",
                                    &format!(
                                        "embedded.watch.start requestId={} streamId={} property={}",
                                        request_id.0, stream_id, property_name
                                    ),
                                );
                                match runtime.watch(routed_open_request).await {
                                    Ok(mut stream) => {
                                        let mut event_count = 0_u64;
                                        AppLogger::trace(
                                            "CoreRouteStream",
                                            &format!(
                                                "embedded.watch.opened requestId={} streamId={} property={}",
                                                request_id.0, stream_id, property_name
                                            ),
                                        );
                                        while let Some(event) = stream.recv().await {
                                            event_count += 1;
                                            if event_count == 1 {
                                                AppLogger::trace(
                                                    "CoreRouteStream",
                                                    &format!(
                                                        "embedded.watch.first_event requestId={} streamId={} kind={:?}",
                                                        request_id.0, stream_id, event.kind
                                                    ),
                                                );
                                            }
                                            let completed = event.kind == CoreEventKind::Completed;
                                            AppLogger::v_with_level(
                                                "CoreRouteStream",
                                                &format!(
                                                    "embedded.watch.event requestId={} streamId={} eventProperty={} kind={:?} value={} count={} summary={}",
                                                    request_id.0,
                                                    stream_id,
                                                    event.propertyName,
                                                    event.kind,
                                                    core_value_shape(&event.value),
                                                    event_count,
                                                    core_value_trace_summary(&event.value)
                                                ),
                                                VERBOSE_LEVEL_6,
                                            );
                                            if sender.send(event).is_err() {
                                                AppLogger::trace(
                                                    "CoreRouteStream",
                                                    &format!(
                                                        "embedded.watch.receiver_closed requestId={} streamId={}",
                                                        request_id.0, stream_id
                                                    ),
                                                );
                                                break;
                                            }
                                            if completed {
                                                AppLogger::trace(
                                                    "CoreRouteStream",
                                                    &format!(
                                                        "embedded.watch.completed requestId={} streamId={} events={}",
                                                        request_id.0, stream_id, event_count
                                                    ),
                                                );
                                                break;
                                            }
                                        }
                                    }
                                    Err(error) => {
                                        operit_util::AppLogger::AppLogger::e(
                                            "CoreRouteStream",
                                            &format!(
                                                "embedded_stream_open_failed requestId={} streamId={} property={} code={} error={}",
                                                request_id.0, stream_id, property_name, error.code, error
                                            ),
                                        );
                                        let _ = sender.send(CoreEvent {
                                            requestId: Some(request_id),
                                            target: target_route.clone(),
                                            propertyName: property_name,
                                            kind: CoreEventKind::Completed,
                                            value: CoreValue::Null,
                                        });
                                    }
                                }
                            } => {},
                        }
                    })
                }),
            )
            .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        Ok(receiver)
    })
}

/// Adds the route origin metadata required to reopen one embedded stream.
pub fn core_route_embedded_stream_open_args(
    open_args: CoreValue,
    source_mode: &'static str,
    source_method: String,
    source_args: CoreValue,
) -> Result<CoreValue, CoreLinkError> {
    let CoreValue::Map(mut arguments) = open_args else {
        return Err(CoreLinkError::new(
            "INVALID_ARGS",
            "embedded stream open arguments must be a map",
        ));
    };
    arguments.insert(
        CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT.to_string(),
        CoreValue::String(source_method),
    );
    arguments.insert(
        CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT.to_string(),
        CoreValue::String(source_mode.to_string()),
    );
    arguments.insert(
        CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT.to_string(),
        source_args,
    );
    Ok(CoreValue::Map(arguments))
}

/// Returns the coarse shape of one Core value for protocol trace logs.
fn core_value_shape(value: &CoreValue) -> &'static str {
    match value {
        CoreValue::Null => "null",
        CoreValue::Bool(_) => "bool",
        CoreValue::Signed(_) => "signed",
        CoreValue::Unsigned(_) => "unsigned",
        CoreValue::Float(_) => "float",
        CoreValue::String(_) => "string",
        CoreValue::Bytes(_) => "bytes",
        CoreValue::List(_) => "list",
        CoreValue::Map(_) => "map",
    }
}

/// Builds one compact Core value summary for route diagnostics.
fn core_value_trace_summary(value: &CoreValue) -> String {
    match value {
        CoreValue::Null => "null".to_string(),
        CoreValue::Bool(value) => format!("bool={value}"),
        CoreValue::Signed(value) => format!("signed={value}"),
        CoreValue::Unsigned(value) => format!("unsigned={value}"),
        CoreValue::Float(value) => format!("float={value}"),
        CoreValue::String(value) => format!("stringLen={}", value.chars().count()),
        CoreValue::Bytes(value) => format!("bytesLen={}", value.len()),
        CoreValue::List(values) => {
            let last = values.last();
            let lastTimestamp = last.and_then(|value| match value {
                CoreValue::Map(fields) => {
                    fields
                        .get("timestamp")
                        .and_then(|timestamp| match timestamp {
                            CoreValue::Signed(value) => Some(value.to_string()),
                            CoreValue::Unsigned(value) => Some(value.to_string()),
                            _ => None,
                        })
                }
                _ => None,
            });
            let lastSender = last.and_then(|value| match value {
                CoreValue::Map(fields) => fields.get("sender").and_then(|sender| match sender {
                    CoreValue::String(value) => Some(value.as_str()),
                    _ => None,
                }),
                _ => None,
            });
            match (lastTimestamp, lastSender) {
                (Some(timestamp), Some(sender)) => format!(
                    "listLen={} lastTimestamp={} lastSender={} last={}",
                    values.len(),
                    timestamp,
                    sender,
                    last.map(core_value_trace_summary)
                        .unwrap_or_else(|| "none".to_string())
                ),
                (Some(timestamp), None) => format!(
                    "listLen={} lastTimestamp={} last={}",
                    values.len(),
                    timestamp,
                    last.map(core_value_trace_summary)
                        .unwrap_or_else(|| "none".to_string())
                ),
                _ => format!(
                    "listLen={} last={}",
                    values.len(),
                    last.map(core_value_trace_summary)
                        .unwrap_or_else(|| "none".to_string())
                ),
            }
        }
        CoreValue::Map(values) => {
            if let Some(event_type) = values.get("eventType") {
                let value_len = values.get("value").map(core_value_shape).unwrap_or("none");
                let id = values
                    .get("id")
                    .map(core_value_trace_field)
                    .unwrap_or_else(|| "none".to_string());
                let block_id = values
                    .get("blockId")
                    .map(core_value_trace_field)
                    .unwrap_or_else(|| "none".to_string());
                let inline_id = values
                    .get("inlineId")
                    .map(core_value_trace_field)
                    .unwrap_or_else(|| "none".to_string());
                let parent_block_id = values
                    .get("parentBlockId")
                    .map(core_value_trace_field)
                    .unwrap_or_else(|| "none".to_string());
                let node_type = values
                    .get("nodeType")
                    .map(core_value_trace_field)
                    .unwrap_or_else(|| "none".to_string());
                let header_level = values
                    .get("headerLevel")
                    .map(core_value_trace_field)
                    .unwrap_or_else(|| "none".to_string());
                return format!(
                    "markdown eventType={} value={} id={} blockId={} inlineId={} parentBlockId={} nodeType={} headerLevel={}",
                    core_value_trace_field(event_type),
                    value_len,
                    id,
                    block_id,
                    inline_id,
                    parent_block_id,
                    node_type,
                    header_level
                );
            }
            format!("mapKeys={}", values.len())
        }
    }
}

/// Reads one Core value as a compact trace field string.
fn core_value_trace_field(value: &CoreValue) -> String {
    match value {
        CoreValue::Null => "null".to_string(),
        CoreValue::Bool(value) => value.to_string(),
        CoreValue::Signed(value) => value.to_string(),
        CoreValue::Unsigned(value) => value.to_string(),
        CoreValue::Float(value) => value.to_string(),
        CoreValue::String(value) => value.clone(),
        CoreValue::Bytes(value) => format!("bytesLen={}", value.len()),
        CoreValue::List(values) => format!("listLen={}", values.len()),
        CoreValue::Map(values) => format!("mapKeys={}", values.len()),
    }
}

/// Reads the embedded stream identifier from a Link argument map for logs.
fn core_stream_id_argument(args: &CoreValue) -> Option<String> {
    match args {
        CoreValue::Map(arguments) => match arguments.get("streamId") {
            Some(CoreValue::String(value)) => Some(value.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// Forwards one Core event stream through an unbounded sender on the host scheduler.
pub fn forward_core_event_stream(
    mut stream: CoreEventStream,
    sender: tokio::sync::mpsc::UnboundedSender<CoreEvent>,
    task_name: &'static str,
) -> Result<(), CoreLinkError> {
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            task_name,
            Box::new(move || {
                Box::pin(async move {
                    loop {
                        let event = tokio::select! {
                            biased;
                            _ = sender.closed() => break,
                            event = stream.recv() => event,
                        };
                        let Some(event) = event else { break; };
                        let completed = event.kind == CoreEventKind::Completed;
                        if sender.send(event).is_err() || completed { break; }
                    }
                })
            }),
        )
        .map_err(|error| CoreLinkError::internal(error.to_string()))
}

/// Converts a string stream into a Link Core event stream.
pub fn core_string_event_stream<S>(mut stream: S, request: CoreWatchRequest) -> CoreEventStream
where
    S: Stream<Item = String> + Send + 'static,
{
    let (sender, receiver) = core_event_stream_channel();
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            "core-rslinkrs-string-events",
            Box::new(move || {
                Box::pin(async move {
                    let mut collector = |value| {
                        let _ = sender.send(CoreEvent {
                            requestId: Some(request.requestId.clone()),
                            target: request.target.clone(),
                            propertyName: request.propertyName.clone(),
                            kind: CoreEventKind::Changed,
                            value: CoreValue::String(value),
                        });
                    };
                    // Cancels this collector, never the shared message producer.
                    tokio::select! {
                        biased;
                        _ = sender.closed() => return,
                        _ = stream.collect(&mut collector) => {},
                    }
                    let _ = sender.send(CoreEvent {
                        requestId: Some(request.requestId),
                        target: request.target.clone(),
                        propertyName: request.propertyName,
                        kind: CoreEventKind::Completed,
                        value: CoreValue::Null,
                    });
                })
            }),
        )
        .expect("Core string event task must be scheduled");
    receiver
}

/// Converts a serializable stream into a Link Core event stream.
pub fn core_json_event_stream<S>(mut stream: S, request: CoreWatchRequest) -> CoreEventStream
where
    S: Stream + Send + 'static,
    S::Item: serde::Serialize,
{
    let (sender, receiver) = core_event_stream_channel();
    let (cancel, mut cancelled) = oneshot::channel();
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            "core-rslinkrs-json-events",
            Box::new(move || {
                Box::pin(async move {
                    let profile = std::env::var_os("OPERIT_PROFILE_COMPOSE_STAGES").is_some();
                    let mut collector = |item| {
                        let started = profile.then(std::time::Instant::now);
                        let value = to_core_value(item).expect("stream item must serialize");
                        if let Some(started) = started {
                            let line = format!("event=compose_pipeline_stage stage=rust-core-value durationMs={:.3} wallMicros={} request={}\n",
                                started.elapsed().as_secs_f64() * 1000.0,
                                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros(),
                                request.requestId.0);
                            let _ = std::io::Write::write_all(&mut std::io::stderr().lock(), line.as_bytes());
                        }
                        let _ = sender.send(CoreEvent {
                            requestId: Some(request.requestId.clone()),
                            target: request.target.clone(),
                            propertyName: request.propertyName.clone(),
                            kind: CoreEventKind::Changed,
                            value,
                        });
                    };
                    tokio::select! {
                        _ = &mut cancelled => return,
                        _ = stream.collect(&mut collector) => {},
                    }
                    let _ = sender.send(CoreEvent {
                        requestId: Some(request.requestId),
                        target: request.target.clone(),
                        propertyName: request.propertyName,
                        kind: CoreEventKind::Completed,
                        value: CoreValue::Null,
                    });
                })
            }),
        )
        .expect("Core JSON event task must be scheduled");
    receiver.withOnClose(move || {
        let _ = cancel.send(());
    })
}

/// Creates one typed reverse stream channel for generated Rust-to-Link-to-Rust calls.
pub fn core_reverse_stream_channel<T>() -> (ReverseStreamSender<T>, ReverseStream<T>) {
    ReverseStream::<T>::channel()
}

/// Generates one Core proxy request id using the host clock.
pub fn generated_proxy_request_id() -> String {
    let millis = operit_host_api::TimeUtils::currentTimeMillis();
    format!("core-proxy-{millis}")
}

#[cfg(test)]
mod tests {
    use super::*;
    mod stream_lifecycle;

    #[test]
    fn owned_json_response_preserves_wire_values_and_string_storage() {
        let mut value = serde_json::json!({"text": "mixed 中文 text".repeat(512),
            "values": [null, true, false, -1, 0, 1, i64::MIN, u64::MAX, -0.0, 1.25],
            "nested": {"array": [], "object": {}}});
        let text = value["text"].as_str().unwrap().as_ptr();
        let expected = to_core_value(&value).unwrap();
        let owned = into_core_json_value(value.take()).unwrap();
        assert_eq!(owned, expected);
        let CoreValue::Map(fields) = &owned else { panic!("expected object") };
        let CoreValue::String(actual) = &fields["text"] else { panic!("expected string") };
        assert_eq!(actual.as_ptr(), text, "JSON text must move into Link without copying");
        let encoded = operit_link::encodeLink(&owned).unwrap();
        assert_eq!(operit_link::decodeLink::<CoreValue>(&encoded).unwrap(), expected);
    }

    #[tokio::test]
    async fn binary_reverse_stream_decoder_keeps_legacy_validation_and_completion() {
        let (sender, mut input) = core_reverse_stream_channel::<Vec<u8>>();
        let (done, completion) = oneshot::channel();
        let mut session = CoreReverseStreamSession::newWithDecoder(sender, completion, |value| match value {
            CoreValue::Bytes(bytes) => Ok(bytes.to_vec()), other => operit_link::fromCoreValue(other),
        });
        for value in [CoreValue::Bytes(vec![0, 255, 1].into()), operit_link::toCoreValue(vec![0u8,255,1]).unwrap()] {
            session.pushItem(value).await.unwrap();
            assert_eq!(input.recv().await.unwrap(), vec![0,255,1]);
        }
        assert!(session.pushItem(CoreValue::List(vec![CoreValue::Unsigned(256)])).await.is_err());
        done.send(Ok(())).unwrap();
        session.close().await.unwrap();
        assert!(input.recv().await.is_none());
    }

    /// Preserves the service rejection when another item arrives after it ended input.
    #[tokio::test]
    async fn reverse_stream_send_reports_consumer_failure() {
        let (sender, input) = core_reverse_stream_channel::<String>();
        let (done, completion) = oneshot::channel();
        let mut session = CoreReverseStreamSession::new(sender, completion);
        drop(input);
        done.send(Err(CoreLinkError::new("SERVICE_ERROR", "Input target unavailable")))
            .unwrap();

        let error = session.pushItem(CoreValue::String("input".into())).await.unwrap_err();
        assert_eq!(error.code, "SERVICE_ERROR");
        assert_eq!(error.message, "Input target unavailable");
    }

    #[test]
    fn watch_sender_optimizes_without_request_capabilities() {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let previous = StdMutex::new(None);
        let request_id = operit_link::CoreRequestId::new("automatic-delta");
        let adopter = require_empty_core_stream_attachments();
        let first = BTreeMap::from([("stable", "x".repeat(2048)), ("changed", "before".into())]);
        let mut second = first.clone();
        second.insert("changed", "after".into());
        for value in [&first, &second] {
            send_core_watch_value_with_attachments(&sender, &previous, &request_id, CORE_INTERNAL_TARGET.to_string(), "values", &adopter, value);
        }
        let snapshot = receiver.try_recv().unwrap();
        let delta = receiver.try_recv().unwrap();
        assert_eq!(snapshot.kind, CoreEventKind::Snapshot);
        assert_eq!(delta.kind, CoreEventKind::Delta);
        assert_eq!(snapshot.value.applyIncrementalDelta(&delta.value).unwrap(), to_core_value(second).unwrap());
        assert_eq!(core_route_args([]), CoreValue::emptyMap());
    }

    use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
    use operit_host_api::{
        HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    };
    use operit_link::{
        CoreEventKind, CoreRequestId, CoreRouteRuntime, CoreStream, CORE_INTERNAL_TARGET,
    };
    use serde::{Deserialize, Serialize};
    use std::pin::Pin;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Once;
    use std::time::Duration;

    /// Schedules test runtime tasks on the current Tokio runtime.
    #[derive(Clone, Copy, Debug, Default)]
    struct TestHostRuntimeTaskScheduler;

    impl HostRuntimeTaskSchedulerHost for TestHostRuntimeTaskScheduler {
        /// Reads the test Host's process-local monotonic timer clock.
        fn monotonicTimeMillis(&self) -> HostResult<u64> {
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            Ok(START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64)
        }


        /// Starts one synchronous test task on a native thread.
        fn scheduleHostRuntimeTask(
            &self,
            _taskName: &str,
            task: HostRuntimeTask,
        ) -> HostResult<()> {
            std::thread::spawn(task);
            Ok(())
        }

        /// Starts one asynchronous test task on the active Tokio runtime.
        fn scheduleHostRuntimeAsyncTask(
            &self,
            _taskName: &str,
            task: HostRuntimeAsyncTask,
        ) -> HostResult<()> {
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("create test route task runtime failed");
                runtime.block_on(task());
            });
            Ok(())
        }

        /// Executes cooperative work on the host-owned asynchronous executor.
        fn scheduleHostRuntimeCooperativeAsyncTask(
            &self,
            _taskName: &str,
            task: HostRuntimeAsyncTask,
        ) -> HostResult<()> {
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("create test route task runtime failed");
                runtime.block_on(task());
            });
            Ok(())
        }

        /// Starts one delayed test task on a native thread.
        fn scheduleDelayedHostRuntimeTask(
            &self,
            _taskName: &str,
            delayMs: u64,
            task: HostRuntimeTask,
        ) -> HostResult<()> {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(delayMs));
                task();
            });
            Ok(())
        }

        /// Completes one test runtime delay immediately.
        fn waitForHostRuntimeDelay(&self, _delayMs: u64) -> operit_host_api::HostRuntimeTurnFuture {
            Box::pin(async { Ok(()) })
        }
    }

    /// Installs the shared test scheduler once for this process.
    fn installTestRuntimeScheduler() {
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            setDefaultHostRuntimeTaskSchedulerHost(Arc::new(TestHostRuntimeTaskScheduler));
        });
    }

    /// Carries the embedded stream shape used by chat message flow values.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct RoutedFlowValue {
        contentStream: Option<CoreStream<String>>,
    }

    /// Provides a route runtime that returns one Flow value with one embedded stream descriptor.
    #[derive(Clone)]
    struct EmbeddedStreamRouteRuntime {
        openedEmbeddedStream: Arc<AtomicBool>,
    }

    impl EmbeddedStreamRouteRuntime {
        /// Creates a route runtime that records embedded stream opens.
        fn new() -> Self {
            Self {
                openedEmbeddedStream: Arc::new(AtomicBool::new(false)),
            }
        }
    }

    impl CoreRouteRuntime for EmbeddedStreamRouteRuntime {
        /// Sends every test invocation through the route runtime.
        fn shouldRoute(&self, _methodName: &str, _args: &CoreValue) -> Result<bool, CoreLinkError> {
            Ok(true)
        }

        /// Reports that this test route runtime does not implement calls.
        fn call(
            &self,
            request: CoreCallRequest,
        ) -> Pin<Box<dyn std::future::Future<Output = CoreCallResponse>>> {
            Box::pin(async move {
                CoreCallResponse::err(
                    request.requestId,
                    CoreLinkError::new("TEST_CALL_NOT_REGISTERED", "test call not registered"),
                )
            })
        }

        /// Opens either the source StateFlow stream or its embedded CoreStream.
        fn watch(
            &self,
            request: CoreWatchRequest,
        ) -> Pin<Box<dyn std::future::Future<Output = Result<CoreEventStream, CoreLinkError>>>>
        {
            let openedEmbeddedStream = self.openedEmbeddedStream.clone();
            Box::pin(async move {
                if request.target == CORE_INTERNAL_TARGET
                    && request.propertyName == "chatMessagesFlow"
                {
                    let source = Arc::new(CoreStreamSource::new(|request| {
                        let (sender, receiver) = core_event_stream_channel();
                        sender
                            .send(CoreEvent {
                                requestId: Some(request.requestId.clone()),
                                target: request.target.clone(),
                                propertyName: request.propertyName.clone(),
                                kind: CoreEventKind::Changed,
                                value: CoreValue::String("unused-source".to_string()),
                            })
                            .expect("test stream receiver must be open");
                        Ok(receiver)
                    }));
                    let value = to_core_value(RoutedFlowValue {
                        contentStream: Some(CoreStream::fromSourceWithId(
                            "route-stream-1".to_string(),
                            source,
                        )),
                    })?;
                    let (sender, receiver) = core_event_stream_channel();
                    sender
                        .send(CoreEvent {
                            requestId: Some(request.requestId),
                            target: request.target.clone(),
                            propertyName: request.propertyName,
                            kind: CoreEventKind::Snapshot,
                            value,
                        })
                        .expect("test flow receiver must be open");
                    return Ok(receiver);
                }

                if request.target == CORE_STREAM_TARGET
                    && request.propertyName == "openCoreStream"
                {
                    openedEmbeddedStream.store(true, Ordering::Release);
                    let arguments = object_args(request.args.clone())?;
                    assert_eq!(
                        arguments.get(CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT),
                        Some(&CoreValue::String("chatMessagesFlow".to_string()))
                    );
                    assert_eq!(
                        arguments.get(CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT),
                        Some(&CoreValue::String("watch".to_string()))
                    );
                    assert!(arguments
                        .get(CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT)
                        .is_some());
                    let (sender, receiver) = core_event_stream_channel();
                    sender
                        .send(CoreEvent {
                            requestId: Some(request.requestId.clone()),
                            target: request.target.clone(),
                            propertyName: request.propertyName.clone(),
                            kind: CoreEventKind::Changed,
                            value: CoreValue::String("route-chunk".to_string()),
                        })
                        .expect("test embedded receiver must be open");
                    sender
                        .send(CoreEvent {
                            requestId: Some(request.requestId),
                            target: request.target.clone(),
                            propertyName: request.propertyName,
                            kind: CoreEventKind::Completed,
                            value: CoreValue::Null,
                        })
                        .expect("test embedded receiver must be open");
                    return Ok(receiver);
                }

                Err(CoreLinkError::new(
                    "TEST_WATCH_NOT_REGISTERED",
                    request.registryKey(),
                ))
            })
        }
    }

    /// Verifies routed StateFlow values preserve embedded stream sources when re-serialized.
    #[tokio::test(flavor = "current_thread")]
    async fn routed_state_flow_embedded_stream_opens_through_route_runtime() {
        installTestRuntimeScheduler();
        let runtime = Arc::new(EmbeddedStreamRouteRuntime::new());
        let stateFlow = core_route_state_flow::<RoutedFlowValue>(
            runtime.clone(),
            "chatMessagesFlow",
            CoreValue::Map(BTreeMap::from([(
                "chatId".to_string(),
                CoreValue::String("chat-1".to_string()),
            )])),
        )
        .await
        .expect("test route flow must open");

        let value = stateFlow.value();
        let streamDescriptor = value
            .contentStream
            .as_ref()
            .expect("test flow value must carry a stream")
            .descriptor
            .clone();
        let (_encodedValue, attachments) =
            operit_link::withCoreStreamCaptureSync(|| to_core_value(value).unwrap());
        assert_eq!(attachments.len(), 1);

        let streamPool = Arc::new(CoreStreamPool::new());
        streamPool.adoptAll(attachments);
        let mut stream = streamPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                CoreRequestId::new("embedded-open").0,
                streamDescriptor.target,
                streamDescriptor.propertyName,
                streamDescriptor.args,
            ))
            .expect("test embedded stream must open");

        let changed = tokio::time::timeout(Duration::from_secs(1), stream.recv())
            .await
            .expect("test embedded stream must emit")
            .expect("test embedded stream must stay open");
        assert_eq!(changed.kind, CoreEventKind::Changed);
        assert_eq!(changed.value, CoreValue::String("route-chunk".to_string()));
        assert!(runtime.openedEmbeddedStream.load(Ordering::Acquire));
    }

    /// Verifies duplicate attachments do not reopen one logical stream.
    #[tokio::test(flavor = "current_thread")]
    async fn stream_pool_keeps_one_source_for_duplicate_logical_stream_id() {
        let streamId = "duplicate-logical-stream".to_string();
        let firstSource = Arc::new(CoreStreamSource::new(|request| {
            let (sender, receiver) = core_event_stream_channel();
            sender
                .send(CoreEvent {
                    requestId: Some(request.requestId.clone()),
                    target: request.target.clone(),
                    propertyName: request.propertyName.clone(),
                    kind: CoreEventKind::Changed,
                    value: CoreValue::String("first-source".to_string()),
                })
                .expect("test stream receiver must be open");
            sender
                .send(CoreEvent {
                    requestId: Some(request.requestId),
                    target: request.target.clone(),
                    propertyName: request.propertyName,
                    kind: CoreEventKind::Completed,
                    value: CoreValue::Null,
                })
                .expect("test stream receiver must be open");
            Ok(receiver)
        }));
        let secondSource = Arc::new(CoreStreamSource::new(|request| {
            let (sender, receiver) = core_event_stream_channel();
            sender
                .send(CoreEvent {
                    requestId: Some(request.requestId.clone()),
                    target: request.target.clone(),
                    propertyName: request.propertyName.clone(),
                    kind: CoreEventKind::Changed,
                    value: CoreValue::String("second-source".to_string()),
                })
                .expect("test stream receiver must be open");
            sender
                .send(CoreEvent {
                    requestId: Some(request.requestId),
                    target: request.target.clone(),
                    propertyName: request.propertyName,
                    kind: CoreEventKind::Completed,
                    value: CoreValue::Null,
                })
                .expect("test stream receiver must be open");
            Ok(receiver)
        }));
        let streamPool = Arc::new(CoreStreamPool::new());
        streamPool.adoptAll(vec![
            CoreStreamAttachment {
                streamId: streamId.clone(),
                source: firstSource,
            },
            CoreStreamAttachment {
                streamId: streamId.clone(),
                source: secondSource,
            },
        ]);

        let mut stream = streamPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                "duplicate-logical-open",
                CORE_STREAM_TARGET,
                "openCoreStream",
                CoreValue::Map(BTreeMap::from([(
                    "streamId".to_string(),
                    CoreValue::String(streamId),
                )])),
            ))
            .expect("duplicate logical stream must open");

        let first = stream
            .recv()
            .await
            .expect("duplicate logical stream must emit first event");
        assert_eq!(first.value, CoreValue::String("first-source".to_string()));
        let completed = stream
            .recv()
            .await
            .expect("duplicate logical stream must complete");
        assert_eq!(completed.kind, CoreEventKind::Completed);
        assert!(stream.recv().await.is_none());
    }
}
