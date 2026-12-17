//! Bounded admin-only history. The forwarding loop only increments atomic counters.
use super::{Registry, Relay};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    net::SocketAddr,
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const EVENTS: usize = 500;
const SAMPLES: usize = 61;

/// Returns Unix milliseconds for display, never for lease expiry.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before epoch")
        .as_millis() as u64
}

#[derive(Default)]
pub struct Meter {
    pub outbound: AtomicU64,
    pub inbound: AtomicU64,
}

impl Meter {
    /// Counts each delivered payload once in the caller's direction.
    fn bytes(&self) -> [u64; 2] {
        [self.outbound.load(Relaxed), self.inbound.load(Relaxed)]
    }
}

#[derive(Clone, Serialize)]
pub struct Session {
    pub id: u64,
    pub group: String,
    pub source: Option<SocketAddr>,
    pub peer: Option<SocketAddr>,
    pub device: Option<String>,
    pub node: Option<String>,
    pub mode: &'static str,
    pub since: u64,
    pub attempts: Vec<&'static str>,
    #[serde(skip)]
    pub meter: Arc<Meter>,
}

#[derive(Default)]
pub struct Monitor {
    pub enabled: bool,
    paths: BTreeMap<&'static str,u64>,
    next: u64,
    sequence: u64,
    live: BTreeMap<u64, Session>,
    events: VecDeque<Value>,
    completed: [u64; 2],
    recent: BTreeMap<String, (u64, [u64; 2])>,
    samples: VecDeque<Value>,
    pub started: u64,
    pub denied: u64,
}

impl Monitor {
    /// Retains sanitized descriptors only, without requests, endpoints, tickets or credentials.
    pub fn event(&mut self, mut event: Value) {
        if !self.enabled {
            return;
        }
        if self.events.len() == EVENTS {
            self.events.pop_back();
        }
        self.sequence += 1;
        event["seq"] = json!(self.sequence);
        self.events.push_front(event);
    }

    /// Starts a receiver lease or pending call with its own tracking identity.
    pub fn open(
        &mut self,
        group: &str,
        source: Option<SocketAddr>,
        device: Option<&super::wire::DeviceIdentity>,
        mode: &'static str,
    ) -> u64 {
        if !self.enabled {
            return 0;
        }
        self.next += 1;
        let id = self.next;
        let row = Session {
            id,
            group: group.to_owned(),
            source,
            peer: None,
            mode,
            since: now(),
            attempts: Vec::new(),
            device: device.map(|d| d.displayName.clone()),
            node: device.map(|d| d.nodeId.clone()),
            meter: Arc::default(),
        };
        self.event(json!({"at":row.since,"kind":"open","session":row}));
        self.live.insert(id, row);
        id
    }

    /// Count acknowledged decisions only. Neither endpoint supplies arbitrary labels.
    pub fn decision(&mut self, id: u64, code: &'static str, final_round: bool) {
        let Some(row) = self.live.get_mut(&id) else { return };
        if row.mode != "ice" || row.attempts.len() >= 2 { return; }
        row.attempts.push(code);
        let key = if code == "direct" {
            row.mode = "direct";
            if final_round { "reverse" } else { "first" }
        } else {
            if final_round || matches!(code,"legacyRelay" | "offerUnavailable" | "answerUnavailable") {
                row.mode = "relay";
                *self.paths.entry("relay").or_default() += 1;
            }
            code
        };
        *self.paths.entry(key).or_default() += 1;
        let event = json!({"at":now(),"kind":"path","session":row,"outcome":code});
        self.event(event);
    }

    /// Records only the protocol actually selected by the relay handshake.
    pub fn connected(&mut self, id: u64, peer: Option<SocketAddr>, mode: &'static str) -> Option<Arc<Meter>> {
        let row = self.live.get_mut(&id)?;
        row.peer = peer;
        row.mode = mode;
        let meter = row.meter.clone();
        let event = json!({"at":now(),"kind":"connected","session":row});
        self.event(event);
        Some(meter)
    }

    /// Finalizes a flow once, preserving totals after the receiver disconnects.
    pub fn close(&mut self, id: u64, reason: Option<&str>) {
        let Some(row) = self.live.remove(&id) else { return };
        let bytes = row.meter.bytes();
        let at = now();
        let summary = self.recent.entry(row.group.clone()).or_default();
        summary.0 = at;
        for i in 0..2 {
            self.completed[i] += bytes[i];
            summary.1[i] += bytes[i];
        }
        if self.recent.len() > super::MAX_GROUPS {
            let oldest = self
                .recent
                .iter()
                .min_by_key(|(_, (time, _))| time)
                .unwrap()
                .0
                .clone();
            self.recent.remove(&oldest);
        }
        self.event(json!({"at":at,"kind":"close","session":row,"bytes":bytes,"reason":reason}));
    }

    /// Sums completed and open flows under the same registry snapshot.
    fn total(&self) -> [u64; 2] {
        let mut bytes = self.completed;
        for session in self.live.values() {
            let delta = session.meter.bytes();
            bytes[0] += delta[0];
            bytes[1] += delta[1];
        }
        bytes
    }

    /// Copies bounded telemetry independently of the public discovery directory.
    pub fn details(&self) -> Value {
        let sessions: Vec<_> = self
            .live
            .values()
            .map(|s| json!({"session":s,"bytes":s.meter.bytes()}))
            .collect();
        json!({"version":env!("CARGO_PKG_VERSION"),"started":self.started,"at":now(),"bytes":self.total(),
            "paths":self.paths,"sessions":sessions,"events":self.events,"samples":self.samples,"denied":self.denied,
            "completed":self.recent})
    }
}

impl Relay {
    /// Samples once per deployment even when no operator has the page open.
    pub async fn sample_traffic(&self) {
        let mut clock = tokio::time::interval(Duration::from_secs(10));
        clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            clock.tick().await;
            let mut registry = self.registry.lock().await;
            let Registry { monitor, .. } = &mut *registry;
            if monitor.samples.len() == SAMPLES {
                monitor.samples.pop_front();
            }
            monitor.samples.push_back(json!({"at":now(),"bytes":monitor.total(),"sockets":super::MAX_SOCKETS - self.sockets.available_permits()}));
        }
    }
}
