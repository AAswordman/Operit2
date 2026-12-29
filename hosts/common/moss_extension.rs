//! One-time loopback connection for the Chrome tab selected by the user.
use operit_host_api::{HostError, HostResult};
use serde_json::{json, Map, Value};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket, protocol::WebSocketConfig, handshake::server::{Request, Response}};
use uuid::Uuid;

const ORIGIN: &str = "chrome-extension://ajelpdgfflpbdelhcaijbdbilmiffkmi";
const MAX_REPLY: usize = 1_500_000;

struct Selection {
    id: String,
    title: String,
    socket: WebSocket<TcpStream>,
}

#[derive(Default)]
struct State {
    generation: u64,
    current: Option<Selection>,
    automatic: Option<WebSocket<TcpStream>>,
    automatic_generation: u64,
    tabs: Map<String, Value>,
}

#[derive(Clone, Default)]
pub(super) struct Bridge(Arc<Mutex<State>>);

fn receive(socket: &mut WebSocket<TcpStream>) -> HostResult<Value> {
    loop {
        match socket.read().map_err(|e| HostError::new(e.to_string()))? {
            Message::Text(text) => return serde_json::from_str(&text).map_err(|e| HostError::new(e.to_string())),
            Message::Ping(_) | Message::Pong(_) => {},
            _ => return Err(HostError::new("Chrome disconnected")),
        }
    }
}

fn send(socket: &mut WebSocket<TcpStream>, value: Value) -> HostResult<()> {
    socket.send(Message::Text(value.to_string())).map_err(|e| HostError::new(e.to_string()))
}

fn accepts_extension(request: &Request) -> bool {
    request.uri().path_and_query().map(|p| p.as_str()) == Some("/moss")
        && request.headers().get("origin").and_then(|h| h.to_str().ok()) == Some(ORIGIN)
}

#[cfg(test)]
#[test]
fn pairing_accepts_only_the_packaged_side_panel_and_exact_route() {
    let request = |origin: &str, uri: &str| tungstenite::http::Request::builder()
        .uri(uri).header("origin", origin).body(()).unwrap();
    assert!(accepts_extension(&request(ORIGIN, "/moss")));
    assert!(!accepts_extension(&request(ORIGIN, "/moss?token=public")));
    assert!(!accepts_extension(&request("https://example.org", "/moss")));
    assert!(!accepts_extension(&request("chrome-extension://other", "/moss")));
}

fn connect(stream: TcpStream, token: &str) -> Option<(WebSocket<TcpStream>, String)> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(3))).ok()?;
    let limits = WebSocketConfig {
        max_message_size: Some(MAX_REPLY), max_frame_size: Some(MAX_REPLY),
        ..Default::default()
    };
    let mut socket = tungstenite::accept_hdr_with_config(stream, |req: &Request, reply: Response| {
        if accepts_extension(req) {
            Ok(reply)
        } else {
            let mut denied = tungstenite::http::Response::new(None);
            *denied.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
            Err(denied)
        }
    }, Some(limits)).ok()?;
    let hello = receive(&mut socket).ok()?;
    if hello["token"].as_str() != Some(token) { return None; }
    let title = hello["title"].as_str()?.chars().take(100).collect();
    socket.get_mut().set_read_timeout(Some(Duration::from_secs(12))).ok()?;
    Some((socket, title))
}

impl Bridge {
    pub(super) fn begin(&self) -> HostResult<String> {
        self.begin_mode(false)
    }

    pub(super) fn begin_automatic(&self) -> HostResult<String> {
        self.begin_mode(true)
    }

    fn begin_mode(&self, automatic: bool) -> HostResult<String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| HostError::new(e.to_string()))?;
        listener.set_nonblocking(true).map_err(|e| HostError::new(e.to_string()))?;
        let port = listener.local_addr().map_err(|e| HostError::new(e.to_string()))?.port();
        let token = Uuid::new_v4().simple().to_string();
        let ticket = format!("{port}-{token}");
        let mut state = self.0.try_lock().map_err(|_| HostError::new("Chrome bridge busy"))?;
        let generation = if automatic {
            state.automatic_generation += 1;
            state.automatic = None;
            state.tabs.clear();
            state.automatic_generation
        } else {
            state.generation += 1;
            state.current = None;
            state.generation
        };
        let matches_generation = move |state: &State| generation == if automatic {
            state.automatic_generation
        } else { state.generation };
        drop(state);
        let weak = Arc::downgrade(&self.0);
        std::thread::Builder::new().name("moss-chrome-connect".into()).spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(12);
            while Instant::now() < deadline {
                let Some(owner) = weak.upgrade() else { break };
                if owner.lock().map_or(true, |s| !matches_generation(&s)) { break; }
                match listener.accept() {
                    Ok((stream, _)) => {
                        let Some((mut socket, title)) = connect(stream, &token) else { continue };
                        let Ok(mut state) = owner.lock() else { break };
                        if !matches_generation(&state) || Instant::now() >= deadline { break; }
                        if automatic {
                            if send(&mut socket, json!({"connected":true,"mode":"automatic"})).is_err() { continue; }
                            state.automatic = Some(socket);
                            break;
                        }
                        let id = format!("shared-{}", Uuid::new_v4().simple());
                        if send(&mut socket, json!({"connected":true,"windowId":id})).is_err() { continue; }
                        state.current = Some(Selection { id, title, socket });
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock =>
                        std::thread::sleep(Duration::from_millis(100)),
                    Err(_) => break,
                }
            }
        }).map_err(|e| HostError::new(e.to_string()))?;
        Ok(ticket)
    }

    pub(super) fn current(&self) -> Option<Value> {
        let mut state = self.0.lock().ok()?;
        let tab = state.current.as_mut()?;
        let mut byte = [0u8; 1];
        let stream = tab.socket.get_ref();
        stream.set_nonblocking(true).ok()?;
        let idle = matches!(stream.peek(&mut byte), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock);
        stream.set_nonblocking(false).ok()?;
        if !idle {
            state.current = None;
            return None;
        }
        Some(json!({"windowId":tab.id,"title":tab.title,"shared":true,"active":true}))
    }

    pub(super) fn automatic_list(&self) -> HostResult<Vec<Value>> {
        let mut state = self.0.lock().map_err(|_| HostError::new("Chrome bridge unavailable"))?;
        if state.automatic.is_none() { return Ok(Vec::new()); }
        let reply = automatic_request(&mut state, json!({"kind":"list"}))?;
        let tabs = reply["tabs"].as_array().ok_or_else(|| HostError::new("Invalid Chrome extension tab list"))?;
        let mut live = Map::new();
        for tab in tabs {
            if let Some(id) = tab["windowId"].as_str().filter(|id| state.tabs.contains_key(*id)) {
                live.insert(id.to_owned(), tab.clone());
            }
        }
        let result = live.values().cloned().collect();
        state.tabs = live;
        Ok(result)
    }

    pub(super) fn open_automatic(&self, params: &Map<String, Value>) -> HostResult<String> {
        let mut state = self.0.lock().map_err(|_| HostError::new("Chrome bridge unavailable"))?;
        let id = format!("extension-{}", Uuid::new_v4().simple());
        let reply = automatic_request(&mut state, json!({"kind":"open", "windowId":id, "command":params}))?;
        if reply["windowId"] != id { return Err(HostError::new("Chrome extension returned the wrong tab ID")); }
        state.tabs.insert(id, Value::Null);
        Ok(reply.to_string())
    }

    pub(super) fn call_automatic(&self, id: &str, params: &Map<String, Value>) -> HostResult<String> {
        let mut state = if params.get("kind").and_then(Value::as_str) == Some("preview") {
            self.0.try_lock().map_err(|_| HostError::new("MOSS_BROWSER_PREVIEW_BUSY"))?
        } else {
            self.0.lock().map_err(|_| HostError::new("Chrome bridge unavailable"))?
        };
        if !state.tabs.contains_key(id) { return Err(automatic_tab_closed()); }
        let reply = automatic_request(&mut state, json!({"kind":"call", "windowId":id, "command":params}));
        if reply.as_ref().is_err_and(|error| error.message.starts_with("MOSS_BROWSER_TAB_CLOSED")) {
            state.tabs.remove(id);
        }
        let reply = reply?;
        if reply["windowId"] != id { return Err(HostError::new("Chrome extension returned the wrong tab ID")); }
        Ok(reply.to_string())
    }

    pub(super) fn call(&self, id: &str, params: &Map<String, Value>) -> HostResult<String> {
        let mut state = if params.get("kind").and_then(Value::as_str) == Some("preview") {
            self.0.try_lock().map_err(|error| match error {
                std::sync::TryLockError::WouldBlock => HostError::new("MOSS_BROWSER_PREVIEW_BUSY"),
                std::sync::TryLockError::Poisoned(_) => HostError::new("Chrome bridge unavailable"),
            })?
        } else {
            self.0.lock().map_err(|_| HostError::new("Chrome bridge unavailable"))?
        };
        let tab = state.current.as_mut().filter(|tab| tab.id == id)
            .ok_or_else(|| HostError {
                kind: operit_host_api::HostErrorKind::NotFound,
                message: "Chrome sharing ended. Select the tab again.".into(),
            })?;
        let request_id = Uuid::new_v4().simple().to_string();
        let message = json!({"id":request_id,"command":params});
        let result = send(&mut tab.socket, message).and_then(|_| receive(&mut tab.socket));
        let mut reply = match result {
            Ok(reply) if reply["id"] == request_id => reply,
            _ => {
                state.current = None;
                return Err(HostError::new("Chrome disconnected. Verify the tab before retrying."));
            }
        };
        if let Some(error) = reply["error"].as_str() {
            return Err(HostError::new(error.chars().take(240).collect::<String>()));
        }
        tab.title = reply["title"].as_str().unwrap_or_default().chars().take(100).collect();
        reply["windowId"] = json!(tab.id);
        Ok(reply.to_string())
    }
}

fn automatic_tab_closed() -> HostError {
    HostError { kind: operit_host_api::HostErrorKind::NotFound,
        message: "MOSS_BROWSER_TAB_CLOSED: Chrome 标签页已结束调试。".into() }
}

fn automatic_request(state: &mut State, command: Value) -> HostResult<Value> {
    let socket = state.automatic.as_mut().ok_or_else(|| HostError::new(
        "请在 Chrome 的 Operit2 侧栏启用「接管 MOSS 新建标签页」。"))?;
    let id = Uuid::new_v4().simple().to_string();
    let result = send(socket, json!({"id":id,"command":command})).and_then(|_| receive(socket));
    match result {
        Ok(reply) if reply["id"] == id => {
            if let Some(error) = reply["error"].as_str() {
                return Err(HostError::new(error.chars().take(240).collect::<String>()));
            }
            Ok(reply)
        }
        _ => {
            state.automatic = None;
            state.tabs.clear();
            Err(HostError::new("Chrome 扩展连接已断开，请确认扩展已授权并连接桌面端。"))
        }
    }
}
