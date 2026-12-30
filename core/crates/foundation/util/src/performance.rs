//! Process-local release profiler. Hot paths publish bounded observations without waiting for readers.
use arc_swap::ArcSwapOption;
use operit_host_api::{
    profile::{self, Observation},
    HostRuntimeTaskSchedulerHost,
    TimeUtils::currentTimeMillis,
};
use operit_host_api::{
    AtomicCounter::AtomicU64, RuntimeStorageHost, RuntimeStorageLayout::RUNTIME_PROFILER_HEARTBEAT,
};
use serde_json::{json, Value};
use std::{
    backtrace::{Backtrace, BacktraceStatus},
    cell::Cell,
    collections::{HashMap, VecDeque},
    panic::Location,
    sync::{
        atomic::{
            AtomicUsize,
            Ordering::{Acquire, Relaxed, Release},
        },
        Arc, OnceLock, Weak,
    },
};
use tokio::sync::Mutex;

const INTERVAL_MS: u64 = 1000;
const SAMPLES: usize = 900;
const ACTIVE_LIMIT: usize = 512;
const HISTORY: usize = 1024;
const STACK_BUDGET: usize = 24;
static GENERATION: AtomicUsize = AtomicUsize::new(1);
static ACTIVE: ArcSwapOption<Session> = ArcSwapOption::const_empty();
static STOPPED: Mutex<Option<Value>> = Mutex::const_new(None);
static STARTED: OnceLock<i64> = OnceLock::new();
static LIFETIME: ArcSwapOption<Lifetime> = ArcSwapOption::const_empty();
thread_local! { static PARENT: Cell<usize> = const { Cell::new(0) }; }

#[derive(Clone, Default)]
struct Lifetime {
    visible: Option<bool>,
    events: VecDeque<Value>,
}

/// Records Core creation independently of recording and of individual command handles.
pub fn core_started() {
    STARTED.get_or_init(currentTimeMillis);
}

/// Records normalized owner lifecycle events even before the settings page is opened.
pub fn lifecycle(name: &str, at: u64) {
    LIFETIME.rcu(|previous| {
        let mut life = previous.as_deref().cloned().unwrap_or_default();
        match name {
            "visible" => life.visible = Some(true),
            "hidden" => life.visible = Some(false),
            _ => {}
        }
        if life.events.len() == 96 {
            life.events.pop_front();
        }
        life.events.push_back(json!({"name": name, "atMs": at}));
        Some(Arc::new(life))
    });
}

/// Returns the visibility last reported by the owner, independent of focus changes.
fn visible() -> Option<bool> {
    LIFETIME.load().as_ref().and_then(|s| s.visible)
}

/// Adds process history to the live response. The stopped report retains its original time.
fn describe_lifetime(report: &mut Value) {
    report["coreStartedMs"] = json!(STARTED.get());
    report["nowMs"] = json!(currentTimeMillis());
    report["visible"] = json!(visible());
    report["lifecycle"] = json!(LIFETIME.load().as_ref().map(|life| &life.events));
}

struct Session {
    generation: usize,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    storage: Arc<dyn RuntimeStorageHost>,
    started_ms: i64,
    origin_us: u64,
    deep: bool,
    stack_budget: AtomicUsize,
    next: AtomicUsize,
    dropped: AtomicUsize,
    completed: AtomicUsize,
    live: Box<[ArcSwapOption<Call>]>,
    recent: Box<[ArcSwapOption<Call>]>,
    data: Mutex<Measurements>,
}

#[derive(Default)]
struct Measurements {
    samples: VecDeque<Value>,
    count: usize,
    previous: Option<(u64, u64)>,
    previous_threads: HashMap<u64, (u64, u64)>,
    threads: Vec<Value>,
    threads_at: Option<i64>,
    marks: VecDeque<i64>,
    error: Option<String>,
}

struct Call {
    session: Weak<Session>,
    id: usize,
    slot: usize,
    parent: usize,
    kind: &'static str,
    name: String,
    package: Option<String>,
    site: &'static Location<'static>,
    stack: Option<Backtrace>,
    start: u64,
    tid: AtomicU64,
    first_poll: AtomicU64,
    polling: AtomicU64,
    polls: AtomicUsize,
    busy: AtomicU64,
    longest: AtomicU64,
    end: OnceLock<(u64, &'static str)>,
}

/// Keeps only human-readable identifiers. No request, script, arguments, errors or results are copied.
fn label(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(120).collect()
}

/// Reserves a free in-flight slot without evicting long-running work under load.
fn begin(
    generation: usize,
    kind: &'static str,
    name: &str,
    package: Option<&str>,
    site: &'static Location<'static>,
) -> Option<Arc<dyn Observation>> {
    let session = ACTIVE.load_full()?;
    if session.generation != generation {
        return None;
    }
    let id = session.next.fetch_add(1, Relaxed);
    for offset in 0..ACTIVE_LIMIT {
        let slot = (id + offset) % ACTIVE_LIMIT;
        if session.live[slot].load().is_some() {
            continue;
        }
        let stack = (session.deep
            && kind != "lock"
            && session
                .stack_budget
                .fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1))
                .is_ok())
        .then(Backtrace::force_capture)
        .filter(|trace| trace.status() == BacktraceStatus::Captured);
        let call = Arc::new(Call {
            session: Arc::downgrade(&session),
            id,
            slot,
            parent: PARENT.get(),
            kind,
            name: label(name),
            package: package.map(label),
            site,
            stack,
            start: session.now()?,
            tid: AtomicU64::new(0),
            first_poll: AtomicU64::new(0),
            polling: AtomicU64::new(0),
            polls: AtomicUsize::new(0),
            busy: AtomicU64::new(0),
            longest: AtomicU64::new(0),
            end: OnceLock::new(),
        });
        if session.live[slot]
            .compare_and_swap(&None::<Arc<Call>>, Some(call.clone()))
            .is_none()
        {
            return Some(call);
        }
    }
    session.dropped.fetch_add(1, Relaxed);
    None
}

impl Observation for Call {
    /// A suspended task has no executing thread. Update the last worker on every poll.
    fn enter(&self) -> usize {
        if let Some(session) = self.session.upgrade() {
            if let Some(now) = session.now() {
                self.tid.store(
                    session.scheduler.performanceThreadId().unwrap_or(0),
                    Relaxed,
                );
                if self.polls.fetch_add(1, Relaxed) == 0 {
                    self.first_poll.store(now + 1, Relaxed);
                }
                self.polling.store(now + 1, Release);
            }
        }
        PARENT.replace(self.id)
    }

    /// Accounts only time spent in a poll, excluding sleeps, I/O and executor queueing.
    fn leave(&self, previous: usize) {
        PARENT.set(previous);
        let entered = self.polling.load(Acquire);
        self.polling.store(0, Release);
        if entered == 0 {
            return;
        }
        if let Some(now) = self.session.upgrade().and_then(|s| s.now()) {
            let elapsed = now.saturating_sub(entered - 1);
            self.busy.fetch_add(elapsed, Relaxed);
            self.longest
                .store(self.longest.load(Relaxed).max(elapsed), Relaxed);
        }
    }

    /// Transfers one completed call to the circular history, releasing its live slot.
    fn close(&self, outcome: &'static str) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let call = session.live[self.slot].swap(None);
        let Some(now) = session.now() else {
            session.dropped.fetch_add(1, Relaxed);
            return;
        };
        let _ = self.end.set((now, outcome));
        let index = session.completed.fetch_add(1, Relaxed) % HISTORY;
        session.recent[index].store(call);
    }
}

impl Call {
    /// Resolves native symbols only for an explicit deep report, away from task execution.
    fn report(&self, now: u64, stack_budget: &mut usize) -> Value {
        let entered = self.polling.load(Acquire);
        let first = self.first_poll.load(Relaxed);
        let (end, phase) = match self.end.get() {
            Some(pair) => *pair,
            None => (
                now,
                if self.kind == "lock" {
                    "waiting"
                } else if entered > 0 {
                    "running"
                } else if first == 0 {
                    "queued"
                } else {
                    "pending"
                },
            ),
        };
        let current = if entered > 0 {
            end.saturating_sub(entered - 1)
        } else {
            0
        };
        let tid = self.tid.load(Relaxed);
        let mut row = json!({
            "id": self.id, "parent": self.parent, "kind": self.kind, "name": self.name, "package": self.package,
            "site": format!("{}:{}", self.site.file(), self.site.line()), "state": phase,
            "tid": (tid != 0).then_some(tid), "startUs": self.start, "durationUs": end.saturating_sub(self.start),
            "polls": self.polls.load(Relaxed), "busyUs": self.busy.load(Relaxed) + current,
            "maxPollUs": self.longest.load(Relaxed).max(current),
            "queueUs": first.checked_sub(1).map(|time| time.saturating_sub(self.start)),
        });
        if let Some(stack) = &self.stack {
            if *stack_budget > 0 {
                *stack_budget -= 1;
                row["stack"] = Value::String(
                    stack
                        .to_string()
                        .lines()
                        .take(36)
                        .collect::<Vec<_>>()
                        .join("\n")
                        .chars()
                        .take(4096)
                        .collect(),
                );
            }
        }
        row
    }
}

/// Converts differences in cumulative counters to one-core percentages. The first reading has no rate.
fn rate(previous: Option<(u64, u64)>, now: u64, cpu: u64) -> Option<f64> {
    let (last, used) = previous?;
    let duration = now.checked_sub(last)?;
    if duration == 0 {
        return None;
    }
    Some((cpu.checked_sub(used)? as f64 * 1000.0 / duration as f64).round() / 10.0)
}

impl Session {
    /// Creates bounded retention before admitting any instrumentation.
    fn new(
        scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
        storage: Arc<dyn RuntimeStorageHost>,
        deep: bool,
    ) -> Result<Arc<Self>, String> {
        let origin_us = scheduler.performanceMicros().map_err(|e| e.to_string())?;
        let slots = |n| (0..n).map(|_| ArcSwapOption::empty()).collect::<Box<[_]>>();
        Ok(Arc::new(Self {
            generation: GENERATION.fetch_add(1, Relaxed),
            scheduler,
            storage,
            deep,
            origin_us,
            started_ms: currentTimeMillis(),
            stack_budget: AtomicUsize::new(STACK_BUDGET),
            next: AtomicUsize::new(1),
            dropped: AtomicUsize::new(0),
            completed: AtomicUsize::new(0),
            live: slots(ACTIVE_LIMIT),
            recent: slots(HISTORY),
            data: Mutex::new(Measurements::default()),
        }))
    }

    /// Uses session-relative microseconds for comparisons and wall time only for correlation.
    fn now(&self) -> Option<u64> {
        Some(
            self.scheduler
                .performanceMicros()
                .ok()?
                .saturating_sub(self.origin_us),
        )
    }

    /// Records a heartbeat even when an OS counter is unavailable or the process has resumed after suspension.
    async fn tick(&self, threads: bool, periodic: bool) {
        let mut data = self.data.lock().await;
        if periodic && !self.is_current() {
            return;
        }
        let at = currentTimeMillis();
        let mut point = json!({"atMs":at, "visible":visible()});
        let result = self.scheduler.performanceMicros().and_then(|time| {
            self.scheduler
                .performanceSample(threads)
                .map(|sample| (time, sample))
        });
        match result {
            Ok((time, sample)) => {
                point["pid"] = json!(sample.pid);
                point["rssBytes"] = json!(sample.rssBytes);
                point["wasmBytes"] = json!(sample.wasmBytes);
                point["cpuUs"] = json!(sample.cpuUs);
                if let Some(cpu) = sample.cpuUs {
                    point["cpu"] = json!(rate(data.previous, time, cpu));
                    data.previous = Some((time, cpu));
                }
                if threads {
                    let previous = std::mem::take(&mut data.previous_threads);
                    let mut rows = Vec::with_capacity(sample.threads.len());
                    for thread in sample.threads {
                        let mut row = json!(thread);
                        if let Some(cpu) = thread.cpuUs {
                            row["cpu"] = json!(rate(previous.get(&thread.tid).copied(), time, cpu));
                            data.previous_threads.insert(thread.tid, (time, cpu));
                        }
                        rows.push(row);
                    }
                    rows.sort_by(|a, b| b["cpu"].as_f64().partial_cmp(&a["cpu"].as_f64()).unwrap());
                    point["threadCount"] = json!(rows.len());
                    point["hotThreads"] = Value::Array(
                        rows.iter()
                            .filter(|r| r["cpu"].as_f64().is_some_and(|n| n > 0.0))
                            .take(5)
                            .cloned()
                            .collect(),
                    );
                    data.threads = rows;
                    data.threads_at = Some(at);
                }
            }
            Err(error) => point["error"] = json!(error.to_string()),
        }
        data.count += 1;
        if data.samples.len() == SAMPLES {
            data.samples.pop_front();
        }
        // Persist a tiny device-only breadcrumb. Never persist stacks, thread or package names.
        if !periodic || data.count % 15 == 0 {
            let beat = json!({"startedMs":self.started_ms, "atMs":at, "visible":point["visible"],
                "pid":point["pid"], "cpu":point["cpu"], "rssBytes":point["rssBytes"], "wasmBytes":point["wasmBytes"]});
            if let Err(error) = self
                .storage
                .writeBytesAtomically(RUNTIME_PROFILER_HEARTBEAT.path, beat.to_string().as_bytes())
            {
                data.error = Some(error.to_string());
            }
        }
        data.samples.push_back(point);
    }

    /// Prevents an old timer from writing into a new recording after a stop or clear.
    fn is_current(&self) -> bool {
        ACTIVE
            .load()
            .as_ref()
            .is_some_and(|s| s.generation == self.generation)
    }

    /// Samples independently of Flutter refreshes. A stopped session never holds a worker alive.
    async fn sample_loop(self: Arc<Self>) {
        loop {
            if let Err(error) = self.scheduler.waitForHostRuntimeDelay(INTERVAL_MS).await {
                self.data.lock().await.error = Some(error.to_string());
                return;
            }
            if !self.is_current() {
                return;
            }
            self.stack_budget.store(STACK_BUDGET, Release);
            self.tick(self.deep, true).await;
        }
    }

    /// Keeps automatic UI refreshes small and expands histories and stacks on explicit capture.
    async fn report(&self, full: bool, stacks: bool) -> Result<Value, String> {
        let now = self.now().ok_or("Profiler clock unavailable")?;
        let live = self
            .live
            .iter()
            .filter_map(|slot| slot.load_full())
            .collect::<Vec<_>>();
        let completed = self.completed.load(Acquire);
        let limit = if full { HISTORY } else { 80 };
        let recent = (completed.saturating_sub(limit)..completed)
            .rev()
            .filter_map(|i| self.recent[i % HISTORY].load_full());
        let mut stack_budget = if stacks { 32 } else { 0 };
        let mut seen = std::collections::HashSet::new();
        let calls = live
            .iter()
            .cloned()
            .chain(recent)
            .filter(|call| seen.insert(call.id))
            .map(|call| call.report(now, &mut stack_budget))
            .collect::<Vec<_>>();
        let data = self.data.lock().await;
        let keep = if full { SAMPLES } else { 90 };
        let samples = data
            .samples
            .iter()
            .skip(data.samples.len().saturating_sub(keep))
            .collect::<Vec<_>>();
        let mut report = json!({
            "version":1, "state":"recording", "id":self.generation, "startedMs":self.started_ms, "elapsedUs":now,
            "deep":self.deep, "intervalMs":INTERVAL_MS, "completed":completed, "active":live.len(),
            "dropped":self.dropped.load(Relaxed), "sampleCount":data.count, "samples":samples,
            "threads":data.threads, "threadsAtMs":data.threads_at, "marks":data.marks, "calls":calls, "error":data.error,
        });
        describe_lifetime(&mut report);
        Ok(report)
    }
}

/// Runs a profiler command against the process hosting the selected Core.
pub async fn command(
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    storage: Arc<dyn RuntimeStorageHost>,
    action: &str,
    deep: bool,
) -> Result<Value, String> {
    let mut stopped = STOPPED.lock().await;
    let active = ACTIVE.load_full();
    match action {
        "start" => {
            if active.is_some() {
                return Err("Recording already in progress".into());
            }
            let session = Session::new(scheduler, storage, deep)?;
            session.tick(true, false).await;
            let worker = session.clone();
            session
                .scheduler
                .scheduleHostRuntimeBlockingAsyncTask(
                    "performance-sampler",
                    Box::new(move || Box::pin(worker.sample_loop())),
                )
                .map_err(|e| e.to_string())?;
            *stopped = None;
            ACTIVE.store(Some(session.clone()));
            profile::enable(session.generation, begin);
            return session.report(false, false).await;
        }
        "clear" => {
            if active.is_some() {
                return Err("Stop the recording before clearing it".into());
            }
            let path = RUNTIME_PROFILER_HEARTBEAT.path;
            if storage.exists(path).map_err(|e| e.to_string())? {
                storage.delete(path, false).map_err(|e| e.to_string())?;
            }
            *stopped = None;
        }
        "stop" | "dump" | "mark" => {
            let session = active.ok_or("No active recording")?;
            if action == "mark" {
                let mut data = session.data.lock().await;
                if data.marks.len() == 64 {
                    data.marks.pop_front();
                }
                data.marks.push_back(currentTimeMillis());
                drop(data);
                return session.report(false, false).await;
            }
            session.tick(true, false).await;
            let mut report = session.report(true, true).await?;
            if action == "stop" {
                profile::disable();
                ACTIVE.store(None);
                report["state"] = json!("stopped");
                *stopped = Some(report.clone());
            }
            return Ok(report);
        }
        "status" | "snapshot" | "export" => {
            if let Some(session) = active {
                return session.report(action != "status", action == "export").await;
            }
            if let Some(report) = stopped.as_ref() {
                return Ok(report.clone());
            }
        }
        _ => return Err("Unknown profiler action".into()),
    }
    let mut report =
        json!({"version":1, "state":"idle", "samples":[], "threads":[], "calls":[], "marks":[]});
    describe_lifetime(&mut report);
    let path = RUNTIME_PROFILER_HEARTBEAT.path;
    if storage.exists(path).map_err(|e| e.to_string())? {
        let bytes = storage.readBytes(path).map_err(|e| e.to_string())?;
        report["lastHeartbeat"] = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;

    /// Exercises the actual host, task chain, lifecycle, rate math, stop and reset contracts.
    #[tokio::test]
    async fn release_capture() {
        let host: Arc<dyn HostRuntimeTaskSchedulerHost> =
            Arc::new(NativeHostRuntimeTaskSchedulerHost);
        let dir = tempfile::tempdir().unwrap();
        let storage: Arc<dyn RuntimeStorageHost> =
            Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
                dir.path().join("runtime"),
                dir.path().join("workspaces"),
            ));
        let run = |action| command(host.clone(), storage.clone(), action, true);
        core_started();
        lifecycle("hidden", currentTimeMillis() as u64);
        let first = run("start").await.unwrap();
        assert!(run("start").await.is_err());
        assert!(run("clear").await.is_err());
        assert_eq!(first["samples"][0]["visible"], false);
        assert!(first["samples"][0]["rssBytes"].as_u64().unwrap() > 0);
        assert!(first["samples"][0]["cpu"].is_null());
        assert_eq!(rate(Some((100, 1000)), 10100, 16000), Some(150.0));
        profile::Span::new("tool", "sample:work", Some("sample"))
            .track(
                async {
                    operit_host_api::anr::run("child", || ());
                    let dump = run("dump").await.unwrap();
                    let call = dump["calls"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|c| c["name"] == "sample:work")
                        .unwrap();
                    assert_eq!(call["state"], "running");
                    assert!(dump["threads"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|t| t["tid"] == call["tid"]));
                    assert!(dump["calls"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|c| c["name"] == "child" && c["parent"] == call["id"]));
                },
                |_| false,
            )
            .await;
        drop(profile::Span::new("plugin", "cancel", None));
        run("mark").await.unwrap();
        let final_report = run("stop").await.unwrap();
        assert_eq!(final_report["marks"].as_array().unwrap().len(), 1);
        let rows = final_report["calls"].as_array().unwrap();
        assert!(rows
            .iter()
            .any(|c| c["name"] == "sample:work" && c["state"] == "error"));
        assert!(rows
            .iter()
            .any(|c| c["name"] == "cancel" && c["state"] == "cancelled"));
        lifecycle("visible", currentTimeMillis() as u64);
        assert_eq!(run("export").await.unwrap(), final_report);
        *STOPPED.lock().await = None;
        let beat = run("status").await.unwrap();
        assert_eq!(
            beat["lastHeartbeat"]["atMs"],
            final_report["samples"].as_array().unwrap().last().unwrap()["atMs"]
        );
        assert_eq!(beat["lastHeartbeat"]["visible"], false);
        assert!(beat["lastHeartbeat"]["calls"].is_null());
        assert_eq!(run("clear").await.unwrap()["state"], "idle");
        assert!(!storage.exists(RUNTIME_PROFILER_HEARTBEAT.path).unwrap());
    }
}
