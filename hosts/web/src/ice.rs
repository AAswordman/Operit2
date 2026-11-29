//! Browser WebRTC lives in the Host; shared Core holds no JS objects or platform branches.
#![allow(non_snake_case)]
use async_trait::async_trait;
use operit_host_api::{
    HostError, HostResult, HostRuntimeTaskSchedulerHost, IceHost, IceSession, TcpConnection,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex as StdMutex,
    },
};
use tokio::sync::{mpsc, oneshot, watch, Mutex, Notify};
use wasm_bindgen::{prelude::*, JsCast};

#[wasm_bindgen(js_namespace = ["globalThis", "__operitHost", "iceClient"])]
extern "C" {
    #[wasm_bindgen(catch)]
    fn startIce(
        id: u32,
        urls: js_sys::Array,
        offer: Option<String>,
        message: &js_sys::Function,
        state: &js_sys::Function,
        description: &js_sys::Function,
        writable: &js_sys::Function,
    ) -> Result<(), JsValue>;
    fn answerIce(id: u32, description: String) -> js_sys::Promise;
    #[wasm_bindgen(catch)]
    fn sendIce(id: u32, bytes: &[u8]) -> Result<bool, JsValue>;
    #[wasm_bindgen(catch)]
    fn bufferedIce(id: u32) -> Result<u32, JsValue>;
    #[wasm_bindgen(catch)]
    fn closeIce(id: u32) -> Result<(), JsValue>;
}

struct Callbacks {
    _message: Closure<dyn FnMut(js_sys::Uint8Array)>,
    _state: Closure<dyn FnMut(u8)>,
    _description: Closure<dyn FnMut(String)>,
    _writable: Closure<dyn FnMut()>,
}
thread_local! { static CALLBACKS: RefCell<BTreeMap<u32, Callbacks>> = RefCell::new(BTreeMap::new()); }
static NEXT: AtomicU32 = AtomicU32::new(1);

pub struct WebIceHost;
struct Session {
    id: u32,
    state: watch::Sender<u8>,
    incoming: Mutex<mpsc::Receiver<Vec<u8>>>,
    description: Mutex<Option<oneshot::Receiver<String>>>,
    drained: Arc<Notify>,
    writer: Mutex<()>,
}

impl Drop for Session {
    /// Disarms JS callbacks before releasing their Rust closures, including on cancellation.
    fn drop(&mut self) {
        dispose(self.id);
    }
}

/// Removes a browser session without retaining JS values across a Send future.
fn dispose(id: u32) {
    let _ = closeIce(id);
    CALLBACKS.with(|callbacks| {
        callbacks.borrow_mut().remove(&id);
    });
}

/// Schedules a JS promise locally and exposes only its Send-safe completion receiver.
fn remote(id: u32, description: String) -> oneshot::Receiver<HostResult<()>> {
    let (done, result) = oneshot::channel();
    wasm_bindgen_futures::spawn_local(async move {
        let result = wasm_bindgen_futures::JsFuture::from(answerIce(id, description))
            .await
            .map(|_| ())
            .map_err(|_| HostError::new("Invalid remote ICE description"));
        let _ = done.send(result);
    });
    result
}

#[async_trait]
impl IceHost for WebIceHost {
    /// Starts a browser-owned reliable channel and gathers LAN, IPv6 and STUN candidates.
    async fn createSession(
        &self,
        urls: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (state, _) = watch::channel(0);
        let (messages, incoming) = mpsc::channel(512);
        let (described, description) = oneshot::channel();
        let described = Arc::new(StdMutex::new(Some(described)));
        let drained = Arc::new(Notify::new());
        let session = Arc::new(Session {
            id,
            state: state.clone(),
            incoming: Mutex::new(incoming),
            description: Mutex::new(Some(description)),
            drained: drained.clone(),
            writer: Mutex::new(()),
        });
        let failed = state.clone();
        let message = Closure::wrap(Box::new(move |bytes: js_sys::Uint8Array| {
            if messages.try_send(bytes.to_vec()).is_err() {
                failed.send_replace(2);
                let _ = closeIce(id);
            }
        }) as Box<dyn FnMut(js_sys::Uint8Array)>);
        let lifecycle = Closure::wrap(Box::new(move |value: u8| {
            state.send_if_modified(|current| {
                if *current != 2 {
                    *current = value;
                    true
                } else {
                    false
                }
            });
        }) as Box<dyn FnMut(u8)>);
        let description = Closure::wrap(Box::new(move |value: String| {
            if let Some(sender) = described.lock().unwrap().take() {
                let _ = sender.send(value);
            }
        }) as Box<dyn FnMut(String)>);
        let writable = Closure::wrap(Box::new(move || {
            drained.notify_one();
        }) as Box<dyn FnMut()>);
        let servers = urls
            .into_iter()
            .map(JsValue::from)
            .collect::<js_sys::Array>();
        startIce(
            id,
            servers,
            offer,
            message.as_ref().unchecked_ref(),
            lifecycle.as_ref().unchecked_ref(),
            description.as_ref().unchecked_ref(),
            writable.as_ref().unchecked_ref(),
        )
        .map_err(|_| HostError::new("Browser ICE is unavailable"))?;
        CALLBACKS.with(|callbacks| {
            callbacks.borrow_mut().insert(
                id,
                Callbacks {
                    _message: message,
                    _state: lifecycle,
                    _description: description,
                    _writable: writable,
                },
            );
        });
        Ok(session)
    }
}

#[async_trait]
impl IceSession for Session {
    /// Receives the gathered description while JS remains confined to the browser Host.
    async fn localDescription(&self) -> HostResult<String> {
        let receiver = self
            .description
            .lock()
            .await
            .take()
            .ok_or_else(|| HostError::new("ICE description already consumed"))?;
        receiver
            .await
            .map_err(|_| HostError::new("ICE gathering cancelled"))
    }
    /// Applies an answer without placing a JS promise in a shared Send future.
    async fn setRemoteDescription(&self, description: String) -> HostResult<()> {
        remote(self.id, description)
            .await
            .map_err(|_| HostError::new("ICE answer cancelled"))?
    }
    /// Waits for readiness or a terminal failure event.
    async fn waitOpen(&self) -> HostResult<()> {
        let mut state = self.state.subscribe();
        loop {
            match *state.borrow_and_update() {
                1 => return Ok(()),
                2 => return Err(HostError::new("ICE channel closed")),
                _ => {}
            }
            state
                .changed()
                .await
                .map_err(|_| HostError::new("ICE state ended"))?;
        }
    }
}

#[async_trait]
impl TcpConnection for Session {
    /// Bounds browser SCTP buffering and splits bytes into interoperable 16 KiB chunks.
    async fn write(&self, bytes: &[u8]) -> HostResult<()> {
        let _writer = self.writer.lock().await;
        let scheduler = crate::WebHostRuntimeTaskSchedulerHost;
        for chunk in bytes.chunks(16384) {
            loop {
                if *self.state.borrow() != 1 {
                    return Err(HostError::new("ICE channel closed"));
                }
                let sent =
                    sendIce(self.id, chunk).map_err(|_| HostError::new("ICE write failed"))?;
                if sent {
                    break;
                }
                tokio::select! {
                    _ = self.drained.notified() => {},
                    result = scheduler.waitForHostRuntimeDelay(15000) => { result?; return Err(HostError::new("ICE output stalled")); },
                }
            }
        }
        Ok(())
    }
    /// Retains queued data across cancellation and wakes on close.
    async fn read(&self) -> HostResult<Option<Vec<u8>>> {
        let mut incoming = self.incoming.lock().await;
        let mut state = self.state.subscribe();
        loop {
            if let Ok(bytes) = incoming.try_recv() {
                return Ok(Some(bytes));
            }
            if *state.borrow_and_update() == 2 {
                return Ok(None);
            }
            tokio::select! { bytes = incoming.recv() => return Ok(bytes), _ = state.changed() => {} }
        }
    }
    /// Closes all browser resources and unblocks pending reads and writes.
    async fn close(&self) {
        let _writer = self.writer.lock().await;
        let scheduler = crate::WebHostRuntimeTaskSchedulerHost;
        let drain = async {
            while *self.state.borrow() == 1 && bufferedIce(self.id).unwrap_or(0) != 0 {
                self.drained.notified().await;
            }
        };
        tokio::select! { _ = drain => {}, _ = scheduler.waitForHostRuntimeDelay(2000) => {} }
        self.state.send_replace(2);
        self.drained.notify_waiters();
        dispose(self.id);
    }
}
