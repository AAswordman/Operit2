//! WebSocket transport: 客户端与 upgrade socket 都由 Host 拥有。
use super::{
    inbox::Inbox,
    stream::{ByteConnection, FramedPeerConnection},
};
use crate::{PeerConnection, PeerEndpoint, PeerListener, PeerTransport};
use async_trait::async_trait;
use operit_host_api::{
    HostManager::HostManager, HostRuntimeTaskSchedulerHost, HttpServer::*, WebSocketHost,
    WebSocketRequestData,
};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

struct Client {
    host: Arc<dyn WebSocketHost>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    id: String,
    inbox: Arc<Inbox>,
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.host.closeWebSocket(&self.id);
    }
}
#[async_trait]
impl ByteConnection for Client {
    /// Apply the same write deadline as the server while the Host waits for queue space.
    async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.inbox.status()?;
        tokio::select! {
            biased;
            result = self.host.sendWebSocketMessageAsync(&self.id, bytes.to_vec()) =>
                result.map_err(|error| error.to_string()),
            _ = self.scheduler.waitForHostRuntimeDelay(30000) => Err("WebSocket write timed out".into()),
        }
    }
    async fn read(&self) -> Result<Option<Vec<u8>>, String> {
        self.inbox.read().await
    }
    async fn close(&self) {
        self.inbox.finish(Ok(()));
        let _ = self.host.closeWebSocket(&self.id);
    }
}
/// Opens one Host-owned WebSocket byte stream for peer and relay transports.
pub(super) async fn open(
    host: &HostManager,
    address: &str,
    maxMessageBytes: usize,
) -> Result<Arc<dyn ByteConnection>, String> {
    let provider = host.webSocketHost.clone().ok_or("WebSocket Host is not installed")?;
    let scheduler = host.hostRuntimeTaskSchedulerHost.clone().ok_or("Host task scheduler is not installed")?;
    let inbox = Inbox::new(maxMessageBytes);
    let client = Arc::new(Client {
        host: provider.clone(),
        scheduler,
        id: uuid::Uuid::new_v4().to_string(),
        inbox: inbox.clone(),
    });
    let (opened, mut ready) = mpsc::channel(1);
    let failed = opened.clone();
    let data = inbox.clone();
    provider
        .openWebSocket(
            client.id.clone(),
            WebSocketRequestData {
                url: address.to_owned(),
                headers: vec![],
                connectTimeoutSeconds: 15,
                ignoreSsl: false,
            },
            Arc::new(move || { let _ = opened.try_send(Ok(())); }),
            Arc::new(move |bytes| data.put(bytes)),
            Arc::new(move |result| {
                let error = result.as_ref().err().cloned().unwrap_or_else(|| "WebSocket closed before opening".into());
                let _ = failed.try_send(Err(error));
                inbox.finish(result);
            }),
        )
        .map_err(|e| e.to_string())?;
    ready.recv().await.ok_or("WebSocket opening cancelled")??;
    Ok(client)
}

/// Wraps a Host WebSocket with the existing ordered Link framing.
pub(super) async fn connect(
    host: &HostManager, source: PeerEndpoint, target: PeerEndpoint, maxMessageBytes: usize,
) -> Result<Arc<dyn PeerConnection>, String> {
    let client = open(host, &target.address, maxMessageBytes).await?;
    Ok(FramedPeerConnection::new(source, target, PeerTransport::WebSocket, client, maxMessageBytes))
}
struct Server {
    remote: Option<std::net::SocketAddr>,
    output: mpsc::Sender<(Vec<u8>, oneshot::Sender<Result<(), String>>)>,
    inbox: Arc<Inbox>,
    stop: tokio::sync::watch::Sender<bool>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}
#[async_trait]
impl ByteConnection for Server {
    /// Returns the concrete Host-bound transport address.
    fn remoteAddress(&self) -> Option<std::net::SocketAddr> {
        self.remote
    }
    async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.inbox.status()?;
        let (tx, rx) = oneshot::channel();
        self.output
            .send((bytes.to_vec(), tx))
            .await
            .map_err(|_| "WebSocket closed".to_string())?;
        rx.await
            .map_err(|_| "WebSocket write cancelled".to_string())?
    }
    async fn read(&self) -> Result<Option<Vec<u8>>, String> {
        self.inbox.read().await
    }
    async fn close(&self) {
        self.stop.send_replace(true);
        self.inbox.finish(Ok(()));
    }
}
/// Cancels backpressured writes when the connection closes or the Host deadline expires.
async fn sendFrame(
    send: impl std::future::Future<Output = operit_host_api::HostResult<()>>,
    stopped: &mut tokio::sync::watch::Receiver<bool>,
    deadline: operit_host_api::HostRuntimeTurnFuture,
) -> Result<(), String> {
    tokio::select! {
        biased;
        _ = stopped.changed() => Err("WebSocket closed".into()),
        result = send => result.map_err(|error| error.to_string()),
        _ = deadline => Err("WebSocket write timed out".into()),
    }
}

/// Builds WebSocket connection endpoints from the actual shared Host binding.
pub(super) async fn listen(
    registry: &super::network::ServerRegistry,
    host: &HostManager,
    source: PeerEndpoint,
    maxMessageBytes: usize,
) -> Result<Arc<dyn PeerListener>, String> {
    let address = source.address.clone();
    let scheduler = host.hostRuntimeTaskSchedulerHost.clone().ok_or("Host task scheduler is not installed")?;
    let (tx, rx) = mpsc::channel(32);
    let handler = move |boundAddress: &str| {
        let mut source = source;
        source.address = boundAddress.to_owned();
        let handler: HttpServerHandler = Arc::new(move |mut request| {
            let scheduler = scheduler.clone();
            let tx = tx.clone();
            let source = source.clone();
            Box::pin(async move {
                let remote = request.extensions().get::<RemoteAddress>().map(|address| address.0);
                let Some(upgrade) = request.extensions_mut().remove::<WebSocketUpgrade>() else {
                    return super::http::response(400);
                };
                let Ok(slot) = tx.try_reserve_owned() else {
                    return super::http::response(503);
                };
                upgrade.accept(Box::new(move |mut socket| Box::pin(async move {
                let (output, mut outgoing) = mpsc::channel::<(Vec<u8>, oneshot::Sender<Result<(), String>>)>(32);
                let (stop, mut stopped) = tokio::sync::watch::channel(false);
                let inbox = Inbox::new(maxMessageBytes);
                let connection = Arc::new(Server { remote, output, inbox: inbox.clone(), stop });
                slot.send(FramedPeerConnection::new(source, PeerEndpoint { nodeId: String::new(), address: String::new() }, PeerTransport::WebSocket, connection, maxMessageBytes) as Arc<dyn PeerConnection>);
                let result: Result<(), String> = async {
                    loop {
                        tokio::select! {
                            biased;
                            _ = stopped.changed() => break,
                            outgoing = outgoing.recv() => match outgoing {
                                Some((bytes, ack)) => {
                                    let result = sendFrame(socket.send(WebSocketMessage::Binary(bytes)), &mut stopped, scheduler.waitForHostRuntimeDelay(30000)).await;
                                    let _ = ack.send(result.clone()); result?;
                                },
                                None => break,
                            },
                            incoming = socket.recv() => match incoming {
                                Some(Ok(WebSocketMessage::Binary(bytes))) => { inbox.put(bytes); inbox.status()?; },
                                Some(Ok(WebSocketMessage::Ping(bytes))) => sendFrame(socket.send(WebSocketMessage::Pong(bytes)), &mut stopped, scheduler.waitForHostRuntimeDelay(30000)).await?,
                                Some(Ok(WebSocketMessage::Pong(_))) => {},
                                Some(Ok(WebSocketMessage::Text(_))) => return Err("Link requires binary WebSocket messages".into()),
                                Some(Err(e)) => return Err(e.to_string()),
                                _ => break,
                            },
                        }
                    }
                    Ok(())
                }.await;
                // Pairing and one-shot calls send their last response and close.
                // Dropping the upgraded socket without a Close frame reports a
                // protocol reset, which can hide that already-buffered response.
                if result.is_ok() {
                    tokio::select! {
                        _ = socket.send(WebSocketMessage::Close(None)) => {},
                        _ = scheduler.waitForHostRuntimeDelay(1000) => {},
                    }
                }
                inbox.finish(result);
            }))).unwrap_or_else(|_| super::http::response(500))
            })
        });
        handler
    };
    // bind address belongs to the listener, not a remote websocket URL.
    super::network::serve(registry, host, &address, PeerTransport::WebSocket, rx,
        |address| super::network::Handler::Http(handler(address))).await
}

/// A blocked frame must release its buffer on either shutdown or timeout.
#[tokio::test]
async fn stalled_server_writes_release_on_stop_and_timeout() {
    use std::future::pending;
    let (stop, mut stopped) = tokio::sync::watch::channel(false);
    let write = sendFrame(pending(), &mut stopped, Box::pin(pending()));
    tokio::pin!(write);
    assert!(futures_util::poll!(&mut write).is_pending());
    stop.send_replace(true);
    assert!(matches!(futures_util::poll!(&mut write), std::task::Poll::Ready(Err(_))));
    let timeout = sendFrame(pending(), &mut stop.subscribe(), Box::pin(async { Ok(()) })).await;
    assert_eq!(timeout.unwrap_err(), "WebSocket write timed out");
}
