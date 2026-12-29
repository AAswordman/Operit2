use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use arc_swap::{ArcSwap, ArcSwapOption};

use operit_host_api::{
    HostRuntimeTaskSchedulerHost, HttpHost, HttpRequestData, HttpResponseData, ManagedRuntimeHost,
    ManagedRuntimeProcess, ManagedRuntimeProgram, RuntimeProcessRequest,
};
use serde_json::{json, Value};
use url::Url;

use operit_host_api::HostManager::HostManager;
use crate::tools::mcp_runtime::MCPLocalServer::RemoteTransport;

#[path = "MCPStreamableHttp.rs"]
mod streamable_http;

#[path = "MCPInputs.rs"]
mod inputs;
pub use inputs::McpInputHandler;

const REQUEST_TIMEOUT_MS: u64 = 180_000;
const SPAWN_TIMEOUT_MS: u64 = 180_000;
const REMOTE_RESULT_TIMEOUT_MS: u64 = 60_000;
const REMOTE_CONNECT_TIMEOUT_SECONDS: u64 = 15;
const STATELESS_VERSION: &str = "2026-07-28";
const STDIO_DISCOVERY_TIMEOUT_MS: u64 = 3_000;
const LATEST_REMOTE_PROTOCOL_VERSION: &str = "2025-11-25";
const SUPPORTED_REMOTE_PROTOCOL_VERSIONS: &[&str] = &[
    LATEST_REMOTE_PROTOCOL_VERSION,
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
/// Size cap for one service's in-memory diagnostics log.
const MAX_SERVICE_LOG_BYTES: usize = 256 * 1024;
/// Newest bytes kept after one service log eviction pass.
const KEEP_SERVICE_LOG_BYTES: usize = 128 * 1024;

/// Shares one deadline across process launch and every initialization request.
#[derive(Clone)]
struct StartupDeadline {
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    expiresAt: u64,
}

impl StartupDeadline {
    /// Binds every phase to the owning runtime's clock, never to a target/global clock.
    fn new(
        scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
        timeoutMs: u64,
    ) -> Result<Self, String> {
        let now = scheduler
            .monotonicTimeMillis()
            .map_err(|error| error.to_string())?;
        let expiresAt = now
            .checked_add(timeoutMs)
            .ok_or_else(|| "MCP deadline exceeds the Host clock range".to_string())?;
        Ok(Self {
            scheduler,
            expiresAt,
        })
    }

    fn remainingMs(&self) -> Result<u64, String> {
        self.remainingAt(
            self.scheduler
                .monotonicTimeMillis()
                .map_err(|error| error.to_string())?,
        )
    }

    fn remainingAt(&self, now: u64) -> Result<u64, String> {
        self.expiresAt
            .checked_sub(now)
            .filter(|remaining| *remaining > 0)
            .ok_or_else(|| "MCP deadline exceeded".to_string())
    }
}

#[derive(Clone)]
pub struct MCPBridge { state: Arc<ArcSwap<MCPBridgeState>> }

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ServiceInfo {
    pub name: String,
    pub active: bool,
    pub ready: bool,
    pub lastError: Option<String>,
    pub toolCount: usize,
    pub toolNames: Vec<String>,
}

impl ServiceInfo {
    /// Projects current runtime state identically for CLI and Flutter catalog consumers.
    pub fn runtimeState(&self) -> String {
        if self.ready { "running".into() }
        else if let Some(error) = &self.lastError { format!("error:{error}") }
        else if self.active { "starting".into() }
        else { "stopped".into() }
    }
}

#[derive(Clone, Debug)]
struct RegisteredService {
    name: String,
    serviceType: String,
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
    endpoint: Option<String>,
    remoteTransport: Option<RemoteTransport>,
    bearerToken: Option<String>,
    headers: BTreeMap<String, String>,
    description: String,
    env: BTreeMap<String, String>,
    startupGate: Arc<tokio::sync::Mutex<()>>,
}

struct ActiveService {
    stateless: bool,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    process: Option<Box<dyn ManagedRuntimeProcess>>,
    remote: Option<RemoteMcpSession>,
    requestId: u64,
    tools: Vec<Value>,
    ready: bool,
    logs: String,
}

struct RemoteMcpSession {
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    httpHost: Arc<dyn HttpHost>,
    endpoint: String,
    transport: RemoteTransport,
    headers: BTreeMap<String, String>,
    sessionId: Option<String>,
    protocolVersion: Option<String>,
    toolHeaders: BTreeMap<String, streamable_http::ToolHeaders>,
    sseEndpoint: Option<String>,
    sseReader: Option<RemoteSseReader>,
    pendingServerEvents: Option<Result<streamable_http::ResponseStream, String>>,
}

struct RemoteSseFrame {
    name: String,
    data: String,
    id: Option<String>,
}

enum RemoteSseEvent {
    Frame(RemoteSseFrame),
    Closed(String),
}

enum RemoteSseResult {
    Response(Value),
    Closed(String),
}

/// Bridges the host's live byte callbacks to the incremental SSE parser.
/// Incremental SSE framing independent of targets and native blocking I/O.
struct RemoteSseReader {
    stream: streamable_http::ResponseStream,
    buffer: Vec<u8>,
    eventName: String,
    eventData: String,
    eventId: Option<String>,
    lastEventId: Option<String>,
    skipLf: bool,
    frames: std::collections::VecDeque<RemoteSseFrame>,
}

impl RemoteSseReader {
    /// Creates an event reader for an opened HTTP stream.
    fn new(stream: streamable_http::ResponseStream) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
            eventName: String::new(),
            eventData: String::new(),
            eventId: None,
            lastEventId: None,
            skipLf: false,
            frames: std::collections::VecDeque::new(),
        }
    }

    /// Parses complete SSE frames, including MCP priming frames with an ID and no data.
    fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        let bytes = if self.skipLf && !bytes.is_empty() {
            self.skipLf = false;
            bytes.strip_prefix(b"\n").unwrap_or(bytes)
        } else {
            bytes
        };
        if self
            .buffer
            .len()
            .saturating_add(self.eventData.len())
            .saturating_add(bytes.len())
            > 16 * 1024 * 1024
        {
            return Err("Remote MCP SSE event exceeds 16 MiB limit".to_string());
        }
        self.buffer.extend_from_slice(bytes);
        let mut consumed = 0;
        while let Some(offset) = self.buffer[consumed..]
            .iter()
            .position(|b| *b == b'\n' || *b == b'\r')
        {
            let end = consumed + offset;
            let line = std::str::from_utf8(&self.buffer[consumed..end])
                .map_err(|e| e.to_string())?
                .to_string();
            consumed = end + 1;
            if self.buffer[end] == b'\r' {
                if self.buffer.get(consumed) == Some(&b'\n') {
                    consumed += 1;
                } else if consumed == self.buffer.len() {
                    self.skipLf = true;
                }
            }
            if line.is_empty() {
                let data = std::mem::take(&mut self.eventData);
                let name = std::mem::take(&mut self.eventName);
                let id = self.eventId.take();
                if !data.is_empty() || id.is_some() {
                    self.frames.push_back(RemoteSseFrame { name, data, id });
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                if !self.eventData.is_empty() {
                    self.eventData.push('\n');
                }
                self.eventData
                    .push_str(data.strip_prefix(' ').unwrap_or(data));
            } else if let Some(name) = line.strip_prefix("event:") {
                self.eventName = name.strip_prefix(' ').unwrap_or(name).to_string();
            } else if let Some(id) = line.strip_prefix("id:") {
                let id = id.strip_prefix(' ').unwrap_or(id);
                if !id.contains('\0') {
                    self.eventId = Some(id.to_string());
                }
            }
        }
        self.buffer.drain(..consumed);
        Ok(())
    }

    /// Returns the next frame or terminal transport event within the caller's deadline.
    async fn next(&mut self, deadline: &StartupDeadline) -> Result<RemoteSseEvent, String> {
        loop {
            deadline.remainingMs()?;
            if let Some(frame) = self.frames.pop_front() {
                if let Some(id) = &frame.id {
                    self.lastEventId = (!id.is_empty()).then(|| id.clone());
                }
                return Ok(RemoteSseEvent::Frame(frame));
            }
            match self.stream.next(deadline).await? {
                streamable_http::ResponseEvent::Bytes(bytes) => self.push(&bytes)?,
                streamable_http::ResponseEvent::Closed(result) => {
                    return Ok(RemoteSseEvent::Closed(result
                        .err()
                        .unwrap_or_else(|| "Remote MCP SSE stream closed".into())));
                }
                streamable_http::ResponseEvent::Head(_) => {
                    return Err("Remote MCP SSE sent duplicate response headers".into())
                }
            }
        }
    }
}

impl Drop for ActiveService {
    fn drop(&mut self) {
        if let Some(process) = &self.process {
            let _ = process.kill();
        }
    }
}

#[derive(Clone, Default)]
struct ServiceSnapshot {
    ready: bool,
    tools: Vec<Value>,
    logs: String,
}

/// Identifies the exact service used to authorize an in-flight tool call without
/// extending its lifetime or exposing any server configuration.
pub struct ToolSession(std::sync::Weak<ActiveServiceHandle>);

/// One async lock per service; registry and metadata locks are never held across I/O.
struct ActiveServiceHandle {
    service: tokio::sync::Mutex<ActiveService>,
    snapshot: ArcSwap<ServiceSnapshot>,
    cancellation: tokio::sync::watch::Sender<bool>,
}

impl ActiveServiceHandle {
    fn new(service: ActiveService) -> Self {
        let (cancellation, _) = tokio::sync::watch::channel(false);
        let snapshot = ServiceSnapshot {
            ready: service.ready,
            tools: service.tools.clone(),
            logs: service.logs.clone(),
        };
        Self {
            service: tokio::sync::Mutex::new(service),
            snapshot: ArcSwap::from_pointee(snapshot),
            cancellation,
        }
    }
    fn snapshot(&self) -> ServiceSnapshot {
        (**self.snapshot.load()).clone()
    }
    /// A stdio server can exit between two explicit calls. Do not reuse a stale
    /// ready bit or wait behind an in-flight request just to inspect its status.
    fn current_snapshot(&self) -> ServiceSnapshot {
        if let Ok(mut service) = self.service.try_lock() {
            if service.ready && service.process.as_ref().is_some_and(|process| {
                !matches!(process.isRunning(), Ok(true))
            }) {
                service.ready = false;
                self.publish(&service);
            }
        }
        self.snapshot()
    }

    fn publish(&self, active: &ActiveService) {
        self.snapshot.store(Arc::new(ServiceSnapshot {
            ready: active.ready,
            tools: active.tools.clone(),
            logs: active.logs.clone(),
        }));
    }
    fn cancel(&self) {
        self.cancellation.send_replace(true);
    }
}

/// A cancelled/dropped startup must not leave an initializing service or process registered.
struct StartupLease {
    state: Arc<ArcSwap<MCPBridgeState>>,
    name: String,
    handle: Arc<ActiveServiceHandle>,
    committed: bool,
}
impl Drop for StartupLease {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        self.handle.cancel();
        self.state.rcu(|current| {
            if !current.active.get(&self.name).is_some_and(|handle| Arc::ptr_eq(handle, &self.handle)) {
                return current.clone();
            }
            let mut state = (**current).clone();
            state.active.remove(&self.name);
            Arc::new(state)
        });
    }
}

#[derive(Clone, Default)]
struct MCPBridgeState {
    services: BTreeMap<String, RegisteredService>,
    active: BTreeMap<String, Arc<ActiveServiceHandle>>,
    cachedTools: BTreeMap<String, Vec<Value>>,
    errors: BTreeMap<String, String>,
}

type RuntimeBridges = Vec<(std::sync::Weak<dyn operit_host_api::RuntimeStorageHost>, Arc<ArcSwap<MCPBridgeState>>)>;
static STATES: ArcSwapOption<RuntimeBridges> = ArcSwapOption::const_empty();

impl MCPBridge {
    /// Shares protocol sessions only between callers with the same explicit storage owner.
    #[allow(non_snake_case)]
    pub fn getInstance(context: &HostManager) -> Self {
        let owner = Arc::downgrade(context.runtimeStorageHost.as_ref().expect("MCP bridge requires runtime storage"));
        let find = |states: &RuntimeBridges| states.iter()
            .find(|(key, _)| std::sync::Weak::ptr_eq(key, &owner)).map(|(_, state)| state.clone());
        if let Some(state) = STATES.load().as_deref().and_then(&find) {
            return Self { state };
        }
        let state = Arc::new(ArcSwap::default());
        let previous = STATES.rcu(|current| {
            if current.as_deref().and_then(&find).is_some() { return current.clone(); }
            let mut states = current.as_deref().cloned().unwrap_or_default();
            states.push((owner.clone(), state.clone()));
            Some(Arc::new(states))
        });
        Self { state: previous.as_deref().and_then(find).unwrap_or(state) }
    }

    /// Registers a local MCP service process with command, arguments, environment, and working directory.
    #[allow(non_snake_case)]
    pub fn registerMcpService(
        &self,
        name: String,
        command: String,
        args: Vec<String>,
        description: Option<String>,
        env: BTreeMap<String, String>,
        cwd: Option<String>,
    ) -> Value {
        if name.trim().is_empty() || command.trim().is_empty() {
            return errorResponse("register", -32602, "Invalid local MCP service registration");
        }
        let registered = RegisteredService {
                name: name.clone(),
                startupGate: Arc::new(tokio::sync::Mutex::new(())),
                serviceType: "local".to_string(),
                command,
                args,
                cwd,
                endpoint: None,
                remoteTransport: None,
                bearerToken: None,
                headers: BTreeMap::new(),
                description: description.unwrap_or_else(|| format!("MCP Service: {name}")),
                env,
            };
        let previous = self.update(|state| {
            state.errors.remove(&name);
            if let Some(current) = state.services.get_mut(&name) {
                if current.serviceType == "local" && current.command == registered.command
                && current.args == registered.args && current.env == registered.env && current.cwd == registered.cwd
            {
                    current.description = registered.description.clone();
                    return None;
                }
            }
            state.services.insert(name.clone(), registered.clone());
            state.active.remove(&name)
        });
        if let Some(previous) = previous { previous.cancel(); }
        successResponse("register", json!({ "name": name }))
    }

    /// Registers remote configuration without cancelling an identical session or startup.
    #[allow(non_snake_case)]
    pub fn registerRemoteMcpService(
        &self,
        name: String,
        endpoint: String,
        connectionType: Option<String>,
        description: Option<String>,
        bearerToken: Option<String>,
        headers: BTreeMap<String, String>,
    ) -> Value {
        if name.trim().is_empty() || endpoint.trim().is_empty() {
            return errorResponse(
                "register",
                -32602,
                "Invalid remote MCP service registration",
            );
        }
        let transport = match RemoteTransport::parse(connectionType.as_deref()) {
            Ok(transport) => transport,
            Err(error) => {
                self.recordError(&name, error.clone());
                return errorResponse("register", -32602, &error);
            }
        };
        let registered = RegisteredService {
                name: name.clone(),
                startupGate: Arc::new(tokio::sync::Mutex::new(())),
                serviceType: "remote".to_string(),
                command: String::new(),
                args: Vec::new(),
                cwd: None,
                endpoint: Some(endpoint),
                remoteTransport: Some(transport),
                bearerToken,
                headers,
                description: description.unwrap_or_else(|| format!("Remote MCP Service: {name}")),
                env: BTreeMap::new(),
            };
        let previous = self.update(|state| {
            state.errors.remove(&name);
            if let Some(current) = state.services.get_mut(&name) {
                if current.serviceType == "remote"
                && current.endpoint == registered.endpoint
                && current.remoteTransport == Some(transport)
                && current.bearerToken == registered.bearerToken
                && current.headers == registered.headers
            {
                    current.description = registered.description.clone();
                    return None;
                }
            }
            state.services.insert(name.clone(), registered.clone());
            state.active.remove(&name)
        });
        if let Some(previous) = previous { previous.cancel(); }
        successResponse("register", json!({ "name": name }))
    }

    /// Unregisters an MCP service and stops its active process or session.
    #[allow(non_snake_case)]
    pub fn unregisterMcpService(&self, name: &str) -> Value {
        let active = self.update(|state| {
            state.services.remove(name);
            state.cachedTools.remove(name);
            state.errors.remove(name);
            state.active.remove(name)
        });
        if let Some(active) = active { active.cancel(); }
        successResponse("unregister", json!({ "name": name }))
    }

    /// Lists registered MCP services with active state and discovered tools.
    #[allow(non_snake_case)]
    pub fn listMcpServices(&self, serviceName: Option<&str>) -> Value {
        let state = self.state.load();
        let mut services = Vec::new();
        for (name, registered) in &state.services {
            if serviceName.map(|target| target != name).unwrap_or(false) {
                continue;
            }
            let active = state.active.get(name);
            let cachedTools = state.cachedTools.get(name);
            let tools = active
                .map(|service| service.snapshot().tools)
                .or_else(|| cachedTools.cloned())
                .unwrap_or_default();
            services.push(json!({
                "name": name,
                "active": active.is_some(),
                "ready": active.map(|service| service.snapshot().ready).unwrap_or(false),
                "toolCount": tools.len(),
                "tools": tools,
                "description": registered.description,
                "type": registered.serviceType,
            }));
        }
        successResponse("list", json!({ "services": services }))
    }

    /// Returns compact runtime information for one MCP service.
    #[allow(non_snake_case)]
    pub fn getServiceInfo(&self, serviceName: &str) -> Option<ServiceInfo> {
        let (active, last_error) = {
            let state = self.state.load();
            if !state.services.contains_key(serviceName) && !state.errors.contains_key(serviceName) {
                return None;
            }
            (state.active.get(serviceName).cloned(), state.errors.get(serviceName).cloned())
        };
        let snapshot = active.as_ref().map(|service| service.current_snapshot()).unwrap_or_default();
        let tools = &snapshot.tools;
        let toolNames = tools
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_string))
            .collect::<Vec<_>>();
        Some(ServiceInfo {
            name: serviceName.into(),
            active: active.is_some(),
            ready: snapshot.ready,
            lastError: last_error,
            toolCount: toolNames.len(),
            toolNames,
        })
    }

    /// Stores the current operation failure without discarding a working session.
    pub fn recordError(&self, serviceName: &str, error: String) {
        self.update(|state| { state.errors.insert(serviceName.into(), error.clone()); });
    }

    /// Starts a registered MCP service and initializes its tool list.
    #[allow(non_snake_case)]
    pub async fn spawnMcpService(
        &self,
        context: &HostManager,
        name: &str,
        timeoutMs: Option<u64>,
    ) -> Value {
        let registered = {
            let state = self.state.load();
            match state.services.get(name).cloned() {
                Some(service) => service,
                None => return errorResponse("spawn", -32602, "Service is not registered"),
            }
        };
        let Some(scheduler) = context.hostRuntimeTaskSchedulerHost.clone() else {
            return errorResponse(
                "spawn",
                -32603,
                "Runtime task scheduler host is not configured",
            );
        };
        let deadline =
            match StartupDeadline::new(scheduler.clone(), timeoutMs.unwrap_or(SPAWN_TIMEOUT_MS)) {
                Ok(deadline) => deadline,
                Err(message) => return errorResponse("spawn", -32603, &message),
            };
        // Concurrent connects share a startup gate and their own deadline, not a process-global I/O lock.
        let _startup = tokio::select! {
            biased;
            guard = registered.startupGate.lock() => guard,
            result = scheduler.waitForHostRuntimeDelay(match deadline.remainingMs() {
                Ok(ms) => ms, Err(error) => return errorResponse("spawn", -32603, &error),
            }) => {
                let message = result.err().map(|e| e.to_string()).unwrap_or("MCP startup deadline exceeded".into());
                return errorResponse("spawn", -32603, &message);
            }
        };
        let existing = {
            let state = self.state.load();
            if !state
                .services
                .get(name)
                .is_some_and(|current| Arc::ptr_eq(&current.startupGate, &registered.startupGate))
            {
                return errorResponse("spawn", -32603, "MCP registration changed while connecting");
            }
            state.active.get(name).cloned()
        };
        if let Some(active) = existing {
            let snapshot = active.current_snapshot();
            if snapshot.ready && !*active.cancellation.borrow() {
                return successResponse(
                    "spawn",
                    json!({"status":"started","name":name,"toolCount":snapshot.tools.len(),"ready":true}),
                );
            }
        }
        if let Err(error) = deadline.remainingMs() {
            return errorResponse("spawn", -32603, &error);
        }
        let startResult = if registered.serviceType == "remote" {
            match context.httpHost.as_ref() {
                Some(host) => createRemoteServiceSession(host.clone(), &registered, &deadline),
                None => Err("HTTP host is not configured".into()),
            }
        } else {
            match context.managedRuntimeHost.as_ref() {
                Some(host) => startLocalServiceProcess(context, host.as_ref(), &registered, scheduler),
                None => Err("Managed runtime host is not configured".into()),
            }
        };
        let active = match startResult {
            Ok(active) => active,
            Err(message) => {
                self.recordError(name, message.clone());
                return errorResponse("spawn", -32603, &message);
            }
        };
        let handle = Arc::new(ActiveServiceHandle::new(active));
        let installed = self.update(|state| {
            if !state.services.get(name)
                .is_some_and(|current| Arc::ptr_eq(&current.startupGate, &registered.startupGate))
            {
                return Err(());
            }
            Ok(state.active.insert(name.into(), handle.clone()))
        });
        match installed {
            Ok(Some(previous)) => previous.cancel(),
            Ok(None) => {},
            Err(()) => return errorResponse("spawn", -32603, "MCP service stopped while connecting"),
        }
        let mut lease = StartupLease {
            state: self.state.clone(),
            name: name.into(),
            handle: handle.clone(),
            committed: false,
        };
        let mut cancelled = handle.cancellation.subscribe();
        let mut active = handle.service.lock().await;
        let result = if *cancelled.borrow() {
            Err("MCP service stopped while connecting".into())
        } else {
            tokio::select! {
                biased;
                _ = cancelled.changed() => Err("MCP service stopped while connecting".into()),
                result = async {
                    if active.remote.is_some() { initializeRemoteService(&mut active, &deadline).await }
                    else { initializeService(&mut active, &deadline).await }
                } => result,
            }
        };
        handle.publish(&active);
        let published = self.update(|state| {
            if !state.active.get(name).is_some_and(|current| Arc::ptr_eq(current, &handle)) {
                return false;
            }
            match &result {
                Ok(()) => { state.errors.remove(name); }
                Err(message) => {
                    state.active.remove(name);
                    state.errors.insert(name.into(), message.clone());
                }
            }
            true
        });
        if !published {
            return errorResponse("spawn", -32603, "MCP service stopped while connecting");
        }
        match result {
            Ok(()) => {
                lease.committed = true;
                successResponse(
                    "spawn",
                    json!({"status":"started","name":name,"toolCount":active.tools.len(),"ready":true}),
                )
            }
            Err(message) => errorResponse("spawn", -32603, &message),
        }
    }

    /// Stops an active MCP service without removing its registration.
    #[allow(non_snake_case)]
    pub fn unspawnMcpService(&self, name: &str) -> Value {
        let gate = Arc::new(tokio::sync::Mutex::new(()));
        let active = self.update(|state| {
            if let Some(service) = state.services.get_mut(name) {
                service.startupGate = gate.clone();
            }
            state.active.remove(name)
        });
        if let Some(active) = active { active.cancel(); }
        successResponse("unspawn", json!({ "name": name }))
    }

    /// Stores a tool list for a service when it is not currently active.
    #[allow(non_snake_case)]
    pub fn cacheTools(&self, serviceName: String, tools: Vec<Value>) -> Value {
        self.update(|state| { state.cachedTools.insert(serviceName.clone(), tools.clone()); });
        successResponse("cachetools", json!({ "name": serviceName }))
    }

    /// A new call requires a ready session. A completed call can finish after EOF,
    /// but only while the original session remains registered and uncancelled.
    /// Both checks use the live handle, never the cached discovery list.
    pub fn active_tool_catalog(
        &self,
        name: &str,
        completed: Option<&ToolSession>,
    ) -> Option<(ToolSession, Vec<Value>)> {
        let state = self.state.load();
        let handle = state.active.get(name)?;
        if *handle.cancellation.borrow() {
            return None;
        }
        let current = Arc::downgrade(handle);
        let catalog = handle.current_snapshot();
        match completed {
            Some(previous) if !previous.0.ptr_eq(&current) => None,
            None if !catalog.ready => None,
            _ => Some((ToolSession(current), catalog.tools.clone())),
        }
    }

    /// Lists tools from an active service or its cached tool metadata.
    #[allow(non_snake_case)]
    pub fn listTools(&self, serviceName: &str) -> Value {
        let state = self.state.load();
        let tools = state
            .active
            .get(serviceName)
            .map(|service| service.snapshot().tools)
            .or_else(|| state.cachedTools.get(serviceName).cloned())
            .unwrap_or_default();
        successResponse("listtools", json!({ "tools": tools }))
    }

    /// Calls one tool on an active local or remote MCP service.
    #[allow(non_snake_case)]
    pub async fn callTool(&self, serviceName: &str, method: &str, params: Value) -> Value {
        self.callToolWithInputs(serviceName, method, params, None).await
    }

    /// Keeps the input handler local to this invocation, never on a shared server session.
    pub async fn callToolWithInputs(
        &self, serviceName: &str, method: &str, params: Value, handler: Option<&dyn McpInputHandler>,
    ) -> Value {
        let handle = {
            self.state
                .load()
                .active
                .get(serviceName)
                .cloned()
        };
        let Some(handle) = handle else {
            return errorResponse("toolcall", -32603, "MCP service is not active");
        };
        let mut cancelled = handle.cancellation.subscribe();
        if *cancelled.borrow() {
            return errorResponse("toolcall", -32603, "MCP service stopped");
        }
        let mut active = tokio::select! {
            biased;
            _ = cancelled.changed() => return errorResponse("toolcall", -32603, "MCP service stopped"),
            active = handle.service.lock() => active,
        };
        if !active.ready {
            return errorResponse("toolcall", -32603, "MCP service is not ready");
        }
        let result = tokio::select! {
            biased;
            _ = cancelled.changed() => Err("MCP service stopped".into()),
            result = async {
                let timeout = if active.remote.is_some() { REMOTE_RESULT_TIMEOUT_MS } else { REQUEST_TIMEOUT_MS };
                inputs::call(&mut active, serviceName, method, params, timeout, handler).await
            } => result,
        };
        handle.publish(&active);
        match result {
            Ok(result) => successResponse("toolcall", result),
            Err(message) => {
                if !active.ready { self.recordError(serviceName, message.clone()); }
                errorResponse("toolcall", -32603, &message)
            }
        }
    }

    /// Returns logs or the latest startup error for an MCP service.
    #[allow(non_snake_case)]
    pub fn getServiceLogs(&self, serviceName: &str) -> Value {
        let state = self.state.load();
        let logs = state
            .active
            .get(serviceName)
            .map(|service| service.snapshot().logs)
            .or_else(|| state.errors.get(serviceName).cloned())
            .unwrap_or_default();
        successResponse("logs", json!({ "name": serviceName, "logs": logs }))
    }

    /// Stops all active MCP services and clears bridge registrations and cached tools.
    #[allow(non_snake_case)]
    pub fn resetBridge(&self) -> Value {
        let previous = self.state.swap(Arc::new(MCPBridgeState::default()));
        for active in previous.active.values() { active.cancel(); }
        successResponse("reset", json!({ "status": "reset" }))
    }

    /// Commits metadata changes and returns the result calculated by the committed update.
    fn update<T>(&self, mut edit: impl FnMut(&mut MCPBridgeState) -> T) -> T {
        let mut result = None;
        self.state.rcu(|current| {
            let mut state = (**current).clone();
            result = Some(edit(&mut state));
            state
        });
        result.expect("The committed MCP edit produces a result")
    }
}

#[allow(non_snake_case)]
fn startLocalServiceProcess(
    context: &HostManager,
    host: &dyn ManagedRuntimeHost,
    service: &RegisteredService,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
) -> Result<ActiveService, String> {
    let runtime = resolveMcpRuntimeCommand(&service.command, &service.args)?;
    let filesystem = context.vfs()?;
    let directory = service.cwd.as_deref().map(|path| filesystem.fileResource(None, path)).transpose()?;
    let executable = runtime.executablePath.as_deref().map(|path| filesystem.fileResource(service.cwd.as_deref(), path)).transpose()?;
    let process = host
        .startRuntimeProcessWithFiles(RuntimeProcessRequest {
            program: runtime.program,
            executablePath: runtime.executablePath,
            args: runtime.args,
            cwd: None,
            env: buildRuntimeEnv(service),
        }, directory.as_ref().map(|file| file as &dyn operit_host_api::FileSource), executable.as_ref().map(|file| file as &dyn operit_host_api::FileSource))
        .map_err(|error| error.to_string())?;
    Ok(ActiveService {
        stateless: false,
        scheduler,
        process: Some(process),
        remote: None,
        requestId: 0,
        tools: Vec::new(),
        ready: false,
        logs: String::new(),
    })
}

struct ResolvedRuntimeCommand {
    program: ManagedRuntimeProgram,
    executablePath: Option<String>,
    args: Vec<String>,
}

/// Passes the configured stdio command to the host resolver verbatim instead
/// of rewriting it through a managed-runtime allowlist. Explicit paths surface
/// through `executablePath`; bare names rely on each host's command resolution
/// (PATH lookup on desktop, rootfs PATH inside proot/iSH environments).
#[allow(non_snake_case)]
fn resolveMcpRuntimeCommand(
    command: &str,
    args: &[String],
) -> Result<ResolvedRuntimeCommand, String> {
    let expanded = command.trim().to_string();
    if expanded.is_empty() {
        return Err("MCP command must not be empty".to_string());
    }
    let isExplicitPath = expanded.contains('/') || expanded.contains('\\');
    Ok(ResolvedRuntimeCommand {
        program: ManagedRuntimeProgram::Command(expanded.clone()),
        executablePath: isExplicitPath.then(|| expanded.clone()),
        args: args.to_vec(),
    })
}

#[allow(non_snake_case)]
fn buildRuntimeEnv(service: &RegisteredService) -> BTreeMap<String, String> {
    let mut env = service.env.clone();
    env.entry("npm_config_cache".to_string()).or_insert_with(|| ".npm-cache".to_string());
    env.entry("npm_config_prefer_offline".to_string())
        .or_insert_with(|| "true".to_string());
    // npx cold-cache install prompts hang headless stdio servers; npm honors
    // this override instead of an interactive confirmation.
    env.entry("npm_config_yes".to_string())
        .or_insert_with(|| "true".to_string());
    env.entry("UV_LINK_MODE".to_string())
        .or_insert_with(|| "copy".to_string());
    env
}

/// Initializes a remote session within the shared startup deadline.
#[allow(non_snake_case)]
fn createRemoteServiceSession(
    httpHost: Arc<dyn HttpHost>,
    service: &RegisteredService,
    deadline: &StartupDeadline,
) -> Result<ActiveService, String> {
    let transport = service.remoteTransport.ok_or("Remote MCP transport is missing")?;
    let endpoint = service
        .endpoint
        .clone()
        .ok_or_else(|| "Remote MCP service endpoint is empty".to_string())?;
    let mut headers = BTreeMap::new();
    if let Some(token) = &service.bearerToken {
        headers.insert("authorization".to_string(), format!("Bearer {token}"));
    }
    for (name, value) in &service.headers {
        headers.insert(name.to_ascii_lowercase(), value.clone());
    }
    Ok(ActiveService {
        stateless: false,
        scheduler: deadline.scheduler.clone(),
        process: None,
        remote: Some(RemoteMcpSession {
            scheduler: deadline.scheduler.clone(),
            httpHost,
            endpoint,
            transport,
            headers,
            sessionId: None,
            protocolVersion: None,
            toolHeaders: BTreeMap::new(),
            sseEndpoint: None,
            sseReader: None,
            pendingServerEvents: None,
        }),
        requestId: 0,
        tools: Vec::new(),
        ready: false,
        logs: String::new(),
    })
}

/// Opens the legacy SSE channel and validates its advertised POST endpoint.
#[allow(non_snake_case)]
async fn connectRemoteSse(session: &mut RemoteMcpSession, timeoutMs: u64) -> Result<(), String> {
    let deadline = StartupDeadline::new(session.scheduler.clone(), timeoutMs)?;
    let mut request = remoteHttpRequest(
        "GET",
        &session.endpoint,
        buildRemoteHeaders(session, false)?,
        Vec::new(),
        timeoutMs,
    );
    request.readTimeoutSeconds = 0;
    let mut stream = streamable_http::ResponseStream::open(session.httpHost.clone(), request)?;
    match stream.next(&deadline).await? {
        streamable_http::ResponseEvent::Head(head) if isSuccess(head.statusCode) => {
            rememberRemoteSessionId(session, &head.headers)?
        }
        streamable_http::ResponseEvent::Head(head) => {
            return Err(format!("Remote MCP SSE HTTP status {}", head.statusCode))
        }
        _ => return Err("Remote MCP SSE stream did not send response headers".into()),
    }
    let mut reader = RemoteSseReader::new(stream);
    loop {
        let frame = match reader.next(&deadline).await? {
            RemoteSseEvent::Frame(frame) => frame,
            RemoteSseEvent::Closed(error) => return Err(error),
        };
        if frame.name == "endpoint" {
            let base = Url::parse(&session.endpoint).map_err(|error| error.to_string())?;
            let endpoint = base.join(frame.data.trim()).map_err(|error| error.to_string())?;
            if endpoint.origin() != base.origin() {
                return Err(format!(
                    "Endpoint origin does not match connection origin: {}",
                    endpoint.origin().ascii_serialization()
                ));
            }
            session.sseEndpoint = Some(endpoint.to_string());
            session.sseReader = Some(reader);
            return Ok(());
        }
    }
}

/// Initializes a remote server without resetting the startup budget.
#[allow(non_snake_case)]
async fn initializeRemoteService(
    active: &mut ActiveService,
    deadline: &StartupDeadline,
) -> Result<(), String> {
    let session = active.remote.as_mut().ok_or("Remote MCP session is not attached")?;
    if session.transport == RemoteTransport::Sse {
        connectRemoteSse(session, deadline.remainingMs()?).await?;
    } else if discoverProtocol(active, deadline).await? {
        return listTools(active, deadline).await;
    }
    let initializeId = nextRequestId(active);
    let initializeResponse = sendRemoteJsonRpc(
        active
            .remote
            .as_mut()
            .ok_or_else(|| "Remote MCP session is not attached".to_string())?,
        json!({
            "jsonrpc": "2.0",
            "id": initializeId,
            "method": "initialize",
            "params": {
                "protocolVersion": LATEST_REMOTE_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "operit2", "version": "1.0.0" }
            }
        }),
        Some(initializeId),
        deadline.remainingMs()?,
    )
    .await.map_err(|error| format!("MCP initialize: {error}"))?
    .ok_or_else(|| "Remote MCP initialize returned an empty response".to_string())?;
    if initializeResponse.get("error").is_some() {
        return Err(format!("MCP initialize failed: {initializeResponse}"));
    }

    let version = initializeResponse
        .get("result")
        .and_then(|result| result.get("protocolVersion"))
        .and_then(Value::as_str)
        .ok_or("Remote MCP initialize response is missing protocolVersion")?;
    if !SUPPORTED_REMOTE_PROTOCOL_VERSIONS.contains(&version) {
        return Err(format!("Unsupported remote MCP protocol version: {version}"));
    }
    let session = active.remote.as_mut().expect("remote session attached");
    session.protocolVersion = Some(version.to_string());

    let _ = sendRemoteJsonRpc(
        session,
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {}
        }),
        None,
        deadline.remainingMs()?,
    )
    .await.map_err(|error| format!("MCP notifications/initialized: {error}"))?;

    listTools(active, deadline).await
}

/// Initializes a local server without resetting the startup budget.
#[allow(non_snake_case)]
async fn initializeService(
    active: &mut ActiveService,
    deadline: &StartupDeadline,
) -> Result<(), String> {
    deadline.remainingMs()?;
    if discoverProtocol(active, deadline).await? {
        return listTools(active, deadline).await;
    }
    let initializeId = nextRequestId(active);
    let process = active
        .process
        .as_ref()
        .ok_or_else(|| "Local MCP process is not attached".to_string())?;
    process
        .writeLine(
            &json!({
                "jsonrpc": "2.0",
                "id": initializeId,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "operit2", "version": "1.0.0" }
                }
            })
            .to_string(),
        )
        .map_err(|error| error.to_string())?;
    let initializeResponse =
        readJsonResponse(active, initializeId, deadline.remainingMs()?).await?;
    if initializeResponse.get("error").is_some() {
        return Err(format!("MCP initialize failed: {initializeResponse}"));
    }
    deadline.remainingMs()?;
    let listId = nextRequestId(active);
    let postInitializeMessages = vec![
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {}
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": listId,
            "method": "tools/list",
            "params": {}
        })
        .to_string(),
    ];
    let process = active
        .process
        .as_ref()
        .ok_or_else(|| "Local MCP process is not attached".to_string())?;
    process
        .writeLines(&postInitializeMessages)
        .map_err(|error| error.to_string())?;
    let first = readJsonResponse(active, listId, deadline.remainingMs()?).await?;
    loadToolPages(active, first, deadline).await
}

/// Identifies errors reserved for stateless protocol revisions.
fn modernError(code: i64) -> bool {
    matches!(code, -32022..=-32020)
}

/// Probes once at startup. No operational request participates in version negotiation.
async fn discoverProtocol(active: &mut ActiveService, deadline: &StartupDeadline) -> Result<bool, String> {
    let id = nextRequestId(active);
    let payload = rpcPayload(id, "server/discover", json!({}), true, &json!({}));
    let remaining = deadline.remainingMs()?;
    let response = if let Some(session) = &mut active.remote {
        session.protocolVersion = Some(STATELESS_VERSION.into());
        let reply = sendRemoteJsonRpc(session, payload, Some(id), remaining).await?;
        // A legacy HTTP rejection can have no JSON-RPC body at all.
        match reply {
            Some(response) if !matches!(response["error"]["code"].as_i64(), Some(-32601 | -32602 | -32600)) => response,
            _ => {
                session.protocolVersion = None;
                return Ok(false);
            }
        }
    } else {
        active.process.as_ref().ok_or("Local MCP process is not attached")?
            .writeLine(&payload.to_string()).map_err(|error| error.to_string())?;
        // Pre-initialize methods can be silently ignored. Reserve time for the handshake.
        let probe = deadline.scheduler.waitForHostRuntimeDelay(STDIO_DISCOVERY_TIMEOUT_MS.min(remaining / 2));
        let response = tokio::select! {
            biased;
            result = readJsonResponse(active, id, remaining) => result?,
            elapsed = probe => {
                elapsed.map_err(|error| error.to_string())?;
                return Ok(false);
            }
        };
        if response["error"]["code"].as_i64().is_some_and(|code| !modernError(code)) {
            return Ok(false);
        }
        response
    };
    if let Some(error) = response.get("error") {
        return Err(format!("MCP server/discover failed: {error}"));
    }
    if response["result"]["resultType"] != "complete" {
        return Err("Invalid MCP server/discover result".into());
    }
    let result = &response["result"];
    if !result["supportedVersions"]
        .as_array()
        .is_some_and(|versions| versions.iter().any(|v| v == STATELESS_VERSION))
    {
        return Err(format!("MCP server does not advertise {STATELESS_VERSION}"));
    }
    if !result["capabilities"]["tools"].is_object() {
        return Err("MCP server does not advertise tools".into());
    }
    active.stateless = true;
    Ok(true)
}

/// Starts paginated discovery with the protocol chosen for this service.
async fn listTools(active: &mut ActiveService, deadline: &StartupDeadline) -> Result<(), String> {
    let first = requestMcp(active, "tools/list", json!({}), deadline.remainingMs()?).await?;
    loadToolPages(active, first, deadline).await
}

/// Collects the complete tool catalog and its HTTP bindings within one startup budget.
async fn loadToolPages(
    active: &mut ActiveService,
    mut response: Value,
    deadline: &StartupDeadline,
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    let mut catalog = Vec::new();
    loop {
        let (tools, next) = decodeToolPage(&response)?;
        catalog.extend(tools);
        let Some(cursor) = next else {
            break;
        };
        if !seen.insert(cursor.clone()) {
            return Err("MCP tools/list repeated a pagination cursor".into());
        }
        response = requestMcp(
            active,
            "tools/list",
            json!({"cursor":cursor}),
            deadline.remainingMs()?,
        )
        .await?;
    }
    if active.stateless {
        if let Some(session) = &mut active.remote {
            session.toolHeaders = streamable_http::bindToolHeaders(&mut catalog);
        }
    }
    deadline.remainingMs()?;
    if active.process.is_some() {
    // A complete, newline-terminated catalog can arrive before the OS observes
    // the process exiting. Confirm a round trip *after* the final page, within
    // the original startup deadline, without invoking a business tool.
    let ping = nextRequestId(active);
    let process = active.process.as_ref().ok_or("Local MCP process is not attached")?;
    if !process.isRunning().map_err(|error| error.to_string())? {
        return Err("MCP process exited during tool discovery".into());
    }
    process
        .writeLine(&json!({"jsonrpc":"2.0", "id":ping, "method":"ping"}).to_string())
        .map_err(|error| format!("MCP ping write failed: {error}"))?;
    let reply = readJsonResponse(active, ping, deadline.remainingMs()?)
        .await
        .map_err(|error| format!("MCP ping failed after discovery: {error}"))?;
    // An RPC error (e.g. method not found) also demonstrates a responsive
    // transport. No tool capability is inferred from the ping.
    if !(reply["result"].is_object() ^ reply["error"].is_object()) {
        return Err("Malformed MCP ping response".into());
    }
    deadline.remainingMs()?;
    let process = active.process.as_ref().ok_or("Local MCP process is not attached")?;
    if !process.isRunning().map_err(|error| error.to_string())? {
        return Err("MCP process exited after tool discovery".into());
    }
    }
    active.tools = catalog;
    active.ready = true;
    Ok(())
}

/// Validates one tools page without publishing a partially discovered server as ready.
#[allow(non_snake_case)]
fn decodeToolPage(response: &Value) -> Result<(Vec<Value>, Option<String>), String> {
    if let Some(error) = response.get("error") { return Err(format!("MCP tools/list failed: {error}")); }
    let result = response.get("result").ok_or("MCP tools/list response has no result")?;
    let tools = result.get("tools").and_then(Value::as_array)
        .ok_or("MCP tools/list result has no tools array")?.clone();
    let cursor = match result.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(cursor)) => Some(cursor.clone()),
        Some(_) => return Err("MCP tools/list nextCursor must be a string".to_string()),
    };
    Ok((tools, cursor))
}

/// Exercises the same invocation path for clients without interactive capabilities.
#[cfg(test)]
async fn callMcpTool(active: &mut ActiveService, method: &str, params: Value, timeoutMs: u64) -> Result<Value, String> {
    inputs::call(active, "fixture", method, params, timeoutMs, None).await
}

/// Attaches the client identity to every stateless RPC, including the initial probe.
fn rpcPayload(id: u64, method: &str, mut params: Value, stateless: bool, capabilities: &Value) -> Value {
    if stateless {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": STATELESS_VERSION,
            "io.modelcontextprotocol/clientInfo": {"name": "operit2", "version": env!("CARGO_PKG_VERSION")},
            "io.modelcontextprotocol/clientCapabilities": capabilities
        });
    }
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// Builds the same request body for stdio and HTTP, including every paginated request.
async fn requestMcp(
    active: &mut ActiveService,
    method: &str,
    params: Value,
    timeoutMs: u64,
) -> Result<Value, String> {
    let response = exchange(active, method, params, timeoutMs, &json!({})).await?;
    if active.stateless && response["result"]["resultType"] != "complete" {
        return Err(format!("MCP {method} unsupported resultType: {}", response["result"]["resultType"]));
    }
    Ok(response)
}

/// Performs exactly one wire exchange, always allocating a fresh ID.
async fn exchange(
    active: &mut ActiveService, method: &str, params: Value, timeoutMs: u64, capabilities: &Value,
) -> Result<Value, String> {
    let id = nextRequestId(active);
    let payload = rpcPayload(id, method, params, active.stateless, capabilities);
    let response = if let Some(session) = &mut active.remote {
        match sendRemoteJsonRpc(session, payload, Some(id), timeoutMs).await {
            Ok(Some(response)) => response,
            Ok(None) => return Err(format!("Remote MCP {method} returned an empty response")),
            Err(error) => {
                // Stateless requests have no remote session to invalidate.
                if !active.stateless {
                    active.ready = false;
                }
                return Err(format!("MCP {method}: {error}"));
            }
        }
    } else {
        active
            .process
            .as_ref()
            .ok_or("Local MCP process is not attached")?
            .writeLine(&payload.to_string())
            .map_err(|error| error.to_string())?;
        readJsonResponse(active, id, timeoutMs).await?
    };
    if let Some(error) = response.get("error") {
        return Err(error.to_string());
    }
    Ok(response)
}

/// Sends JSON-RPC over the configured remote transport.
#[allow(non_snake_case)]
async fn sendRemoteJsonRpc(
    session: &mut RemoteMcpSession,
    payload: Value,
    expectedId: Option<u64>,
    _timeoutMs: u64,
) -> Result<Option<Value>, String> {
    if session.transport == RemoteTransport::Sse {
        return sendRemoteSseJsonRpc(session, payload, expectedId, _timeoutMs).await;
    }
    streamable_http::sendJsonRpc(session, payload, expectedId, _timeoutMs).await
}

#[allow(non_snake_case)]
async fn sendRemoteSseJsonRpc(
    session: &mut RemoteMcpSession,
    payload: Value,
    expectedId: Option<u64>,
    timeoutMs: u64,
) -> Result<Option<Value>, String> {
    let deadline = StartupDeadline::new(session.scheduler.clone(), timeoutMs)?;
    let endpoint = session
        .sseEndpoint
        .clone()
        .ok_or("Remote MCP SSE endpoint is not connected")?;
    streamable_http::sendJsonRpcTo(session, payload, None, deadline.remainingMs()?, &endpoint)
        .await?;
    let Some(expectedId) = expectedId else {
        return Ok(None);
    };
    let reader = session.sseReader.as_mut().ok_or("Remote MCP SSE reader is not attached")?;
    match readRemoteSseResponse(reader, expectedId, &deadline).await? {
        RemoteSseResult::Response(response) => Ok(Some(response)),
        RemoteSseResult::Closed(error) => Err(error),
    }
}

/// Matches a response and reports a disconnected event stream separately from malformed data.
#[allow(non_snake_case)]
async fn readRemoteSseResponse(
    reader: &mut RemoteSseReader,
    expectedId: u64,
    deadline: &StartupDeadline,
) -> Result<RemoteSseResult, String> {
    loop {
        let frame = match reader.next(deadline).await? {
            RemoteSseEvent::Frame(frame) => frame,
            RemoteSseEvent::Closed(error) => return Ok(RemoteSseResult::Closed(error)),
        };
        if (!frame.name.is_empty() && frame.name != "message")
            || frame.data.is_empty() || frame.data.trim() == "[DONE]"
        {
            continue;
        }
        let parsed: Value = serde_json::from_str(&frame.data)
            .map_err(|error| format!("Invalid remote MCP SSE response: {error}"))?;
        if parsed.get("id").and_then(Value::as_u64) == Some(expectedId)
            && (parsed.get("result").is_some() || parsed.get("error").is_some())
        {
            return Ok(RemoteSseResult::Response(parsed));
        }
    }
}

/// Builds one case-insensitive set of protocol and configured HTTP headers.
#[allow(non_snake_case)]
fn buildRemoteHeaders(
    session: &RemoteMcpSession,
    jsonBody: bool,
) -> Result<Vec<(String, String)>, String> {
    let mut headers = BTreeMap::new();
    if jsonBody {
        headers.insert("content-type".to_string(), "application/json".to_string());
        headers.insert(
            "accept".to_string(),
            "application/json, text/event-stream".to_string(),
        );
    } else {
        headers.insert("accept".to_string(), "text/event-stream".to_string());
    }
    if session.transport == RemoteTransport::StreamableHttp {
        if let Some(version) = &session.protocolVersion {
            headers.insert("mcp-protocol-version".to_string(), version.clone());
        }
    }
    if let Some(sessionId) = &session.sessionId {
        headers.insert("mcp-session-id".to_string(), sessionId.to_string());
    }
    for (name, value) in &session.headers {
        if name.trim().is_empty() {
            return Err("Invalid MCP remote header: empty name".to_string());
        }
        if session.protocolVersion.as_deref() == Some(STATELESS_VERSION)
            && (matches!(name.as_str(), "accept" | "content-type" | "mcp-protocol-version"
                | "mcp-method" | "mcp-name" | "mcp-session-id" | "last-event-id")
                || name.starts_with("mcp-param-"))
        {
            continue;
        }
        headers.insert(name.clone(), value.clone());
    }
    Ok(headers.into_iter().collect())
}

#[allow(non_snake_case)]
fn rememberRemoteSessionId(
    session: &mut RemoteMcpSession,
    headers: &[(String, String)],
) -> Result<(), String> {
    if let Some((_, sessionId)) = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("mcp-session-id"))
    {
        let trimmed = sessionId.trim();
        if !trimmed.is_empty() {
            session.sessionId = Some(trimmed.to_string());
        }
    }
    Ok(())
}

#[allow(non_snake_case)]
fn remoteHttpRequest(
    method: &str,
    endpoint: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    timeoutMs: u64,
) -> HttpRequestData {
    let timeoutSeconds = timeoutMs.div_ceil(1000).max(1);
    HttpRequestData {
        tlsProfile: None,
        url: endpoint.to_string(),
        method: method.to_string(),
        headers,
        body,
        formFields: Vec::new(),
        fileParts: Vec::new(),
        connectTimeoutSeconds: timeoutSeconds.min(REMOTE_CONNECT_TIMEOUT_SECONDS),
        readTimeoutSeconds: timeoutSeconds,
        followRedirects: true,
        ignoreSsl: false,
        proxyHost: String::new(),
        proxyPort: 0,
    }
}

#[allow(non_snake_case)]
fn isSuccess(statusCode: i32) -> bool {
    (200..300).contains(&statusCode)
}

#[allow(non_snake_case)]
fn nextRequestId(active: &mut ActiveService) -> u64 {
    active.requestId += 1;
    active.requestId
}

/// Reads a matching response and reports process exit without waiting for the deadline.
/// Appends one diagnostics chunk, dropping the oldest records once the
/// service log exceeds its in-memory cap.
fn append_service_log(logs: &mut String, chunk: &str) {
    if chunk.is_empty() {
        return;
    }
    logs.push_str(chunk);
    trim_service_log(logs);
}

/// Drops the oldest whole records, keeping roughly the newest half under the cap.
fn trim_service_log(logs: &mut String) {
    if logs.len() <= MAX_SERVICE_LOG_BYTES {
        return;
    }
    let mut cut = logs.len() - KEEP_SERVICE_LOG_BYTES;
    while cut < logs.len() && !logs.is_char_boundary(cut) {
        cut += 1;
    }
    let start = match logs[cut..].find('\n') {
        Some(offset) => cut + offset + 1,
        None => logs.len(),
    };
    *logs = logs[start..].to_string();
}

#[allow(non_snake_case)]
async fn readJsonResponse(
    active: &mut ActiveService,
    targetId: u64,
    timeoutMs: u64,
) -> Result<Value, String> {
    let deadline = StartupDeadline::new(active.scheduler.clone(), timeoutMs)?;
    loop {
        let remaining = deadline.remainingMs();
        if remaining.is_err() {
            let stderr = active
                .process
                .as_ref()
                .ok_or_else(|| "Local MCP process is not attached".to_string())?
                .drainStderr()
                .unwrap_or_default();
            append_service_log(&mut active.logs, &stderr);
            return Err(format!(
                "MCP request {targetId} timed out: {}. {stderr}",
                remaining.unwrap_err()
            ));
        }
        let waitMs = remaining?.min(10);
        let process = active
            .process
            .as_ref()
            .ok_or_else(|| "Local MCP process is not attached".to_string())?;
        // Observing process exit drains the native pipes. Only a read *after*
        // that boundary can establish that no matching response was delivered.
        let running = process.isRunning().map_err(|error| error.to_string())?;
        if !running {
            active.ready = false;
        }
        let line = process.readStdoutLine(0).map_err(|error| error.to_string())?;
        let Some(line) = line else {
            if !running {
                let stderr = process.drainStderr().map_err(|error| error.to_string())?;
                append_service_log(&mut active.logs, &stderr);
                return Err(format!(
                    "MCP process exited before response {targetId}. {stderr}"
                ));
            }
            active
                .scheduler
                .waitForHostRuntimeDelay(waitMs)
                .await
                .map_err(|error| error.to_string())?;
            continue;
        };
        let parsed = match serde_json::from_str::<Value>(&line) {
            Ok(value) => value,
            Err(_) => {
                append_service_log(&mut active.logs, &format!("{line}\n"));
                continue;
            }
        };
        let Some(id) = parsed.get("id").and_then(Value::as_u64) else {
            continue;
        };
        if id == targetId {
            let stderr = active
                .process
                .as_ref()
                .ok_or_else(|| "Local MCP process is not attached".to_string())?
                .drainStderr()
                .unwrap_or_default();
            if !stderr.is_empty() {
                append_service_log(&mut active.logs, &stderr);
            }
            return Ok(parsed);
        }
    }
}

#[allow(non_snake_case)]
fn successResponse(id: &str, result: Value) -> Value {
    json!({
        "id": id,
        "success": true,
        "result": result,
    })
}

#[allow(non_snake_case)]
fn errorResponse(id: &str, code: i64, message: &str) -> Value {
    json!({
        "id": id,
        "success": false,
        "error": {
            "code": code,
            "message": message
        }
    })
}

#[cfg(test)]
mod startup_tests {
    /// Creates an explicit owner without opening a database or starting a process.
    pub(super) fn testOwnerContext() -> operit_host_api::HostManager::HostManager {
        let root = std::env::temp_dir().join(format!("operit-mcp-bridge-{}", uuid::Uuid::new_v4()));
        operit_host_api::HostManager::HostManager::new().withRuntimeStorageHost(std::sync::Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")),
        ))
    }

    use super::*;
    use std::sync::Mutex;
    use crate::tools::mcp_runtime::plugins::MCPBridgeClient::MCPBridgeClient;
    use operit_host_api::{HostError, HostResult};
    use std::collections::VecDeque;

    struct ScriptedProcess {
        responses: Mutex<VecDeque<Option<String>>>,
        writes: Arc<Mutex<Vec<String>>>,
        running: bool,
    }

    impl ManagedRuntimeProcess for ScriptedProcess {
        /// Records one outgoing JSON-RPC message without starting a real process.
        fn writeLine(&self, line: &str) -> HostResult<()> {
            self.writes.lock().unwrap().push(line.to_string());
            Ok(())
        }

        /// Records the initialized notification and tool-discovery request in order.
        fn writeLines(&self, lines: &[String]) -> HostResult<()> {
            self.writes.lock().unwrap().extend_from_slice(lines);
            Ok(())
        }

        /// Consumes exactly one scripted read and rejects unexpected additional reads.
        fn readStdoutLine(&self, _timeoutMs: u64) -> HostResult<Option<String>> {
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| HostError::new("Unexpected MCP stdout read"))
        }

        /// Supplies deterministic diagnostics for process-exit tests.
        fn drainStderr(&self) -> HostResult<String> {
            Ok("scripted stderr".to_string())
        }

        /// Reports the process state selected by the test.
        fn isRunning(&self) -> HostResult<bool> {
            Ok(self.running)
        }

        /// Acknowledges cleanup of the in-memory process used by the test.
        fn kill(&self) -> HostResult<()> {
            Ok(())
        }
    }

    /// Wraps a scripted process with isolated MCP protocol state.
    fn activeProcess(process: ScriptedProcess) -> ActiveService {
        ActiveService {
            stateless: false,
            scheduler: testScheduler(),
            process: Some(Box::new(process)),
            remote: None,
            requestId: 0,
            tools: Vec::new(),
            ready: false,
            logs: String::new(),
        }
    }

    #[derive(Default)]
    struct DecliningClient(std::sync::atomic::AtomicUsize);

    #[async_trait::async_trait]
    impl McpInputHandler for DecliningClient {
        /// Offers only form elicitation to exercise capability checks.
        fn capabilities(&self) -> Value {
            json!({"elicitation":{"form":{}}})
        }

        /// Rejects requests without supplying any form contents.
        async fn respond(&self, server: &str, method: &str, _: &Value) -> Result<Value, String> {
            assert_eq!(server, "fixture");
            assert_eq!(method, "elicitation/create");
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(json!({"action":"decline"}))
        }
    }

    /// Installs a modern transport with sequential responses and an inspectable wire log.
    fn inputFixture(results: Vec<Value>) -> (ActiveService, Arc<Mutex<Vec<String>>>) {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let mut service = activeProcess(ScriptedProcess {
            responses: Mutex::new(results.into_iter().enumerate().map(|(i, result)| {
                Some(json!({"jsonrpc":"2.0","id":i+1,"result":result}).to_string())
            }).collect()),
            writes: writes.clone(),
            running: true,
        });
        service.stateless = true;
        (service, writes)
    }

    /// Only the immediately preceding round can contribute state or answers.
    #[tokio::test]
    async fn inputStateIsScopedToOneRetry() {
        let state = " opaque\n / + = ";
        let done = json!({"resultType":"complete","content":[]});
        let (mut service, writes) = inputFixture(vec![
            json!({"resultType":"input_required","requestState":state}),
            json!({"resultType":"input_required","inputRequests":{"q":{"method":"elicitation/create","params":{}}}}),
            done.clone(), done,
        ]);
        for _ in 0..2 {
            inputs::call(&mut service, "fixture", "echo", json!({"v":42}), 1000, Some(&DecliningClient::default())).await.unwrap();
        }
        let calls: Vec<Value> = writes.lock().unwrap().iter().map(|s| serde_json::from_str(s).unwrap()).collect();
        assert_eq!(calls.len(), 4);
        for (i, call) in calls.iter().enumerate() {
            let params = &call["params"];
            assert_eq!(call["id"], i+1);
            assert_eq!(params["arguments"], json!({"v":42}));
            assert_eq!(params["name"], "echo");
            assert_eq!(params.get("requestState"), (i == 1).then_some(&json!(state)));
            assert_eq!(params.get("inputResponses"), (i == 2).then_some(&json!({"q":{"action":"decline"}})));
        }
    }

    /// A transport must never replay a call after invalid, unadvertised or failed results.
    #[tokio::test]
    async fn invalidInputsStopBeforeRetry() {
        for result in [
            json!({"resultType":"input_required","inputRequests":{"x":{"method":"roots/list"}}}),
            json!({"resultType":"input_required","inputRequests":{"x":{"method":"elicitation/create","params":{"mode":"url"}}}}),
            json!({"resultType":"input_required","requestState":{}}),
            json!({"resultType":"input_required","inputRequests":{}}),
            json!({"resultType":"complete","isError":true}),
        ] {
            let (mut service, writes) = inputFixture(vec![result]);
            assert!(inputs::call(&mut service, "fixture", "echo", json!({}), 1000, Some(&DecliningClient::default())).await.is_err());
            assert_eq!(writes.lock().unwrap().len(), 1);
        }
    }

    /// A later unsupported input must stop the round before the first prompt.
    #[tokio::test]
    async fn validatesAllMethodsBeforePrompting() {
        let (mut service, writes) = inputFixture(vec![json!({
            "resultType": "input_required",
            "inputRequests": {
                "a": {"method": "elicitation/create", "params": {}},
                "b": {"method": "roots/list"}
            }
        })]);
        let client = DecliningClient::default();
        let error = inputs::call(&mut service, "fixture", "echo", json!({}), 1000, Some(&client))
            .await.unwrap_err();
        assert_eq!(client.0.load(std::sync::atomic::Ordering::Relaxed), 0);
        assert_eq!(error, "Unadvertised MCP input method: roots/list");
        assert_eq!(writes.lock().unwrap().len(), 1);
    }

    /// Limits state-only continuations even when each response arrives immediately.
    #[tokio::test]
    async fn endlessContinuationsAreBounded() {
        let (mut service, writes) = inputFixture(vec![json!({"resultType":"input_required","requestState":"s"}); 10]);
        let error = callMcpTool(&mut service, "echo", json!({}), 1000).await.unwrap_err();
        assert!(error.contains("round limit"));
        assert_eq!(writes.lock().unwrap().len(), 9);
    }

    struct ScriptedClock {
        readings: Mutex<VecDeque<HostResult<u64>>>,
    }

    impl HostRuntimeTaskSchedulerHost for ScriptedClock {
        fn monotonicTimeMillis(&self) -> HostResult<u64> {
            self.readings
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected clock read")
        }
        fn scheduleHostRuntimeTask(
            &self,
            _: &str,
            _: operit_host_api::HostRuntimeTask,
        ) -> HostResult<()> {
            unreachable!()
        }
        fn scheduleHostRuntimeAsyncTask(
            &self,
            _: &str,
            _: operit_host_api::HostRuntimeAsyncTask,
        ) -> HostResult<()> {
            unreachable!()
        }
        fn scheduleHostRuntimeCooperativeAsyncTask(
            &self,
            _: &str,
            _: operit_host_api::HostRuntimeAsyncTask,
        ) -> HostResult<()> {
            unreachable!()
        }
        fn scheduleDelayedHostRuntimeTask(
            &self,
            _: &str,
            _: u64,
            _: operit_host_api::HostRuntimeTask,
        ) -> HostResult<()> {
            unreachable!()
        }
        fn waitForHostRuntimeDelay(&self, _: u64) -> operit_host_api::HostRuntimeTurnFuture {
            unreachable!()
        }
    }

    fn scriptedClock(readings: Vec<HostResult<u64>>) -> Arc<dyn HostRuntimeTaskSchedulerHost> {
        Arc::new(ScriptedClock {
            readings: Mutex::new(readings.into()),
        })
    }

    /// Proves that no process/global/target clock replaces the supplied Host clock.
    #[tokio::test]
    async fn startupDeadlineUsesItsOwningHostClock() {
        let deadline = StartupDeadline::new(
            scriptedClock(vec![Ok(4000), Ok(4200), Ok(4999), Ok(5000)]),
            1000,
        )
        .unwrap();
        assert_eq!(deadline.remainingMs().unwrap(), 800);
        assert_eq!(deadline.remainingMs().unwrap(), 1);
        assert!(deadline.remainingMs().is_err());
    }

    #[tokio::test]
    async fn clockFailuresAndOverflowAreNotReplacedByFallbacks() {
        assert!(StartupDeadline::new(
            scriptedClock(vec![Err(HostError::new("clock unavailable"))]),
            1000
        )
        .err()
        .unwrap()
        .contains("clock unavailable"));
        let deadline = StartupDeadline::new(
            scriptedClock(vec![Ok(10), Err(HostError::new("clock lost"))]),
            1000,
        )
        .unwrap();
        assert!(deadline.remainingMs().unwrap_err().contains("clock lost"));
        assert!(StartupDeadline::new(scriptedClock(vec![Ok(u64::MAX)]), 1).is_err());
    }

    #[tokio::test]
    async fn spawnWithoutSchedulerFailsBeforeLaunchingAProcess() {
        let context = testOwnerContext();
        let bridge = MCPBridge::getInstance(&context);
        let name = format!("test-no-clock-{}", uuid::Uuid::new_v4());
        bridge.registerMcpService(
            name.clone(),
            "node".into(),
            Vec::new(),
            None,
            BTreeMap::new(),
            None,
        );
        let response = bridge.spawnMcpService(&context, &name, Some(1000)).await;
        bridge.unregisterMcpService(&name);
        assert_eq!(response["success"], false);
        assert_eq!(
            response["error"]["message"],
            "Runtime task scheduler host is not configured"
        );
    }

    /// Deducts elapsed time from one shared budget across handshake phases.
    #[tokio::test]
    async fn startupBudgetIsNotRenewed() {
        let deadline = StartupDeadline {
            scheduler: testScheduler(),
            expiresAt: 1100,
        };
        assert_eq!(deadline.remainingAt(100).unwrap(), 1000);
        assert_eq!(deadline.remainingAt(800).unwrap(), 300);
        assert_eq!(deadline.remainingAt(1099).unwrap(), 1);
        assert!(deadline.remainingAt(1100).is_err());
        assert!(deadline.remainingAt(1101).is_err());
    }

    /// Rejects an exhausted launch budget before sending the initialize request.
    #[tokio::test]
    async fn expiredStartupDoesNotSendInitialize() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::new()),
            writes: writes.clone(),
            running: true,
        });
        assert!(initializeService(
            &mut active,
            &StartupDeadline {
                scheduler: testScheduler(),
                expiresAt: 0
            }
        )
        .await
        .is_err());
        assert!(writes.lock().unwrap().is_empty());
        assert!(!active.ready);
    }

    #[tokio::test]
    async fn mcp_process_exit_during_discovery_is_never_ready() {
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::from([
                Some(json!({"id":1,"result":{}}).to_string()),
                Some(json!({"id":2,"result":{"tools":[]}}).to_string()),
            ])),
            writes: Arc::new(Mutex::new(Vec::new())),
            running: false,
        });
        let deadline = StartupDeadline::new(active.scheduler.clone(), 1000).unwrap();
        let error = initializeService(&mut active, &deadline).await.unwrap_err();
        assert_eq!(error, "MCP process exited during tool discovery");
        assert!(!active.ready);
    }

    #[tokio::test]
    async fn mcp_local_discovery_requires_a_live_transport_after_the_last_tools_page() {
        for (reply, usable) in [
            (Some(json!({"id":4, "result":{}})), true),
            (Some(json!({"id":4, "error":{"code":-32601, "message":"Unknown method"}})), true),
            (Some(json!({"id":4})), false),
            (Some(json!({"id":3, "result":{}})), false),
            (None, false),
        ] {
            let writes = Arc::new(Mutex::new(Vec::new()));
            let mut responses = VecDeque::from([
                Some(json!({"id":1,"result":{}}).to_string()),
                Some(json!({"id":2,"result":{"tools":[], "nextCursor":"page2"}}).to_string()),
                Some(json!({"id":3,"result":{"tools":[]}}).to_string()),
            ]);
            if let Some(reply) = reply {
                responses.push_back(Some(reply.to_string()));
            }
            let mut active = activeProcess(ScriptedProcess {
                responses: Mutex::new(responses),
                writes: writes.clone(),
                running: true,
            });
            let deadline = StartupDeadline::new(active.scheduler.clone(), 1000).unwrap();
            assert_eq!(initializeService(&mut active, &deadline).await.is_ok(), usable);
            assert_eq!(active.ready, usable);
            let requests: Vec<Value> = writes.lock().unwrap().iter()
                .map(|s| serde_json::from_str(s).unwrap()).collect();
            assert_eq!(requests.len(), 5);
            assert_eq!(requests[3]["params"]["cursor"], "page2");
            assert_eq!(requests[4], json!({"jsonrpc":"2.0", "id":4, "method":"ping"}));
        }
    }

    #[test]
    fn mcp_reports_a_process_exit_between_requests() {
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::new()),
            writes: Arc::new(Mutex::new(Vec::new())),
            running: false,
        });
        active.ready = true;
        let handle = ActiveServiceHandle::new(active);
        assert!(!handle.current_snapshot().ready);
        assert!(!handle.service.try_lock().unwrap().ready);
    }

    /// A completed call may be the last line of a process that has already exited.
    #[tokio::test]
    async fn mcp_exit_drains_the_matching_response_without_reissuing_the_call() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::from([
                Some(json!({"method": "notifications/message"}).to_string()),
                Some(json!({"id": 8, "result":"other"}).to_string()),
                Some(json!({"id": 7, "result":"tail"}).to_string()),
            ])),
            writes: writes.clone(),
            running: false,
        });
        active.ready = true;
        let reply = readJsonResponse(&mut active, 7, 1000).await.unwrap();
        assert_eq!(reply["result"], "tail");
        assert!(!active.ready);
        assert!(writes.lock().unwrap().is_empty());
    }

    #[test]
    fn mcp_completed_response_requires_original_session_even_if_a_replacement_has_the_same_tools() {
        let bridge = MCPBridge::getInstance(&testOwnerContext());
        let name = "single-use";
        let install = || {
            let mut service = activeProcess(ScriptedProcess {
                responses: Mutex::new(VecDeque::new()),
                writes: Arc::new(Mutex::new(Vec::new())),
                running: true,
            });
            service.ready = true;
            service.tools = vec![json!({"name": "read"})];
            let handle = Arc::new(ActiveServiceHandle::new(service));
            bridge.update(|state| state.active.insert(name.into(), handle.clone()));
            handle
        };
        let handle = install();
        let (started, tools) = bridge.active_tool_catalog(name, None).unwrap();
        {
            let mut service = handle.service.try_lock().unwrap();
            service.ready = false;
            handle.publish(&service);
        }
        assert!(bridge.active_tool_catalog(name, None).is_none());
        assert_eq!(bridge.active_tool_catalog(name, Some(&started)).unwrap().1, tools);
        bridge.unspawnMcpService(name);
        bridge.cacheTools(name.into(), tools.clone());
        assert!(bridge.active_tool_catalog(name, Some(&started)).is_none());
        let _replacement = install();
        assert_eq!(bridge.active_tool_catalog(name, None).unwrap().1, tools);
        assert!(bridge.active_tool_catalog(name, Some(&started)).is_none());
    }

    /// Preserves exit diagnostics and fails immediately after stdout closes.
    #[tokio::test]
    async fn exitedProcessFailsOnFirstEmptyRead() {
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::from([None])),
            writes: Arc::new(Mutex::new(Vec::new())),
            running: false,
        });
        active.ready = true;
        assert_eq!(
            readJsonResponse(&mut active, 7, 180_000).await.unwrap_err(),
            "MCP process exited before response 7. scripted stderr"
        );
        assert!(!active.ready);
        assert_eq!(active.logs, "scripted stderr");
    }

    /// Drops the oldest whole records once a service log exceeds its in-memory cap.
    #[test]
    fn serviceLogEvictsOldestRecordsPastCap() {
        let mut logs = String::new();
        let line = "x".repeat(1024);
        for index in 0..400 {
            append_service_log(&mut logs, &format!("record {index} {line}\n"));
        }
        assert!(logs.len() > KEEP_SERVICE_LOG_BYTES, "roughly half the cap is kept");
        assert!(logs.len() <= MAX_SERVICE_LOG_BYTES + 2 * 1024);
        assert!(!logs.contains("record 0 "), "oldest records must be evicted");
        assert!(logs.contains("record 399 "), "newest records must survive");
        assert!(
            logs.lines().next().unwrap().starts_with("record "),
            "eviction keeps whole records only"
        );
    }

    /// Drains a boundary-free oversized service log instead of keeping a partial record.
    #[test]
    fn serviceLogWithoutRecordBoundariesDrainsToEmpty() {
        let mut logs = "y".repeat(MAX_SERVICE_LOG_BYTES + 1);
        trim_service_log(&mut logs);
        assert!(logs.is_empty());
    }

    /// Verifies discovery, pagination and call identity on one stateless stdio process.
    #[tokio::test]
    async fn statelessStdioRequestsAreSelfContained() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let replies = [
            json!({"supportedVersions":[STATELESS_VERSION], "capabilities":{"tools":{}}}),
            json!({"tools":[], "nextCursor":"next"}),
            json!({"tools":[{"name":"echo"}]}),
            json!({"content":[{"type":"text","text":"hello"}]}),
            json!({"resultType":"input_required"}),
        ];
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(
                replies
                    .into_iter()
                    .enumerate()
                    .map(|(index, mut result)| {
                        if result.get("resultType").is_none() {
                            result["resultType"] = json!("complete");
                        }
                        Some(json!({"jsonrpc":"2.0","id":index + 1,"result":result}).to_string())
                    })
                    .collect(),
            ),
            writes: writes.clone(),
            running: true,
        });
        initializeService(&mut active, &StartupDeadline::new(testScheduler(), 1000).unwrap())
            .await
            .unwrap();
        assert!(active.ready);
        assert_eq!(active.tools[0]["name"], "echo");
        let args = json!({"_meta":"user argument","text":"hello"});
        let result = callMcpTool(&mut active, "echo", args.clone(), 1000)
            .await
            .unwrap();
        assert_eq!(result["content"][0]["text"], "hello");
        assert!(callMcpTool(&mut active, "echo", json!({}), 1000)
            .await
            .unwrap_err()
            .contains("input_required"));
        let requests: Vec<Value> = writes
            .lock()
            .unwrap()
            .iter()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(requests.len(), 5);
        for (request, method) in requests.iter().zip([
            "server/discover",
            "tools/list",
            "tools/list",
            "tools/call",
            "tools/call",
        ]) {
            assert_eq!(request["method"], method);
            let meta = &request["params"]["_meta"];
            assert_eq!(meta["io.modelcontextprotocol/protocolVersion"], "2026-07-28");
            assert_eq!(meta["io.modelcontextprotocol/clientInfo"]["name"], "operit2");
            assert_eq!(meta["io.modelcontextprotocol/clientCapabilities"], json!({}));
        }
        assert_eq!(requests[2]["params"]["cursor"], "next");
        assert_eq!(requests[3]["params"]["arguments"], args);
    }

    /// Stops before listing tools when discovery advertises no compatible revision.
    #[tokio::test]
    async fn statelessDiscoveryRequiresSupportedVersion() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let response = json!({"id":1,"result":{
            "resultType":"complete","supportedVersions":["2030-01-01"],"capabilities":{"tools":{}}
        }});
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::from([Some(response.to_string())])),
            writes: writes.clone(),
            running: true,
        });
        let deadline = StartupDeadline::new(testScheduler(), 1000).unwrap();
        let error = initializeService(&mut active, &deadline).await.unwrap_err();
        assert!(error.contains(STATELESS_VERSION));
        assert!(!active.ready);
        assert_eq!(writes.lock().unwrap().len(), 1);
    }

    /// Old stdio servers may reject uninitialized requests with different error codes.
    #[tokio::test]
    async fn legacyStdioNegotiatesOnceBeforeListingTools() {
        for code in [-32601, -32602, -32002] {
            let writes = Arc::new(Mutex::new(Vec::new()));
            let mut active = activeProcess(ScriptedProcess {
                responses: Mutex::new(VecDeque::from([
                    Some(json!({"id":1,"error":{"code":code,"message":"not initialized"}}).to_string()),
                    Some(json!({"id":2,"result":{"protocolVersion":"2024-11-05"}}).to_string()),
                    Some(json!({"id":3,"result":{"tools":[]}}).to_string()),
                ])),
                writes: writes.clone(),
                running: true,
            });
            initializeService(&mut active, &StartupDeadline::new(testScheduler(), 1000).unwrap()).await.unwrap();
            assert!(active.ready && !active.stateless);
            let requests: Vec<Value> = writes.lock().unwrap().iter()
                .map(|line| serde_json::from_str(line).unwrap()).collect();
            assert_eq!(requests.len(), 4);
            assert_eq!(requests[0]["method"], "server/discover");
            assert_eq!(requests[1]["method"], "initialize");
            assert_eq!(requests[2]["method"], "notifications/initialized");
            assert_eq!(requests[3]["method"], "tools/list");
            assert_eq!(requests[3]["params"], json!({}));
        }
    }

    /// A silent legacy process gets a bounded probe and keeps its startup budget.
    #[tokio::test]
    async fn silentStdioProbeLeavesTimeForInitialization() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::from(vec![None; 128])),
            writes: writes.clone(),
            running: true,
        });
        let deadline = StartupDeadline::new(testScheduler(), 1000).unwrap();
        assert!(!discoverProtocol(&mut active, &deadline).await.unwrap());
        assert!(deadline.remainingMs().is_ok());
        assert_eq!(writes.lock().unwrap().len(), 1);
    }

    /// Prevents a timeout-shaped server error from executing a side-effecting tool twice.
    #[tokio::test]
    async fn timeoutErrorDoesNotReplayToolCall() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let serverError = json!({ "code": -32000, "message": "timeout after side effect" });
        let mut active = activeProcess(ScriptedProcess {
            responses: Mutex::new(VecDeque::from([Some(
                json!({
                    "jsonrpc": "2.0", "id": 1, "error": serverError.clone()
                })
                .to_string(),
            )])),
            writes: writes.clone(),
            running: true,
        });
        active.ready = true;
        let context = testOwnerContext().withHostRuntimeTaskSchedulerHost(testScheduler());
        let bridge = MCPBridge::getInstance(&context);
        let name = format!("test-no-replay-{}", uuid::Uuid::new_v4());
        bridge.registerMcpService(
            name.clone(),
            "node".to_string(),
            Vec::new(),
            Some("test".to_string()),
            BTreeMap::new(),
            None,
        );
        let handle = Arc::new(ActiveServiceHandle::new(active));
        bridge.update(|state| state.active.insert(name.clone(), handle.clone()));
        let client = MCPBridgeClient::new(context, name.clone());
        let response = client
            .callTool("write_file", json!({"path": "test.txt"}))
            .await;
        bridge.unregisterMcpService(&name);
        assert_eq!(response["success"], false);
        assert_eq!(response["error"]["message"], serverError.to_string());
        assert_eq!(writes.lock().unwrap().len(), 1);
    }

    /// Passes every configured command through to the host command resolver
    /// verbatim, so native stdio MCP servers start without an allowlist.
    #[test]
    fn commandsResolveThroughHostCommandResolverVerbatim() {
        let runtime =
            resolveMcpRuntimeCommand("wordcraft-cli", &["mcp".to_string()]).unwrap();
        assert_eq!(runtime.program, ManagedRuntimeProgram::Command("wordcraft-cli".into()));
        assert_eq!(runtime.executablePath, None);
        assert_eq!(runtime.args, vec!["mcp".to_string()]);

        let runtime = resolveMcpRuntimeCommand("node", &["server.js".to_string()]).unwrap();
        assert_eq!(runtime.program, ManagedRuntimeProgram::Command("node".into()));
        assert_eq!(runtime.executablePath, None);

        let runtime = resolveMcpRuntimeCommand(
            "npx",
            &["-y".to_string(), "pkg".to_string()],
        )
        .unwrap();
        assert_eq!(runtime.program, ManagedRuntimeProgram::Command("npx".into()));
        assert_eq!(runtime.args, vec!["-y".to_string(), "pkg".to_string()]);

        let runtime = resolveMcpRuntimeCommand("uvx", &["ruff".to_string()]).unwrap();
        assert_eq!(runtime.program, ManagedRuntimeProgram::Command("uvx".into()));
        assert_eq!(runtime.args, vec!["ruff".to_string()]);
    }

    /// Passes explicit executable paths straight through for hosts that validate
    /// and launch them directly.
    #[test]
    fn explicitCommandPathsBypassPathLookup() {
        let runtime = resolveMcpRuntimeCommand(
            "/opt/tools/wordcraft-cli",
            &["mcp".to_string()],
        )
        .unwrap();
        assert_eq!(
            runtime.program,
            ManagedRuntimeProgram::Command("/opt/tools/wordcraft-cli".into())
        );
        assert_eq!(
            runtime.executablePath,
            Some("/opt/tools/wordcraft-cli".to_string())
        );
    }

    /// Rejects blank commands before they reach the host resolver.
    #[test]
    fn blankCommandsStayRejected() {
        assert!(resolveMcpRuntimeCommand("   ", &[]).is_err());
    }

    /// Auto-confirms npm-family install prompts so cold-cache npx startups do
    /// not hang a headless stdio server waiting on an invisible confirmation.
    #[test]
    fn runtimeEnvAutoConfirmsNpmInstallPrompts() {
        let service = RegisteredService {
            name: "test-env".to_string(),
            serviceType: "stdio".to_string(),
            command: "npx".to_string(),
            args: Vec::new(),
            cwd: None,
            endpoint: None,
            remoteTransport: None,
            bearerToken: None,
            headers: BTreeMap::new(),
            description: String::new(),
            env: BTreeMap::from([(
                "npm_config_yes".to_string(),
                "false".to_string(),
            )]),
            startupGate: Arc::new(tokio::sync::Mutex::new(())),
        };
        let env = buildRuntimeEnv(&service);
        assert_eq!(env["npm_config_yes"], "false");
        assert_eq!(env["npm_config_prefer_offline"], "true");

        let mut overrideService = service.clone();
        overrideService.env = BTreeMap::new();
        assert_eq!(buildRuntimeEnv(&overrideService)["npm_config_yes"], "true");
    }
}

#[cfg(test)]
#[path = "MCPBridgeRemoteTests.rs"]
mod remote_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
fn testScheduler() -> Arc<dyn HostRuntimeTaskSchedulerHost> {
    Arc::new(operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new())
}

#[cfg(test)]
async fn startRemoteServiceSession(
    httpHost: Arc<dyn HttpHost>,
    service: &RegisteredService,
    deadline: &StartupDeadline,
) -> Result<ActiveService, String> {
    let mut active = createRemoteServiceSession(httpHost, service, deadline)?;
    initializeRemoteService(&mut active, deadline).await?;
    Ok(active)
}
