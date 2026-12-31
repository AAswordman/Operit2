//! Reports an executing poll that fails to yield, independently of its blocked executor.

use operit_host_api::anr::{self, Operation};
use operit_host_api::{HostError, HostResult, HostRuntimeAsyncTask, HostRuntimeTaskSchedulerHost};
use std::{
    backtrace::Backtrace,
    collections::HashMap,
    future::Future,
    panic::Location,
    pin::Pin,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
    task::{Context, Poll},
    thread::ThreadId,
    time::Instant,
};

const ANR_THRESHOLD_MS: u64 = 2_000;
const SAMPLE_INTERVAL_MS: u64 = 100;

static NEXT_POLL: AtomicUsize = AtomicUsize::new(1);

struct ActivePoll {
    id: usize,
    started: u64,
    thread: ThreadId,
    reported: bool,
}

struct TaskProgress {
    name: String,
    submitted: &'static Location<'static>,
    submission_stack: Backtrace,
    active: Mutex<Option<ActivePoll>>,
}

impl TaskProgress {
    /// Publishes an executing poll without retaining a lock while application code runs.
    fn enter(self: &Arc<Self>) -> PollGuard {
        let id = NEXT_POLL.fetch_add(1, Ordering::Relaxed);
        *self.active.lock().expect("task poll monitor mutex") = Some(ActivePoll {
            id,
            started: monotonicMillis(),
            thread: std::thread::current().id(),
            reported: false,
        });
        PollGuard(self.clone(), anr::PollScope::enter(id))
    }

    /// Claims one diagnostic per slow poll and optionally clears its execution state.
    fn sample(&self, now: u64, finished: bool, watches: &[Watch]) -> Option<String> {
        let mut active = self.active.lock().expect("task poll monitor mutex");
        let diagnostic = active.as_mut().and_then(|poll| {
            let elapsed = now.saturating_sub(poll.started);
            if poll.reported || elapsed < ANR_THRESHOLD_MS {
                return None;
            }
            poll.reported = true;
            Some((elapsed, poll.thread, poll.id))
        });
        if finished {
            *active = None;
        }
        drop(active);
        diagnostic.map(|(elapsed, thread, id)| {
            let phase = if finished { "returned" } else { "polling" };
            let mut text = format!("ANR task={} thread={thread:?} pollId={id} pollElapsedMs={elapsed} thresholdMs={ANR_THRESHOLD_MS} submittedAt={}", self.name, self.submitted);
            if let Some(op) = watches.iter().rev().filter_map(|w| w.operation.upgrade()).find(|op| op.in_poll(id)) {
                text.push_str(&format!(" active=[{}]", op.describe(Instant::now())));
            }
            let stack = self.submission_stack.to_string();
            let lines = stack.lines().take(32).collect::<Vec<_>>().join(" | ");
            text.push_str(&format!(" submissionStack=[{lines}] phase={phase}"));
            text
        })
    }
}

struct PollGuard(Arc<TaskProgress>, #[allow(dead_code)] anr::PollScope);

impl Drop for PollGuard {
    /// Clears Pending, Ready and unwinding polls; idle event waits are never classified as ANRs.
    fn drop(&mut self) {
        if let Some(message) = self.0.sample(monotonicMillis(), true, &[]) {
            operit_host_api::logHostError("HostRuntimeANR", &message);
        }
    }
}

pub(crate) struct MonitoredFuture<F: Future<Output = ()> + ?Sized> {
    source: Pin<Box<F>>,
    progress: Arc<TaskProgress>,
    profile: operit_host_api::profile::Span,
}

impl<F: Future<Output = ()> + ?Sized> Future for MonitoredFuture<F> {
    type Output = ();

    /// Times exactly one executor poll, including the task factory's synchronous work.
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        let _guard = this.progress.enter();
        this.profile.refresh_task(&this.progress.name, this.progress.submitted);
        let result = {
            let _entered = this.profile.enter();
            this.source.as_mut().poll(cx)
        };
        if result.is_ready() { this.profile.finish(true); }
        result
    }
}

/// Reads the Host clock shared with native scheduling and deadline diagnostics.
fn monotonicMillis() -> u64 {
    crate::NativeHostRuntimeTaskSchedulerHost
        .monotonicTimeMillis()
        .expect("native monotonic clock")
}

/// A weak registration never owns an application future or a database guard.
struct Watch {
    operation: Weak<Operation>,
    reported: Option<(usize, bool, Instant)>,
}

/// Samples finite asynchronous waits and synchronous stages independently of poll progress.
fn sample_operations(watches: &mut Vec<Watch>, now: Instant, mut emit: impl FnMut(String)) {
    let mut owners = HashMap::new();
    for watch in watches.iter() {
        if let Some(op) = watch.operation.upgrade().filter(|op| op.active()) {
            if let (Some(key), Some(_)) = (op.resource(), op.acquired()) {
                owners.insert(key, op);
            }
        }
    }
    watches.retain_mut(|watch| {
        let current = watch.operation.upgrade().filter(|op| op.active());
        if let Some((id, held, reported_at)) = watch.reported {
            if current
                .as_ref()
                .is_some_and(|op| op.acquired().is_some() == held)
            {
                return true;
            }
            let phase = if current.is_some() {
                "acquired"
            } else {
                "ended"
            };
            emit(format!(
                "id={id} phase={phase} sinceReportMs={}",
                now.saturating_duration_since(reported_at).as_millis()
            ));
            watch.reported = None;
        }
        let Some(op) = current else { return false };
        let held = op.acquired().is_some();
        if op.elapsed(now) < u128::from(ANR_THRESHOLD_MS) {
            return true;
        }
        let mut message = op.describe(now);
        if !held {
            if let Some(owner) = op
                .resource()
                .and_then(|id| owners.get(&id))
                .filter(|o| o.active())
            {
                message.push_str(&format!(
                    " ownerId={}\nowner={}\nownerStack={} ",
                    owner.id(),
                    owner.describe(now),
                    owner.entry_stack()
                ));
            }
        }
        message.push_str(&format!("\nentryStack={}", op.entry_stack()));
        watch.reported = Some((op.id(), held, now));
        emit(message);
        true
    });
}

/// Starts one independent observer for monitored native coordination and blocking tasks.
fn registry() -> HostResult<&'static Arc<Mutex<Vec<Weak<TaskProgress>>>>> {
    type Registry = Arc<Mutex<Vec<Weak<TaskProgress>>>>;
    static REGISTRY: OnceLock<Result<Registry, String>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| {
            let registry: Registry = Arc::new(Mutex::new(Vec::new()));
            let observed = registry.clone();
            let (publish, mut incoming) = tokio::sync::mpsc::channel(8192);
            static DROPPED: AtomicUsize = AtomicUsize::new(0);
            crate::runtime_task_scheduler::scheduleObserver(async move {
                let mut watches = Vec::new();
                loop {
                    // A busy producer must not starve the existing poll watchdog.
                    for _ in 0..incoming.len() {
                        let Ok(operation) = incoming.try_recv() else {
                            break;
                        };
                        watches.push(Watch {
                            operation,
                            reported: None,
                        });
                    }
                    let dropped = DROPPED.swap(0, Ordering::Relaxed);
                    if dropped != 0 {
                        operit_host_api::logHostError(
                            "HostOperationANR",
                            &format!("droppedRegistrations={dropped}"),
                        );
                    }
                    let tasks = {
                        let mut entries = observed.lock().expect("task monitor registry mutex");
                        let tasks: Vec<_> = entries.iter().filter_map(Weak::upgrade).collect();
                        entries.retain(|entry| entry.strong_count() != 0);
                        tasks
                    };
                    let now = monotonicMillis();
                    for task in tasks {
                        if let Some(message) = task.sample(now, false, &watches) {
                            operit_host_api::logHostError("HostRuntimeANR", &message);
                        }
                    }
                    sample_operations(&mut watches, Instant::now(), |message| {
                        operit_host_api::logHostError("HostOperationANR", &message);
                    });
                    crate::NativeHostRuntimeTaskSchedulerHost
                        .waitForHostRuntimeDelay(SAMPLE_INTERVAL_MS)
                        .await
                        .expect("Host observer timer remains available");
                }
            })
            .map_err(|error| error.to_string())?;
            anr::install(move |operation| {
                if publish.try_send(operation).is_err() {
                    DROPPED.fetch_add(1, Ordering::Relaxed);
                }
            });
            Ok(registry)
        })
        .as_ref()
        .map_err(|error| HostError::new(format!("start task ANR monitor failed: {error}")))
}

/// Keeps synchronous host work off LocalSet threads while retaining its admission until completion.
#[track_caller]
pub(crate) fn blockingTask(
    name: &str,
    task: operit_host_api::HostRuntimeTask,
) -> HostResult<HostRuntimeAsyncTask> {
    let progress = register(name)?;
    let mut profile = operit_host_api::profile::Span::new("task", name, None);
    Ok(Box::new(move || Box::pin(async move {
        let result = tokio::task::spawn_blocking(move || {
            let _guard = progress.enter();
            profile.refresh_task(&progress.name, progress.submitted);
            {
                let _entered = profile.enter();
                task();
            }
            profile.finish(true);
        }).await;
        if let Err(error) = result {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
        }
    })))
}

/// Registers a named task without moving its thread-affine future between executors.
#[track_caller]
pub(crate) fn monitorTask(
    name: &str,
    task: HostRuntimeAsyncTask,
) -> HostResult<HostRuntimeAsyncTask> {
    let progress = register(name)?;
    let profile = operit_host_api::profile::Span::new("task", name, None);
    Ok(Box::new(move || {
        Box::pin(MonitoredFuture {
            source: Box::pin(async move { task().await }),
            progress, profile,
        })
    }))
}

/// Registers either affine or movable execution using the same observer and poll guard.
#[track_caller]
pub(crate) fn monitorFuture<F: Future<Output = ()> + ?Sized>(
    name: &str,
    source: Pin<Box<F>>,
) -> HostResult<Pin<Box<MonitoredFuture<F>>>> {
    Ok(Box::pin(MonitoredFuture {
        source,
        progress: register(name)?,
        profile: operit_host_api::profile::Span::new("task", name, None),
    }))
}

/// Shares registration without constructing affine futures on the submitting thread.
#[track_caller]
fn register(name: &str) -> HostResult<Arc<TaskProgress>> {
    let progress = Arc::new(TaskProgress {
        name: name.into(),
        // Capture on the submitter, never on the unrelated observer thread.
        submitted: Location::caller(),
        submission_stack: Backtrace::force_capture(),
        active: Mutex::new(None),
    });
    registry()?
        .lock()
        .expect("task monitor registry mutex")
        .push(Arc::downgrade(&progress));
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Constructs an executing poll with a deterministic Host-clock timestamp.
    fn executing(started: u64) -> TaskProgress {
        TaskProgress {
            name: "test-watch".into(),
            submitted: Location::caller(),
            submission_stack: Backtrace::force_capture(),
            active: Mutex::new(Some(ActivePoll {
                id: 1,
                started,
                thread: std::thread::current().id(),
                reported: false,
            })),
        }
    }

    /// Reports a blocked poll at the threshold before it returns, once per poll.
    #[test]
    fn reports_an_executing_poll_once_at_two_seconds() {
        let task = executing(10);
        assert!(task.sample(2_009, false, &[]).is_none());
        let message = task.sample(2_010, false, &[]).unwrap();
        assert!(message.starts_with("ANR task=test-watch "));
        assert!(message.ends_with("phase=polling"));
        assert!(message.contains(&format!("submittedAt={}", file!())));
        assert!(message.contains("submissionStack=["));
        assert!(task.sample(4_010, false, &[]).is_none());
        assert!(task.sample(4_010, true, &[]).is_none());
        assert!(task.active.lock().unwrap().is_none());
    }

    /// Idle subscriptions never report an ANR, and a later poll starts a fresh interval.
    #[test]
    fn pending_waits_do_not_accumulate_execution_time() {
        let task = executing(10);
        assert!(task.sample(11, true, &[]).is_none());
        assert!(task.sample(100_000, false, &[]).is_none());
        *task.active.lock().unwrap() = executing(100_000).active.into_inner().unwrap();
        assert!(task.sample(100_001, true, &[]).is_none());
    }

    /// A slow poll returning between observer samples still produces a diagnostic.
    #[test]
    fn reports_a_slow_return_without_waiting_for_an_observer_tick() {
        let task = executing(10);
        assert!(task
            .sample(2_010, true, &[])
            .unwrap()
            .ends_with("phase=returned"));
        assert!(task.sample(5_000, false, &[]).is_none());
    }
}
