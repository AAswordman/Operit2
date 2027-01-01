//! Operation and lock lifetimes observed independently of executor polling.
use std::{
    backtrace::Backtrace,
    cell::{Cell, RefCell},
    collections::hash_map::RandomState,
    future::{poll_fn, Future},
    hash::BuildHasher,
    ops::{Deref, DerefMut},
    panic::Location,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, OnceLock, Weak,
    },
    thread::ThreadId,
    time::Instant,
};

type Publisher = Box<dyn Fn(Weak<Operation>) + Send + Sync>;
static PUBLISH: OnceLock<Publisher> = OnceLock::new();
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);
thread_local! {
    static POLL: Cell<usize> = const { Cell::new(0) };
    static CURRENT: RefCell<Option<Arc<Operation>>> = const { RefCell::new(None) };
}

/// Identifies one executor poll across nested synchronous calls, even on a reused worker.
pub struct PollScope(usize);
impl PollScope {
    /// Saves the outer poll during nested execution.
    pub fn enter(id: usize) -> Self {
        Self(POLL.replace(id))
    }
}
impl Drop for PollScope {
    /// Resets correlation before the worker takes another task.
    fn drop(&mut self) {
        POLL.set(self.0);
    }
}

/// Connects the native scheduler's single observer without requiring a timer per call.
pub fn install(publish: impl Fn(Weak<Operation>) + Send + Sync + 'static) {
    let _ = PUBLISH.set(Box::new(publish));
}

/// Carries the executing worker's entry stack and the logical parent across suspension.
pub struct Operation {
    id: usize,
    label: String,
    caller: &'static Location<'static>,
    thread: ThreadId,
    started: Instant,
    stack: Backtrace,
    parent: Option<Arc<Operation>>,
    resource: Option<u64>,
    acquired: OnceLock<Instant>,
    poll_id: AtomicUsize,
    polling: AtomicBool,
    closed: AtomicBool,
}

impl Operation {
    /// Captures only at operation boundaries, never on an observer tick or a repoll.
    #[track_caller]
    fn start(label: &str, resource: Option<u64>) -> Scope {
        let Some(publish) = PUBLISH.get() else {
            return Scope(None);
        };
        let operation = Arc::new(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            label: label
                .chars()
                .take(240)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect(),
            caller: Location::caller(),
            thread: std::thread::current().id(),
            started: Instant::now(),
            stack: Backtrace::force_capture(),
            parent: CURRENT.with(|slot| slot.borrow().clone()),
            resource,
            acquired: OnceLock::new(),
            poll_id: AtomicUsize::new(POLL.get()),
            polling: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        });
        publish(Arc::downgrade(&operation));
        Scope(Some(operation))
    }

    /// Returns the live operation identifier for correlation with the enclosing poll.
    pub fn id(&self) -> usize {
        self.id
    }

    /// Associates executing stages and synchronous lock acquisition with the live poll.
    pub fn in_poll(&self, id: usize) -> bool {
        self.active()
            && self.poll_id.load(Ordering::Acquire) == id
            && (self.polling.load(Ordering::Acquire) || self.resource.is_some())
    }

    /// Reports a lock's opaque identity without exposing a process address.
    pub fn resource(&self) -> Option<u64> {
        self.resource
    }

    /// Distinguishes acquisition from ownership, including suspended owners.
    pub fn acquired(&self) -> Option<Instant> {
        self.acquired.get().copied()
    }

    /// Children can retain parent metadata after cancellation, but never keep it active.
    pub fn active(&self) -> bool {
        !self.closed.load(Ordering::Acquire)
    }

    /// Measures the current phase independently from the time spent acquiring a lock.
    pub fn elapsed(&self, now: Instant) -> u128 {
        now.saturating_duration_since(self.acquired().unwrap_or(self.started))
            .as_millis()
    }

    /// Formats source locations even when native symbols are stripped in release packages.
    pub fn describe(&self, now: Instant) -> String {
        let phase = match (self.resource, self.acquired()) {
            (Some(_), Some(_)) => "holding",
            (Some(_), None) => "waiting",
            _ if self.polling.load(Ordering::Acquire) => "executing",
            _ => "pending",
        };
        let mut path = Vec::new();
        let mut frame = Some(self);
        while let Some(item) = frame {
            path.push(format!("{}#{}@{}", item.label, item.id, item.caller));
            frame = item.parent.as_deref();
        }
        let mut text = format!(
            "operation={} id={} phase={phase} elapsedMs={} entryThread={:?} path={}",
            self.label,
            self.id,
            self.elapsed(now),
            self.thread,
            path.join(" <- ")
        );
        if let Some(resource) = self.resource {
            text.push_str(&format!(" lockId={resource:x}"));
        }
        text
    }

    /// Resolves symbols only for a reported operation, on the diagnostic path.
    pub fn entry_stack(&self) -> String {
        self.stack
            .to_string()
            .lines()
            .take(40)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Ends monitoring when an operation completes, panics or is cancelled.
struct Scope(Option<Arc<Operation>>);
impl Drop for Scope {
    /// Marks completion even while the observer holds a snapshot.
    fn drop(&mut self) {
        if let Some(op) = &self.0 {
            op.closed.store(true, Ordering::Release);
        }
    }
}

struct Entered(Option<Arc<Operation>>);
impl Drop for Entered {
    /// Restores the previous branch before a sibling future can be polled.
    fn drop(&mut self) {
        if let Some(op) = CURRENT.replace(self.0.take()) {
            op.polling.store(false, Ordering::Release);
        }
    }
}
impl Scope {
    /// Limits thread-local ancestry to the synchronous part of each poll.
    fn enter(&self) -> Option<Entered> {
        let op = self.0.as_ref()?;
        op.poll_id.store(POLL.get(), Ordering::Release);
        op.polling.store(true, Ordering::Release);
        Some(Entered(CURRENT.replace(Some(op.clone()))))
    }
}

/// Observes finite futures without treating idle stream subscriptions as work.
#[track_caller]
pub fn observe<T>(label: &str, future: impl Future<Output = T>) -> impl Future<Output = T> {
    let scope = Operation::start(label, None);
    let profile = crate::profile::Span::new("core", label, None);
    // Pin before capture so nested ANR and profiling scopes only embed a pointer.
    let mut future = Box::pin(future);
    profile.track(async move {
        poll_fn(|cx| {
            let _entered = scope.enter();
            future.as_mut().poll(cx)
        })
        .await
    }, |_| true)
}

/// Records a synchronous stage, including work that never returns to the caller.
#[track_caller]
pub fn run<T>(label: &str, work: impl FnOnce() -> T) -> T {
    let scope = Operation::start(label, None);
    let _entered = scope.enter();
    let mut profile = crate::profile::Span::new("core", label, None);
    let result = { let _running = profile.enter(); work() };
    profile.finish(true);
    result
}

/// A request to acquire one shared resource. Dropping a waiter cancels its trace.
pub struct LockWait(Scope, crate::profile::Span);
impl LockWait {
    /// Correlates all references to the same mutex through a process-local hash.
    #[track_caller]
    pub fn new<T>(name: &str, mutex: &T) -> Self {
        let profile = crate::profile::Span::new("lock", name, None);
        if PUBLISH.get().is_none() {
            return Self(Scope(None), profile);
        }
        static KEY: OnceLock<RandomState> = OnceLock::new();
        let id = KEY
            .get_or_init(RandomState::new)
            .hash_one(std::ptr::from_ref(mutex));
        Self(Operation::start(name, Some(id)), profile)
    }

    /// Binds ownership to the actual guard rather than the caller's lexical block.
    pub fn acquired<G>(mut self, guard: G) -> Guard<G> {
        self.1.finish(true);
        if let Scope(Some(op)) = &self.0 {
            op.poll_id.store(POLL.get(), Ordering::Release);
            let _ = op.acquired.set(Instant::now());
        }
        Guard {
            _scope: self.0,
            guard,
        }
    }
}

/// Releases the diagnostic claim before the mutex can pass to the next owner.
pub struct Guard<G> {
    _scope: Scope,
    guard: G,
}
impl<G: Deref> Deref for Guard<G> {
    type Target = G::Target;
    /// Borrows through the original guard.
    fn deref(&self) -> &Self::Target {
        self.guard.deref()
    }
}
impl<G: DerefMut> DerefMut for Guard<G> {
    /// Preserves exclusive access for the original guard lifetime.
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.deref_mut()
    }
}

/// Preserves the mutex's original queue, cancellation and fairness semantics.
#[macro_export]
macro_rules! tracked_lock {
    ($name:expr, $mutex:expr) => {{
        let mutex = ($mutex).as_ref();
        let wait = $crate::anr::LockWait::new($name, mutex);
        wait.acquired(mutex.lock().await)
    }};
}
