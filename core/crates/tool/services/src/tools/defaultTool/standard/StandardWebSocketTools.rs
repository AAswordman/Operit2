//! Engine-owned WebSocket sessions using the cross-platform networking Host.
#![allow(non_snake_case)]

use base64::{engine::general_purpose::STANDARD, Engine};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::Mutex as AsyncMutex;

use super::ToolArguments::{decodeArguments, RequestArguments};
use crate::tools::ToolInvocation::prepareInvocation;
use crate::tools::ToolResultDataClasses::ToolResultData;
use crate::ToolExecutionManager::{
    PreparedToolInvocation, SharedToolExecutor, ToolCall, ToolEffect, ToolInvocationContext,
};
use operit_host_api::{WebSocketHost, WebSocketRequestData};
use operit_plugin_sdk::js_sdk::network::{NetWebSocketEvent, NetWebSocketRequest};
use operit_plugin_sdk::js_sdk::results::WebSocketResultData;

const MAX_EVENTS: usize = 256;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_SOCKETS: usize = 16;

fn messageEvent(bytes: Vec<u8>, binary: bool) -> NetWebSocketEvent {
    if binary {
        return NetWebSocketEvent::Binary {
            base64: STANDARD.encode(bytes),
        };
    }
    match String::from_utf8(bytes) {
        Ok(text) => NetWebSocketEvent::Message { text },
        Err(error) => NetWebSocketEvent::Error {
            message: format!("WebSocket text is not UTF-8: {error}"),
        },
    }
}

/// Holds sockets for exactly one authenticated JavaScript engine.
#[derive(Clone, Default)]
pub(crate) struct WebSocketSession(Arc<AsyncMutex<BTreeMap<String, Socket>>>);

/// Owns one Host connection and the bounded events awaiting its consumer.
struct Socket {
    host: Arc<dyn WebSocketHost>,
    id: String,
    state: Arc<Mutex<SocketState>>,
}

/// Retains ordered events and a terminal result without dropping received messages silently.
#[derive(Default)]
struct SocketState {
    events: VecDeque<NetWebSocketEvent>,
    bytes: usize,
    terminal: bool,
    closed: bool,
}

impl SocketState {
    /// Enqueues one event or terminates an overfull receive queue explicitly.
    fn push(&mut self, event: NetWebSocketEvent) {
        if self.terminal {
            return;
        }
        let size = match &event {
            NetWebSocketEvent::Message { text } => text.len(),
            NetWebSocketEvent::Binary { base64 } => base64.len(),
            _ => 0,
        };
        if self.events.len() >= MAX_EVENTS || self.bytes + size > MAX_BYTES {
            self.events.push_back(NetWebSocketEvent::Error {
                message: "WebSocket receive queue capacity exceeded".into(),
            });
            self.terminal = true;
            return;
        }
        self.terminal = matches!(
            event,
            NetWebSocketEvent::Closed | NetWebSocketEvent::Error { .. }
        );
        self.bytes += size;
        self.events.push_back(event);
    }
}

impl Drop for Socket {
    /// Releases the Host connection when its engine or explicit handle is disposed.
    fn drop(&mut self) {
        let closed = self.state.lock().expect("WebSocket state poisoned").closed;
        if !closed {
            if let Err(error) = self.host.closeWebSocket(&self.id) {
                operit_util::AppLogger::AppLogger::e("WebSocket", &error.to_string());
            }
        }
    }
}

/// Runs typed WebSocket requests through ordinary tool admission and the captured engine owner.
pub(crate) struct WebSocketToolExecutor;

impl SharedToolExecutor for WebSocketToolExecutor {
    /// Validates the exact SDK request before admitting the networking operation.
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        checkAccess: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        let args: RequestArguments<NetWebSocketRequest> = decodeArguments(request)?;
        Ok(prepareInvocation(
            request,
            checkAccess,
            ToolEffect::WRITE,
            async move {
                context.requirePluginOwner()?;
                let result = context
                    .host()
                    .webSocketSession
                    .request(args.request, &context.host().getContext()).await?;
                Ok(ToolResultData::WebSocketResultData(result))
            },
        ))
    }
}

impl WebSocketSession {
    /// Serializes engine-owned socket operations without blocking tasks waiting for the registry.
    async fn request(
        &self,
        request: NetWebSocketRequest,
        context: &operit_host_api::HostManager::HostManager,
    ) -> Result<WebSocketResultData, String> {
        let mut sockets = self.0.lock().await;
        let binary = matches!(&request, NetWebSocketRequest::OpenBinary { .. });
        let sendBinary = matches!(&request, NetWebSocketRequest::SendBinary { .. });
        match request {
            NetWebSocketRequest::Open {
                url,
                connect_timeout_seconds,
            }
            | NetWebSocketRequest::OpenBinary {
                url,
                connect_timeout_seconds,
            } => {
                let parsed = url::Url::parse(&url).map_err(|error| error.to_string())?;
                if !matches!(parsed.scheme(), "ws" | "wss") || parsed.host_str().is_none() {
                    return Err("WebSocket URL must use ws or wss and contain a host".into());
                }
                if connect_timeout_seconds == 0 || connect_timeout_seconds > 120 {
                    return Err(
                        "WebSocket connect timeout must be between 1 and 120 seconds".into(),
                    );
                }
                if sockets.len() >= MAX_SOCKETS {
                    return Err("WebSocket engine connection limit exceeded".into());
                }
                let host = context.webSocketHost.clone()
                    .ok_or("WebSocketHost is not registered")?;
                let id = uuid::Uuid::new_v4().to_string();
                let state = Arc::new(Mutex::new(SocketState::default()));
                let opened = state.clone();
                let messages = state.clone();
                let closed = state.clone();
                let messageHost = Arc::downgrade(&host);
                let messageId = id.clone();
                host.openWebSocket(
                    id.clone(),
                    WebSocketRequestData {
                        url,
                        headers: Vec::new(),
                        connectTimeoutSeconds: connect_timeout_seconds,
                        ignoreSsl: false,
                    },
                    Arc::new(move || {
                        opened
                            .lock()
                            .expect("WebSocket state poisoned")
                            .push(NetWebSocketEvent::Opened);
                    }),
                    Arc::new(move |bytes| {
                        let event = messageEvent(bytes, binary);
                        let mustClose = {
                            let mut state = messages.lock().expect("WebSocket state poisoned");
                            state.push(event);
                            state.terminal
                        };
                        if mustClose {
                            if let Some(host) = messageHost.upgrade() {
                                if let Err(error) = host.closeWebSocket(&messageId) {
                                    operit_util::AppLogger::AppLogger::e(
                                        "WebSocket",
                                        &error.to_string(),
                                    );
                                }
                            }
                        }
                    }),
                    Arc::new(move |result| {
                        let event = match result {
                            Ok(()) => NetWebSocketEvent::Closed,
                            Err(message) => NetWebSocketEvent::Error { message },
                        };
                        let mut state = closed.lock().expect("WebSocket state poisoned");
                        state.closed = true;
                        state.push(event);
                    }),
                )
                .map_err(|error| error.to_string())?;
                sockets.insert(
                    id.clone(),
                    Socket {
                        host,
                        id: id.clone(),
                        state,
                    },
                );
                Ok(WebSocketResultData::Open { handle: id })
            }
            NetWebSocketRequest::Read { handle } => {
                let socket = sockets
                    .get(&handle)
                    .ok_or("Unknown WebSocket handle for this engine")?;
                let mut state = socket.state.lock().map_err(|error| error.to_string())?;
                let events = state.events.drain(..).collect();
                state.bytes = 0;
                Ok(WebSocketResultData::Read { events })
            }
            NetWebSocketRequest::Send { handle, text }
            | NetWebSocketRequest::SendBinary { handle, base64: text } => {
                if text.len() > MAX_BYTES {
                    return Err(if sendBinary { "WebSocket binary payload exceeds the encoded size limit" }
                        else { "WebSocket message exceeds 4 MiB" }.into());
                }
                let bytes = if sendBinary {
                    Some(STANDARD.decode(&text).map_err(|_| "Invalid WebSocket base64")?)
                } else { None };
                let socket = sockets
                    .get(&handle)
                    .ok_or("Unknown WebSocket handle for this engine")?;
                if socket
                    .state
                    .lock()
                    .map_err(|error| error.to_string())?
                    .terminal
                {
                    return Err("WebSocket is closed".into());
                }
                match bytes {
                    Some(bytes) => socket.host.sendWebSocketMessage(&socket.id, bytes),
                    None => socket.host.sendWebSocketText(&socket.id, text),
                }.map_err(|error| error.to_string())?;
                Ok(WebSocketResultData::Send)
            }
            NetWebSocketRequest::Close { handle } => {
                let socket = sockets
                    .get(&handle)
                    .ok_or("Unknown WebSocket handle for this engine")?;
                let closed = socket
                    .state
                    .lock()
                    .map_err(|error| error.to_string())?
                    .closed;
                if !closed {
                    socket
                        .host
                        .closeWebSocket(&socket.id)
                        .map_err(|error| error.to_string())?;
                    socket
                        .state
                        .lock()
                        .map_err(|error| error.to_string())?
                        .closed = true;
                }
                sockets.remove(&handle);
                Ok(WebSocketResultData::Close)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Contended socket requests yield, and cancelling a waiter leaves later requests usable.
    #[tokio::test]
    async fn session_contention_and_cancellation_do_not_block_requests() {
        let session = WebSocketSession::default();
        let context = operit_host_api::HostManager::HostManager::new();
        let guard = session.0.lock().await;
        let mut request = Box::pin(session.request(NetWebSocketRequest::Read { handle: "missing".into() }, &context));
        assert!(futures_util::poll!(&mut request).is_pending());
        drop(request);
        drop(guard);
        assert!(session.request(NetWebSocketRequest::Read { handle: "missing".into() }, &context).await.is_err());
    }

    #[test]
    fn text_sockets_keep_the_original_message_contract() {
        let event = messageEvent("文本".as_bytes().to_vec(), false);
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            json!({"type":"message","text":"文本"})
        );
        assert!(matches!(
            messageEvent(vec![255], false),
            NetWebSocketEvent::Error { .. }
        ));
    }

    #[test]
    fn binary_sockets_expose_lossless_frames_and_share_receive_limits() {
        let input = vec![0, 128, 255];
        let request = serde_json::from_value::<NetWebSocketRequest>(
            json!({"op":"send_binary","handle":"h","base64":"AID/"}),
        )
        .unwrap();
        let NetWebSocketRequest::SendBinary { base64, .. } = request else {
            panic!("expected a binary write")
        };
        assert_eq!(STANDARD.decode(base64).unwrap(), input);
        assert_eq!(
            serde_json::to_value(messageEvent(input, true)).unwrap(),
            json!({"type":"binary","base64":"AID/"})
        );
        let mut state = SocketState::default();
        state.push(messageEvent(vec![0; MAX_BYTES], true));
        assert!(state.terminal);
        assert!(matches!(
            state.events.front(),
            Some(NetWebSocketEvent::Error { .. })
        ));
    }
}
