//! Bluetooth Classic 字节流适配；连接、收发和关闭全部调用 Host。
//! BLE GATT 不是 Classic 字节流，不在这里假装成同一种传输。
use super::{
    inbox::Inbox,
    stream::{ByteConnection, FramedPeerConnection},
};
use crate::{PeerConnection, PeerEndpoint, PeerListener, PeerTransport};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine};
use operit_host_api::{HostManager::HostManager, *};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::{mpsc, watch, Mutex};

// Identifies the transport service, not a peer identity or authorization.
const LINK_SERVICE_UUID: &str = "959f4b7a-b6b8-491f-aabd-9c54c931a7d3";
struct Session {
    host: Arc<dyn BluetoothHost>,
    id: String,
    closed: AtomicBool,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
}
impl Session {
    /// Schedules exactly one close and lets an explicit caller await its receipt.
    fn close(&self) -> Option<tokio::sync::oneshot::Receiver<()>> {
        if self.closed.swap(true, Ordering::SeqCst) {
            return None;
        }
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let host = self.host.clone();
        let id = self.id.clone();
        self.scheduler.scheduleHostRuntimeAsyncTask("peer-bluetooth-close", Box::new(move || Box::pin(async move {
            let _ = host.bluetoothClose(&id).await;
            let _ = sender.send(());
        }))).ok()?;
        Some(receiver)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
struct Connection {
    session: Arc<Session>,
    inbox: Arc<Inbox>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.session.close();
        self.inbox.finish(Ok(()));
    }
}
#[async_trait]
impl ByteConnection for Connection {
    async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.inbox.status()?;
        let session = &self.session;
            if session.closed.load(Ordering::SeqCst) {
                return Err("Bluetooth Link closed".into());
            }
            let result = session.host.bluetoothSend(
                &session.id,
                BluetoothPayload {
                    text: None,
                    dataBase64: Some(STANDARD.encode(bytes)),
                },
            ).await.map_err(|e| e.to_string())?;
            if result.bytesWritten != bytes.len() as i64 {
                return Err("Incomplete Bluetooth Link write".into());
            }
        Ok(())
    }
    async fn read(&self) -> Result<Option<Vec<u8>>, String> {
        self.inbox.read().await
    }
    async fn close(&self) {
        if let Some(receipt) = self.session.close() {
            let _ = receipt.await;
        }
        self.inbox.finish(Ok(()));
    }
}
fn wrap(
    host: Arc<dyn BluetoothHost>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    data: BluetoothSessionData,
    source: PeerEndpoint,
    target: PeerEndpoint,
    maxMessageBytes: usize,
) -> Result<Arc<dyn PeerConnection>, String> {
    let session = Arc::new(Session {
        host,
        id: data.sessionId,
        closed: AtomicBool::new(false),
        scheduler: scheduler.clone(),
    });
    let inbox = Inbox::new(maxMessageBytes);
    let connection = Arc::new(Connection {
        session: session.clone(),
        inbox: inbox.clone(),
    });
    // A single Host-owned pump preserves bytes if runtime cancels receive().
    // close() releases the Host session and wakes blocking read; no runtime timer loop.
    scheduler
        .scheduleHostRuntimeAsyncTask(
            "peer-bluetooth-read",
            Box::new(move || Box::pin(async move {
                let result = async {
                    while !session.closed.load(Ordering::SeqCst) {
                        let data = session
                            .host
                            .bluetoothRead(BluetoothReadRequest {
                                sessionId: session.id.clone(),
                                maxBytes: 4096,
                                timeoutMs: -1,
                            }).await
                            .map_err(|e| e.to_string())?;
                        if session.closed.load(Ordering::SeqCst) {
                            break;
                        }
                        if data.bytesRead == 0 {
                            break;
                        }
                        let bytes = STANDARD
                            .decode(
                                data.dataBase64
                                    .ok_or("Bluetooth Host returned non-binary data")?,
                            )
                            .map_err(|e| e.to_string())?;
                        if data.bytesRead != bytes.len() as i64 || bytes.len() > 4096 {
                            return Err("Invalid Bluetooth Host read length".into());
                        }
                        inbox.put(bytes);
                        inbox.status()?;
                    }
                    Ok(())
                }.await;
                inbox.finish(result);
                let _ = session.close();
            })),
        )
        .map_err(|e| e.to_string())?;
    Ok(FramedPeerConnection::new(
        source,
        target,
        PeerTransport::Bluetooth,
        connection,
        maxMessageBytes,
    ))
}
pub(super) async fn connect(
    host: &HostManager,
    source: PeerEndpoint,
    target: PeerEndpoint,
    maxMessageBytes: usize,
) -> Result<Arc<dyn PeerConnection>, String> {
    let provider = host
        .bluetoothHost
        .clone()
        .ok_or("Bluetooth Host is not installed")?;
    let scheduler = host
        .hostRuntimeTaskSchedulerHost
        .clone()
        .ok_or("Host task scheduler is not installed")?;
    let data = provider.bluetoothConnect(BluetoothClassicConnectRequest {
        address: target.address.clone(),
        uuid: LINK_SERVICE_UUID.into(),
    }).await.map_err(|e| e.to_string())?;
    wrap(provider, scheduler, data, source, target, maxMessageBytes)
}
struct Listener {
    session: Arc<Session>,
    incoming: Mutex<mpsc::Receiver<Result<Arc<dyn PeerConnection>, String>>>,
    stopped: watch::Sender<bool>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.stopped.send_replace(true);
        let _ = self.session.close();
    }
}
#[async_trait]
impl PeerListener for Listener {
    async fn accept(&self) -> Result<Option<Arc<dyn PeerConnection>>, String> {
        let mut stop = self.stopped.subscribe();
        if *stop.borrow() {
            return Ok(None);
        }
        let mut rx = self.incoming.lock().await;
        tokio::select! {
            biased;
            _ = stop.wait_for(|closed| *closed) => Ok(None),
            connection = rx.recv() => connection.transpose(),
        }
    }
    async fn close(&self) {
        self.stopped.send_replace(true);
        if let Some(receipt) = self.session.close() {
            let _ = receipt.await;
        }
        self.incoming.lock().await.close();
    }
}
pub(super) async fn listen(
    host: &HostManager,
    source: PeerEndpoint,
    maxMessageBytes: usize,
) -> Result<Arc<dyn PeerListener>, String> {
    let provider = host
        .bluetoothHost
        .clone()
        .ok_or("Bluetooth Host is not installed")?;
    let scheduler = host
        .hostRuntimeTaskSchedulerHost
        .clone()
        .ok_or("Host task scheduler is not installed")?;
    let data = provider.bluetoothListen(BluetoothClassicListenRequest {
        name: source.nodeId.clone(),
        uuid: LINK_SERVICE_UUID.into(),
    }).await.map_err(|e| e.to_string())?;
    let session = Arc::new(Session {
        host: provider.clone(),
        id: data.sessionId,
        closed: AtomicBool::new(false),
        scheduler: scheduler.clone(),
    });
    let (tx, rx) = mpsc::channel(32);
    let (stopped, _) = watch::channel(false);
    let listener = Arc::new(Listener {
        session: session.clone(),
        incoming: Mutex::new(rx),
        stopped,
    });
    let schedulerForConnections = scheduler.clone();
    scheduler
        .scheduleHostRuntimeAsyncTask(
            "peer-bluetooth-accept",
            Box::new(move || Box::pin(async move {
                while !session.closed.load(Ordering::SeqCst) {
                    let result = session.host.bluetoothAccept(BluetoothClassicAcceptRequest {
                        listenerSessionId: session.id.clone(),
                        timeoutMs: -1,
                    }).await;
                    if session.closed.load(Ordering::SeqCst) {
                        if let Ok(data) = result {
                            let _ = session.host.bluetoothClose(&data.sessionId).await;
                        }
                        break;
                    }
                    let result = result.map_err(|e| e.to_string()).and_then(|data| {
                        let target = PeerEndpoint {
                            nodeId: String::new(),
                            address: data.address.clone(),
                        };
                        wrap(
                            provider.clone(),
                            schedulerForConnections.clone(),
                            data,
                            source.clone(),
                            target,
                            maxMessageBytes,
                        )
                    });
                    let failed = result.is_err();
                    // No Host resource survives a full or closed accept queue.
                    if tx.try_send(result).is_err() || failed {
                        break;
                    }
                }
                let _ = session.close();
            })),
        )
        .map_err(|e| e.to_string())?;
    Ok(listener)
}
