//! Standard CoreLink operations over the identity owner's private host byte stream.

use super::GatewayControlClient::{
    ControlStream, GatewayConnector, CONTROL_CONNECT_TIMEOUT, CONTROL_READ_TIMEOUT,
};
use super::GatewayLinkTransport::{read_link_frame, write_link_batch, write_link_frame, MAX_LINK_FRAME_BYTES};
use bytes::BytesMut;
use operit_link::{
    decodeLinkResponseOwned, CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream,
    CoreLinkClient, CoreLinkError, CoreLinkPushRequestMessage, CoreLinkPushResponse,
    CoreLinkPushSession, CoreLinkRequest, CoreLinkResponse, CoreLinkSharedClient,
    CoreLinkWatchRequest, CoreLinkWatchResponse, CorePushItem, CorePushRequest, CoreValue,
    CoreWatchRequest, CoreLinkResponseFrame, CoreLinkFrameKind, CoreLinkOutput, CoreLinkWatchStream,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot, watch, Mutex as AsyncMutex, OwnedSemaphorePermit, Semaphore};

/// Resolves a separate binary endpoint under the same private identity namespace.
pub fn gateway_link_socket_path(control: &Path) -> PathBuf {
    let mut endpoint = control.as_os_str().to_owned();
    endpoint.push(".link");
    endpoint.into()
}

/// Converts carrier failures without changing service errors carried by CoreLink.
fn transport_error(message: impl Into<String>) -> CoreLinkError {
    CoreLinkError::new("GATEWAY_TRANSPORT", message)
}

struct Channel {
    stream: ControlStream,
    pending: BytesMut,
    scratch: Vec<u8>,
}

impl Channel {
    /// Sends the standard request directly, with no gateway payload envelope.
    async fn send(&mut self, request: &CoreLinkRequest) -> Result<(), CoreLinkError> {
        write_link_frame(&mut self.stream, request, &mut self.scratch)
            .await
            .map_err(transport_error)
    }

    /// Retains binary fields as slices of the received frame allocation.
    async fn receive(&mut self) -> Result<CoreLinkResponse, CoreLinkError> {
        let frame = read_link_frame(&mut self.stream, &mut self.pending)
            .await
            .map_err(transport_error)?;
        frame.response().and_then(|frame| frame.decode()).map_err(|error| transport_error(error.to_string()))
    }

    /// Requires the matching operation and correlation before reusing a connection.
    async fn exchange(
        &mut self,
        request: &CoreLinkRequest,
    ) -> Result<CoreLinkResponse, CoreLinkError> {
        let exchange = async {
            self.send(request).await?;
            let response = self.receive().await?;
            let matches = match (request, &response) {
                (CoreLinkRequest::Call(request), CoreLinkResponse::Call(response)) => {
                    request.requestId == response.requestId
                }
                (CoreLinkRequest::Watch(request), CoreLinkResponse::Watch { requestId, .. }) => {
                    let expected = match request {
                        CoreLinkWatchRequest::Open(request)
                        | CoreLinkWatchRequest::Snapshot(request) => &request.requestId,
                        CoreLinkWatchRequest::Close { requestId } => requestId,
                    };
                    expected == requestId
                }
                (CoreLinkRequest::Push(request), CoreLinkResponse::Push { pushId, .. }) => {
                    let expected = match request {
                        CoreLinkPushRequestMessage::Open(request) => &request.requestId.0,
                        CoreLinkPushRequestMessage::Item(item) => &item.pushId,
                        CoreLinkPushRequestMessage::Close { pushId } => pushId,
                    };
                    expected == pushId
                }
                _ => false,
            };
            if !matches {
                return Err(transport_error(
                    "Gateway Link response correlation mismatch",
                ));
            }
            Ok(response)
        };
        tokio::time::timeout(CONTROL_READ_TIMEOUT, exchange)
            .await
            .map_err(|_| transport_error("Gateway Link response timed out"))?
    }
}

type Reply = oneshot::Sender<Result<CoreLinkResponseFrame, CoreLinkError>>;
struct Submission {
    request: CoreLinkRequest,
    reply: Reply,
    permit: OwnedSemaphorePermit,
}
struct RpcConnection {
    outgoing: mpsc::Sender<Submission>,
    slots: Arc<Semaphore>,
    failure: Arc<Mutex<Option<CoreLinkError>>>,
}

impl RpcConnection {
    /// Keeps the carrier's first failure visible after its dispatcher has exited.
    fn closed_error(&self) -> CoreLinkError {
        self.failure
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| transport_error("Link RPC connection is closed"))
    }
}

/// Uses standard operation family and request correlation without a gateway identifier.
fn request_key(request: &CoreLinkRequest) -> Result<(u8, String), CoreLinkError> {
    match request {
        CoreLinkRequest::Call(request) => Ok((0, request.requestId.0.clone())),
        CoreLinkRequest::Watch(CoreLinkWatchRequest::Snapshot(request)) => {
            Ok((1, request.requestId.0.clone()))
        }
        _ => Err(transport_error(
            "Only independent calls and snapshots use the RPC dispatcher",
        )),
    }
}

/// Multiplexes independent standard Link responses while preserving their original IDs.
async fn run_rpc(
    channel: Channel,
    mut outgoing: mpsc::Receiver<Submission>,
    failure: Arc<Mutex<Option<CoreLinkError>>>,
) {
    let (mut reader, mut writer) = tokio::io::split(channel.stream);
    let pending = Mutex::new(HashMap::<(u8, String), (Reply, OwnedSemaphorePermit)>::new());
    let write = async {
        let mut submissions = Vec::with_capacity(128);
        let mut scratch = channel.scratch;
        loop {
            let count = outgoing.recv_many(&mut submissions, 128).await;
            if count == 0 {
                return Ok::<(), CoreLinkError>(());
            }
            let mut requests = Vec::with_capacity(count);
            for submission in submissions.drain(..) {
                if submission.reply.is_closed() {
                    continue;
                }
                let key = match request_key(&submission.request) {
                    Ok(key) => key,
                    Err(error) => {
                        // One malformed request must not tear down the shared carrier.
                        let _ = submission.reply.send(Err(error));
                        continue;
                    }
                };
                let mut replies = pending.lock().unwrap();
                if replies.contains_key(&key) {
                    let _ = submission
                        .reply
                        .send(Err(transport_error("Duplicate in-flight Link correlation")));
                    continue;
                }
                // Oversized payloads fail only their own request: the previous behavior
                // poisoned the whole connection, so one large WebView export killed every
                // concurrent call and left the plugin page in a zombie state.
                if operit_link::codec::encodedLinkSize(&submission.request)
                    .map(|size| size + 4 > MAX_LINK_FRAME_BYTES)
                    .unwrap_or(true)
                {
                    replies.remove(&key);
                    let _ = submission.reply.send(Err(CoreLinkError::new(
                        "GATEWAY_PAYLOAD_TOO_LARGE",
                        "Gateway Link payload exceeds the frame limit; stream it in chunks",
                    )));
                    continue;
                }
                replies.insert(key, (submission.reply, submission.permit));
                requests.push(submission.request);
            }
            write_link_batch(&mut writer, requests, &mut scratch)
                .await
                .map_err(transport_error)?;
        }
    };
    let read = async {
        let mut buffered = channel.pending;
        loop {
            let bytes = read_link_frame(&mut reader, &mut buffered)
                .await
                .map_err(transport_error)?;
            let response = bytes.response()
                .map_err(|error| transport_error(error.to_string()))?;
            let key = match response.kind {
                CoreLinkFrameKind::Call => (0, response.request_id.clone()),
                CoreLinkFrameKind::WatchSnapshot | CoreLinkFrameKind::WatchError => (1, response.request_id.clone()),
                _ => {
                    return Err(transport_error(
                        "Unexpected response on Link RPC connection",
                    ))
                }
            };
            let (reply, _permit) = pending
                .lock()
                .unwrap()
                .remove(&key)
                .ok_or_else(|| transport_error("Unknown Link response correlation"))?;
            // Cancelled receivers keep their correlation until this exact response is consumed.
            let _ = reply.send(Ok(response));
        }
    };
    let result = tokio::select! { result = write => result, result = read => result };
    let error = result
        .as_ref()
        .err()
        .cloned()
        .unwrap_or_else(|| transport_error("Link RPC connection closed"));
    *failure.lock().unwrap() = Some(error.clone());
    if result.is_err() {
        operit_util::AppLogger::AppLogger::e(
            "GatewayLink",
            &format!("RPC dispatcher stopped: {}: {}", error.code, error.message),
        );
    }
    outgoing.close();
    for (_, (reply, _permit)) in pending.into_inner().unwrap() {
        let _ = reply.send(Err(error.clone()));
    }
    while let Some(submission) = outgoing.recv().await {
        let _ = submission.reply.send(Err(error.clone()));
    }
}

/// A thin adapter to CoreLink's existing Call, Watch and Push protocol.
/// Clones multiplex independent calls over one persistent connection; streams own their connection.
#[derive(Clone)]
pub struct GatewayCoreLinkClient {
    socket_path: PathBuf,
    connect: GatewayConnector,
    rpc: Arc<AsyncMutex<Option<Arc<RpcConnection>>>>,
}

impl GatewayCoreLinkClient {
    /// Uses the same binary Link representation over the platform-selected carrier.
    pub fn with_connector(socket_path: PathBuf, connect: GatewayConnector) -> Self {
        Self {
            socket_path,
            connect,
            rpc: Arc::new(AsyncMutex::new(None)),
        }
    }

    /// Opens a carrier once; errors are returned without retries or protocol switching.
    async fn connect_channel(&self, operation: &str) -> Result<Channel, CoreLinkError> {
        let stream = tokio::time::timeout(
            CONTROL_CONNECT_TIMEOUT,
            (self.connect)(self.socket_path.clone()),
        )
        .await
        .map_err(|_| transport_error(format!(
            "Gateway Link connection timed out after {} ms: operation={operation} endpoint={}",
            CONTROL_CONNECT_TIMEOUT.as_millis(), self.socket_path.display(),
        )))?
        .map_err(|error| transport_error(error.to_string()))?;
        Ok(Channel {
            stream,
            pending: BytesMut::new(),
            scratch: Vec::new(),
        })
    }

    /// Retains an idle frontend's Link connection until its last client clone is dropped.
    pub async fn connect(&self) -> Result<(), CoreLinkError> {
        self.connection().await.map(|_| ())
    }

    /// Reuses a live dispatcher or opens a fresh carrier for a new request.
    async fn connection(&self) -> Result<Arc<RpcConnection>, CoreLinkError> {
        let mut rpc = self.rpc.lock().await;
        if let Some(connection) = rpc.as_ref().filter(|connection| !connection.outgoing.is_closed()) {
            return Ok(connection.clone());
        }
        let channel = self.connect_channel("RPC").await?;
        let (outgoing, incoming) = mpsc::channel(1024);
        let failure = Arc::new(Mutex::new(None));
        tokio::task::spawn(run_rpc(channel, incoming, failure.clone()));
        let connection = Arc::new(RpcConnection {
            outgoing,
            slots: Arc::new(Semaphore::new(1024)),
            failure,
        });
        *rpc = Some(connection.clone());
        Ok(connection)
    }

    /// Shares a multiplexed dispatcher without replaying calls whose outcome is uncertain.
    async fn exchange(&self, request: CoreLinkRequest) -> Result<CoreLinkResponseFrame, CoreLinkError> {
        let connection = self.connection().await?;
        let (reply, response) = oneshot::channel();
        let exchange = async {
            let permit = connection
                .slots
                .clone()
                .acquire_owned()
                .await
                .map_err(|error| transport_error(error.to_string()))?;
            connection
                .outgoing
                .send(Submission {
                    request,
                    reply,
                    permit,
                })
                .await
                .map_err(|_| connection.closed_error())?;
            response
                .await
                .map_err(|_| connection.closed_error())?
        };
        tokio::time::timeout(CONTROL_READ_TIMEOUT, exchange)
            .await
            .map_err(|_| transport_error("Link RPC response timed out"))?
    }
}

#[async_trait::async_trait(?Send)]
impl CoreLinkSharedClient for GatewayCoreLinkClient {
    /// Executes a call without rebuilding the transport or wrapping its payload.
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        let id = request.requestId.clone();
        match async {
            let frame = self.exchange(CoreLinkRequest::Call(request)).await?;
            frame.decode().map_err(|error| transport_error(error.to_string()))
        }.await {
            Ok(CoreLinkResponse::Call(response)) => response,
            Ok(_) => CoreCallResponse::err(id, transport_error("Expected a Link call response")),
            Err(error) => CoreCallResponse::err(id, error),
        }
    }

    /// Reads a snapshot through the standard Watch operation family.
    #[allow(non_snake_case)]
    async fn watchSnapshot(&self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        let frame = self
            .exchange(CoreLinkRequest::Watch(CoreLinkWatchRequest::Snapshot(
                request,
            )))
            .await?;
        match frame.decode().map_err(|error| transport_error(error.to_string()))? {
            CoreLinkResponse::Watch {
                result: Ok(CoreLinkWatchResponse::Snapshot(event)),
                ..
            } => Ok(event),
            CoreLinkResponse::Watch {
                result: Err(error), ..
            } => Err(error),
            _ => Err(transport_error("Expected a Link watch snapshot")),
        }
    }

    /// Returns the original standard response frame for the final consumer to decode.
    #[allow(non_snake_case)]
    async fn callOutput(&self, request: CoreCallRequest) -> Result<CoreLinkOutput<CoreValue>, CoreLinkError> {
        self.exchange(CoreLinkRequest::Call(request)).await.map(CoreLinkOutput::Frame)
    }

    /// Retains the complete snapshot frame instead of expanding its business value.
    #[allow(non_snake_case)]
    async fn watchSnapshotOutput(&self, request: CoreWatchRequest) -> Result<CoreLinkOutput<CoreEvent>, CoreLinkError> {
        self.exchange(CoreLinkRequest::Watch(CoreLinkWatchRequest::Snapshot(request))).await.map(CoreLinkOutput::Frame)
    }

    /// Materializes events only for callers that explicitly request typed Rust values.
    async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        Ok(self.watchOutput(request).await?.mapWhile(|output| {
            match output.and_then(CoreLinkOutput::into_event) {
                Ok(event) => Some(event),
                Err(error) => {
                    operit_util::AppLogger::AppLogger::e("GatewayLink", &format!("Watch terminated: {error:?}"));
                    None
                }
            }
        }))
    }

    /// Relays bounded standard watch frames with cancellation and carrier errors intact.
    #[allow(non_snake_case)]
    async fn watchOutput(&self, request: CoreWatchRequest) -> Result<CoreLinkWatchStream, CoreLinkError> {
        let id = request.requestId.clone();
        let operation = format!(
            "Watch target={} property={} request={}",
            request.target, request.propertyName, request.requestId.0,
        );
        let mut channel = self.connect_channel(&operation).await?;
        match channel.exchange(&CoreLinkRequest::Watch(CoreLinkWatchRequest::Open(request))).await? {
            CoreLinkResponse::Watch { result: Ok(CoreLinkWatchResponse::Opened), .. } => {},
            CoreLinkResponse::Watch { result: Err(error), .. } => return Err(error),
            _ => return Err(transport_error("Expected a Link watch-open acknowledgement")),
        }
        let (sender, stream) = CoreEventStream::boundedChannel(32);
        let (cancel, mut cancelled) = watch::channel(false);
        tokio::task::spawn(async move {
            let forward = async {
                loop {
                    let bytes = read_link_frame(&mut channel.stream, &mut channel.pending).await.map_err(transport_error)?;
                    let frame = bytes.response().map_err(|error| transport_error(error.to_string()))?;
                    if frame.request_id != id.0 { return Err(transport_error("Link watch correlation mismatch")); }
                    match frame.kind {
                        CoreLinkFrameKind::WatchEvent(_) => if sender.send(Ok(CoreLinkOutput::Frame(frame))).await.is_err() { return Ok(()); },
                        CoreLinkFrameKind::WatchClosed => return Ok(()),
                        CoreLinkFrameKind::WatchError => {
                            let response = frame.decode().map_err(|error| transport_error(error.to_string()))?;
                            let CoreLinkResponse::Watch { result: Err(error), .. } = response else { unreachable!() };
                            return Err(error);
                        }
                        _ => return Err(transport_error("Expected a Link watch event or close")),
                    }
                }
            };
            tokio::select! {
                biased;
                _ = cancelled.changed() => {},
                result = forward => if let Err(error) = result {
                    tokio::select! {
                        biased;
                        _ = cancelled.changed() => {},
                        _ = sender.send(Err(error)) => {},
                    }
                },
            }
        });
        Ok(stream.withOnClose(move || { let _ = cancel.send(true); }))
    }

    /// Opens the standard ordered Push session on its own persistent carrier.
    #[allow(non_snake_case)]
    async fn openPush(
        &self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let push_id = request.requestId.0.clone();
        let operation = format!(
            "Push target={} method={} request={push_id}",
            request.target, request.methodName,
        );
        let mut channel = self.connect_channel(&operation).await?;
        match channel
            .exchange(&CoreLinkRequest::Push(CoreLinkPushRequestMessage::Open(
                request,
            )))
            .await?
        {
            CoreLinkResponse::Push {
                result: Ok(CoreLinkPushResponse::Opened),
                ..
            } => {}
            CoreLinkResponse::Push {
                result: Err(error), ..
            } => return Err(error),
            _ => return Err(transport_error("Expected a Link push-open acknowledgement")),
        }
        Ok(Box::new(GatewayPushSession {
            channel: Some(channel),
            push_id,
            sequence: 0,
        }))
    }
}

#[async_trait::async_trait(?Send)]
impl CoreLinkClient for GatewayCoreLinkClient {
    /// Uses the same standard shared adapter for mutable clients.
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        CoreLinkSharedClient::call(self, request).await
    }
    /// Uses the standard Watch snapshot operation.
    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        CoreLinkSharedClient::watchSnapshot(self, request).await
    }
    /// Uses the standard Watch lifecycle.
    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        CoreLinkSharedClient::watch(self, request).await
    }
    /// Uses the standard Push lifecycle.
    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        CoreLinkSharedClient::openPush(self, request).await
    }
}

struct GatewayPushSession {
    channel: Option<Channel>,
    push_id: String,
    sequence: u64,
}

#[async_trait::async_trait]
impl CoreLinkPushSession for GatewayPushSession {
    /// Requires the exact sequence acknowledgement before sending the next item.
    async fn send(&mut self, value: CoreValue) -> Result<(), CoreLinkError> {
        let next = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| transport_error("Push sequence exhausted"))?;
        let mut channel = self
            .channel
            .take()
            .ok_or_else(|| transport_error("Push connection is closed"))?;
        let request = CoreLinkRequest::Push(CoreLinkPushRequestMessage::Item(CorePushItem {
            pushId: self.push_id.clone(),
            sequence: self.sequence,
            args: value,
        }));
        match channel.exchange(&request).await? {
            CoreLinkResponse::Push {
                result: Ok(CoreLinkPushResponse::ItemAccepted { sequence }),
                ..
            } if sequence == self.sequence => {
                self.sequence = next;
                self.channel = Some(channel);
                Ok(())
            }
            CoreLinkResponse::Push {
                result: Err(error), ..
            } => Err(error),
            _ => Err(transport_error(
                "Expected the matching Link push-item acknowledgement",
            )),
        }
    }

    /// Requires an explicit standard close response; EOF remains a transport error.
    async fn close(mut self: Box<Self>) -> Result<(), CoreLinkError> {
        let mut channel = self
            .channel
            .take()
            .ok_or_else(|| transport_error("Push connection is closed"))?;
        let request = CoreLinkRequest::Push(CoreLinkPushRequestMessage::Close {
            pushId: self.push_id.clone(),
        });
        match channel.exchange(&request).await? {
            CoreLinkResponse::Push {
                result: Ok(CoreLinkPushResponse::Closed),
                ..
            } => Ok(()),
            CoreLinkResponse::Push {
                result: Err(error), ..
            } => Err(error),
            _ => Err(transport_error(
                "Expected a Link push-close acknowledgement",
            )),
        }
    }
}

#[cfg(test)]
#[path = "GatewayLinkClientTests.rs"]
mod tests;
