//! One bounded Host executor with shared drivers and demand-driven affine workers.

use operit_host_api::{HostError, HostResult, HostRuntimeAsyncTask, HostRuntimePooledTask};
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, Weak,
    },
    task::{Context, Poll, Wake, Waker},
};
use tokio::sync::{mpsc, watch, Notify};

// Keep admission and actual Tokio execution capacity aligned for synchronous Host jobs.
pub(crate) const MAX_BLOCKING_HELPERS: usize = 16;
// The remaining execution classes together reserve 30 workers for dependency and I/O progress.
pub(crate) const MAX_HOST_WORKERS: usize = 30 + MAX_BLOCKING_HELPERS;
const TASK_CAPACITY: usize = 4096;
const IDLE_WORKER_MS: u64 = 30_000;

/// Describes execution constraints, without owning threads or an independent runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExecutionClass {
    Cooperative,
    Blocking,
    Synchronization,
    Affine,
    Dependency,
    Service,
    Platform,
}

impl ExecutionClass {
    /// Reserves dependency progress inside the single global thread ceiling.
    fn limit(self) -> usize {
        match self {
            Self::Cooperative => 3,
            Self::Blocking => MAX_BLOCKING_HELPERS,
            Self::Synchronization => 2,
            Self::Affine | Self::Dependency => 4,
            Self::Service => 16,
            Self::Platform => 1,
        }
    }
}

/// Holds admission ownership; releasing the last queue cancels its workers and driver.
struct ExecutorOwner {
    shared: Arc<Executor>,
    storage: [mpsc::Sender<HostRuntimeAsyncTask>; 2],
    _stop: watch::Sender<()>,
}

/// Selects a scheduling constraint on the same physical executor.
#[derive(Clone)]
pub(crate) struct RuntimeTaskQueue {
    owner: Arc<ExecutorOwner>,
    class: ExecutionClass,
}

struct Admission {
    storage: bool,
    class: ExecutionClass,
    factory: HostRuntimeAsyncTask,
}

struct PooledEntry {
    class: ExecutionClass,
    future: Option<HostRuntimePooledTask>,
    queued: bool,
    wake: Arc<PooledWake>,
}

enum ReadyTask {
    Affine(HostRuntimeAsyncTask),
    Pooled(u64, HostRuntimePooledTask, Arc<PooledWake>),
}

// One word keeps capacity and poll ownership consistent when an affine task finishes.
const WORKER_POLLING: usize = 1;
const WORKER_ASSIGNED: usize = 2;
const WORKER_AFFINE_TASK: usize = 4;

struct WorkerActivity {
    state: AtomicUsize,
    updates: Notify,
}

impl WorkerActivity {
    /// Counts affine tasks that still own this worker, including suspended tasks.
    fn active(&self) -> usize {
        self.state.load(Ordering::Acquire) / WORKER_AFFINE_TASK
    }

    /// Checks whether the worker can release its current execution class.
    fn idle(&self) -> bool {
        self.state.load(Ordering::Acquire) == 0
    }

    /// Checks whether this worker already owns a dispatch or is polling application code.
    fn busy(&self) -> bool {
        self.state.load(Ordering::Acquire) & (WORKER_POLLING | WORKER_ASSIGNED) != 0
    }
}

struct Worker {
    thread: Option<std::thread::JoinHandle<()>>,
    activity: Arc<WorkerActivity>,
    class: Option<ExecutionClass>,
    draining: bool,
    retiring: bool,
    inbox: Option<ReadyTask>,
    stackSize: usize,
}

#[derive(Default)]
struct ExecutorState {
    pending: VecDeque<Admission>,
    delayed: HashMap<u64, Admission>,
    ready: VecDeque<u64>,
    pooled: HashMap<u64, PooledEntry>,
    nextId: u64,
    preferPooled: bool,
    workers: Vec<Worker>,
}

impl ExecutorState {
    /// Counts all admitted work, including suspended subscriptions and dispatched factories.
    fn occupied(&self) -> usize {
        self.pending.len()
            + self.delayed.len()
            + self.pooled.len()
            + self
                .workers
                .iter()
                .map(|worker| worker.activity.active())
                .sum::<usize>()
    }

    /// Finds a reusable worker while preserving the class of its live affine futures.
    fn workerFor(&self, class: ExecutionClass, limit: usize, stackSize: usize) -> Option<usize> {
        let assigned = self
            .workers
            .iter()
            .filter(|worker| worker.class == Some(class))
            .count();
        self.workers
            .iter()
            .enumerate()
            .filter(|(_, worker)| {
                !worker.retiring
                    && !worker.draining
                    && !worker.activity.busy()
                    && worker.inbox.is_none()
                    && worker.stackSize == stackSize
            })
            .filter(|(_, worker)| {
                worker.class == Some(class) || (worker.class.is_none() && assigned < limit)
            })
            .min_by_key(|(_, worker)| worker.activity.active())
            .map(|(index, _)| index)
    }
}

/// Shares one Tokio driver with all LocalSets; the supervisor alone creates and reaps workers.
struct Executor {
    state: Mutex<ExecutorState>,
    changed: Notify,
    runtime: tokio::runtime::Handle,
    stopping: watch::Receiver<()>,
    maxWorkers: usize,
    stackSize: usize,
    blockingStackSize: usize,
    idleMs: u64,
    classLimit: Option<usize>,
}

impl RuntimeTaskQueue {
    /// Creates a lazy executor; no feature submission allocates another runtime or I/O driver.
    pub(crate) fn new(
        maxWorkers: usize,
        stackSize: usize,
        blockingStackSize: usize,
        enableIo: bool,
        idleMs: u64,
        classLimit: Option<usize>,
    ) -> HostResult<Self> {
        if maxWorkers == 0 {
            return Err(HostError::new(
                "A Host executor requires at least one worker",
            ));
        }
        let mut builder = tokio::runtime::Builder::new_current_thread();
        builder
            .enable_time()
            .max_blocking_threads(MAX_BLOCKING_HELPERS.min(maxWorkers))
            .thread_stack_size(blockingStackSize)
            .thread_name("operit-io-b");
        if enableIo {
            builder.enable_io();
            #[cfg(feature = "esp32-compat")]
            builder.max_io_events_per_tick(16);
        }
        let runtime = builder
            .build()
            .map_err(|error| HostError::new(error.to_string()))?;
        let (stop, stopping) = watch::channel(());
        let shared = Arc::new(Executor {
            state: Mutex::new(ExecutorState::default()),
            changed: Notify::new(),
            runtime: runtime.handle().clone(),
            stopping,
            maxWorkers,
            stackSize,
            blockingStackSize,
            idleMs,
            classLimit,
        });
        let (background, syncTasks) = mpsc::channel(TASK_CAPACITY);
        let (foreground, requests) = mpsc::channel(TASK_CAPACITY);
        let driver = shared.clone();
        std::thread::Builder::new()
            .name("operit-io".into())
            .stack_size(if cfg!(target_os = "espidf") {
                32 * 1024
            } else {
                2 * 1024 * 1024
            })
            .spawn(move || runtime.block_on(driver.supervise([syncTasks, requests])))
            .map_err(|error| HostError::new(error.to_string()))?;
        Ok(Self {
            owner: Arc::new(ExecutorOwner {
                shared,
                storage: [background, foreground],
                _stop: stop,
            }),
            class: ExecutionClass::Cooperative,
        })
    }

    /// Uses the native process budget and one shared event driver.
    pub(crate) fn native() -> HostResult<Self> {
        Self::new(
            MAX_HOST_WORKERS,
            16 * 1024 * 1024,
            16 * 1024 * 1024,
            true,
            IDLE_WORKER_MS,
            None,
        )
    }

    /// Creates another constraint handle without starting a thread or runtime.
    pub(crate) fn forClass(&self, class: ExecutionClass) -> Self {
        Self {
            owner: self.owner.clone(),
            class,
        }
    }

    /// Wait for space on the owning lane without entering executor state on the submitting task.
    pub(crate) async fn sendStorage(&self, factory: HostRuntimeAsyncTask) -> HostResult<()> {
        let lane = usize::from(self.class == ExecutionClass::Dependency);
        self.owner.storage[lane]
            .send(factory)
            .await
            .map_err(|_| HostError::new("Host storage scheduler stopped"))
    }

    /// Admits one affine factory without waiting for a worker or its result.
    pub(crate) fn send(&self, factory: HostRuntimeAsyncTask) -> Result<(), ()> {
        self.sendMany(vec![factory])
    }

    /// Admits a complete pipeline atomically, including its service capacity reservation.
    pub(crate) fn sendMany(&self, factories: Vec<HostRuntimeAsyncTask>) -> Result<(), ()> {
        let shared = &self.owner.shared;
        let mut state = shared.state.lock().expect("Host executor state");
        if factories.len() > TASK_CAPACITY.saturating_sub(state.occupied()) {
            return Err(());
        }
        if self.class == ExecutionClass::Service {
            let admitted = state
                .pending
                .iter()
                .filter(|task| task.class == self.class)
                .count()
                + state
                    .workers
                    .iter()
                    .filter(|worker| worker.class == Some(self.class))
                    .map(|worker| worker.activity.active())
                    .sum::<usize>();
            if factories.len() > shared.limit(self.class).saturating_sub(admitted) {
                return Err(());
            }
        }
        state
            .pending
            .extend(factories.into_iter().map(|factory| Admission {
                storage: false,
                class: self.class,
                factory,
            }));
        drop(state);
        shared.changed.notify_one();
        Ok(())
    }

    /// Reserves a timer on the driver and admits its callback only when the deadline is ready.
    pub(crate) fn sendDelayed(
        &self,
        name: &str,
        delayMs: u64,
        factory: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        let shared = &self.owner.shared;
        let mut state = shared.state.lock().expect("Host executor state");
        if state.occupied() >= TASK_CAPACITY {
            return Err(HostError::new(format!(
                "Host timer admission capacity exhausted: {name}"
            )));
        }
        let id = state.nextId;
        state.nextId = id
            .checked_add(1)
            .ok_or_else(|| HostError::new("Host task identifiers exhausted"))?;
        state.delayed.insert(
            id,
            Admission {
                storage: false,
                class: self.class,
                factory,
            },
        );
        drop(state);
        let weak = Arc::downgrade(shared);
        shared.runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(delayMs)).await;
            if let Some(executor) = weak.upgrade() {
                let mut state = executor.state.lock().expect("Host executor state");
                if let Some(task) = state.delayed.remove(&id) {
                    state.pending.push_back(task);
                }
                drop(state);
                executor.changed.notify_one();
            }
        });
        Ok(())
    }

    /// Reserves both phases together; suspended movable futures retain their original reservation.
    #[track_caller]
    pub(crate) fn schedulePooled(
        &self,
        name: &str,
        opening: Option<HostRuntimeAsyncTask>,
        task: HostRuntimePooledTask,
    ) -> HostResult<()> {
        let future = crate::task_poll_monitor::monitorFuture(name, task)?;
        let opening = opening
            .map(|factory| {
                crate::task_poll_monitor::monitorTask(&format!("{name} phase=open"), factory)
            })
            .transpose()?;
        let shared = &self.owner.shared;
        let mut state = shared.state.lock().expect("Host executor state");
        if 1 + usize::from(opening.is_some()) > TASK_CAPACITY.saturating_sub(state.occupied()) {
            return Err(HostError::new(format!(
                "Host executor admission capacity exhausted: {name}"
            )));
        }
        let id = state.nextId;
        state.nextId = id
            .checked_add(1)
            .ok_or_else(|| HostError::new("Host task identifiers exhausted"))?;
        let wake = Arc::new(PooledWake {
            id,
            executor: Arc::downgrade(shared),
        });
        state.pooled.insert(
            id,
            PooledEntry {
                class: self.class,
                future: Some(future),
                queued: true,
                wake,
            },
        );
        state.ready.push_back(id);
        if let Some(factory) = opening {
            state.pending.push_back(Admission {
                storage: false,
                class: self.class,
                factory,
            });
        }
        drop(state);
        shared.changed.notify_one();
        Ok(())
    }

    /// Attaches scheduler diagnostics to the already-running driver, independently of business polls.
    pub(crate) fn spawnObserver(&self, task: impl Future<Output = ()> + Send + 'static) {
        self.owner.shared.runtime.spawn(task);
    }
}

impl Executor {
    /// Applies device limits through the same scheduler implementation.
    fn limit(&self, class: ExecutionClass) -> usize {
        self.classLimit
            .unwrap_or_else(|| class.limit())
            .min(self.maxWorkers)
    }

    /// Honors the exact device stack budget while native tasks share the same reservation.
    fn stackFor(&self, class: ExecutionClass) -> usize {
        if matches!(class, ExecutionClass::Blocking | ExecutionClass::Synchronization) {
            self.blockingStackSize
        } else {
            self.stackSize
        }
    }

    /// Creates workers only for runnable demand and reaps them before reusing their slots.
    async fn supervise(self: Arc<Self>, mut storage: [mpsc::Receiver<HostRuntimeAsyncTask>; 2]) {
        let mut stopping = self.stopping.clone();
        let storageWake = Waker::from(Arc::new(StorageWake(Arc::downgrade(&self))));
        loop {
            self.reapWorkers();
            let retiring = self.dispatch(&mut storage, &storageWake);
            // Sustained runnable demand must leave the shared I/O and timer driver a turn.
            tokio::task::yield_now().await;
            tokio::select! {
                biased;
                _ = stopping.changed() => break,
                _ = self.changed.notified() => {},
                // Retiring workers have no application work; reap their OS threads before replacement.
                _ = tokio::time::sleep(std::time::Duration::from_millis(1)), if retiring => {},
            }
        }
    }

    /// Reaps exited workers outside the executor lock before dispatch can reuse their slots.
    fn reapWorkers(&self) {
        let mut exited = Vec::new();
        {
            let mut state = self.state.lock().expect("Host executor state");
            for worker in &mut state.workers {
                if worker.retiring && worker.thread.as_ref().is_some_and(|thread| thread.is_finished()) {
                    exited.push(worker.thread.take().expect("retired worker"));
                }
            }
        }
        for thread in exited {
            let _ = thread.join();
        }
    }

    /// Selects eligible work fairly and transfers it without polling application code under a lock.
    fn dispatch(
        self: &Arc<Self>,
        storage: &mut [mpsc::Receiver<HostRuntimeAsyncTask>; 2],
        storageWake: &Waker,
    ) -> bool {
        let mut state = self.state.lock().expect("Host executor state");
        let mut errors = Vec::new();
        let mut context = Context::from_waker(storageWake);
        loop {
            // Keep one runnable head per storage lane. A suspended parent retains no poll lease,
            // so its continuation can enter even when all ordinary admissions are in use.
            for (inbox, class) in storage
                .iter_mut()
                .zip([ExecutionClass::Synchronization, ExecutionClass::Dependency])
            {
                if !state.pending.iter().any(|task| task.storage && task.class == class) {
                    if let Poll::Ready(Some(factory)) = inbox.poll_recv(&mut context) {
                        state.pending.push_back(Admission { class, factory, storage: true });
                    }
                }
            }
            for worker in &mut state.workers {
                if worker.activity.idle() && worker.class != Some(ExecutionClass::Platform) {
                    worker.class = None;
                }
            }
            let pooled = state.preferPooled;
            let candidates = if pooled {
                state
                    .ready
                    .iter()
                    .map(|id| state.pooled[id].class)
                    .chain(state.pending.iter().map(|task| task.class))
                    .collect::<Vec<_>>()
            } else {
                state
                    .pending
                    .iter()
                    .map(|task| task.class)
                    .chain(state.ready.iter().map(|id| state.pooled[id].class))
                    .collect::<Vec<_>>()
            };
            let mut selected = None;
            let mut considered = Vec::with_capacity(6);
            for class in candidates {
                if considered.contains(&class) {
                    continue;
                }
                considered.push(class);
                let worker = state.workerFor(class, self.limit(class), self.stackFor(class));
                let worker = match worker {
                    Some(worker) => Some(worker),
                    None if state
                        .workers
                        .iter()
                        .filter(|worker| worker.class == Some(class))
                        .count()
                        < self.limit(class) =>
                    {
                        match self.startWorker(&mut state, class) {
                            Ok(worker) => worker,
                            Err(error) => {
                                errors.push(error.to_string());
                                None
                            }
                        }
                    }
                    None => None,
                };
                if let Some(worker) = worker {
                    selected = Some((class, worker));
                    break;
                }
            }
            let Some((class, worker)) = selected else {
                break;
            };
            let ready = state
                .ready
                .iter()
                .position(|id| state.pooled[id].class == class);
            let pending = state.pending.iter().position(|task| task.class == class);
            let movable = ready.is_some() && (state.preferPooled || pending.is_none());
            let activity = &state.workers[worker].activity;
            let flags = activity.state.load(Ordering::Acquire);
            let reservation = WORKER_ASSIGNED + if movable { 0 } else { WORKER_AFFINE_TASK };
            if flags & (WORKER_ASSIGNED | WORKER_POLLING) != 0
                || activity
                    .state
                    .compare_exchange(
                        flags,
                        flags + reservation,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    )
                    .is_err()
            {
                // The worker's poll or completion will notify the supervisor.
                break;
            }
            let task = if movable {
                let id = state
                    .ready
                    .remove(ready.expect("ready task"))
                    .expect("ready task");
                let entry = state.pooled.get_mut(&id).expect("admitted task");
                entry.queued = false;
                let task = ReadyTask::Pooled(
                    id,
                    entry.future.take().expect("ready future"),
                    entry.wake.clone(),
                );
                state.preferPooled = false;
                task
            } else {
                let task = state
                    .pending
                    .remove(pending.expect("pending task"))
                    .expect("pending task");
                state.preferPooled = true;
                ReadyTask::Affine(task.factory)
            };
            let slot = &mut state.workers[worker];
            slot.class = Some(class);
            slot.inbox = Some(task);
            slot.activity.updates.notify_one();
        }
        let retiring = state
            .workers
            .iter()
            .any(|worker| worker.retiring && worker.thread.is_some());
        drop(state);
        for error in errors {
            operit_host_api::logHostError(
                "HostRuntimePool",
                &format!("Host worker creation failed: {error}"),
            );
        }
        retiring
    }

    /// Starts at most one physical thread in a free slot; every class uses this same worker bank.
    fn startWorker(
        self: &Arc<Self>,
        state: &mut ExecutorState,
        class: ExecutionClass,
    ) -> std::io::Result<Option<usize>> {
        let slot = state
            .workers
            .iter()
            .position(|worker| worker.retiring && worker.thread.is_none());
        if slot.is_none() && state.workers.len() == self.maxWorkers {
            return Ok(None);
        }
        let index = slot.unwrap_or(state.workers.len());
        let activity = Arc::new(WorkerActivity {
            state: AtomicUsize::new(0),
            updates: Notify::new(),
        });
        let workerActivity = activity.clone();
        let shared = self.clone();
        let stackSize = self.stackFor(class);
        let thread = std::thread::Builder::new()
            .name(format!("operit-w-{index}"))
            .stack_size(if cfg!(feature = "esp32-compat") {
                2 * 1024 * 1024
            } else {
                stackSize
            })
            .spawn(move || shared.runWorker(index, stackSize, workerActivity))?;
        let worker = Worker {
            thread: Some(thread),
            activity,
            class: None,
            draining: false,
            retiring: false,
            inbox: None,
            stackSize,
        };
        if index == state.workers.len() {
            state.workers.push(worker);
        } else {
            state.workers[index] = worker;
        }
        Ok(Some(index))
    }

    /// Runs a LocalSet against the central driver without creating a per-worker runtime.
    fn runWorker(
        self: Arc<Self>,
        index: usize,
        stack: usize,
        activity: Arc<WorkerActivity>,
    ) {
        let execute = || {
            super::runtime_task_scheduler::setManagedWorkerStack(stack >= 16 * 1024 * 1024);
            let mut local = tokio::task::LocalSet::new();
            self.runtime
                .block_on(local.run_until(self.workerLoop(index, &activity, &local)));
            // Detached local children retain their owner until they finish or the executor closes.
            let mut stopping = self.stopping.clone();
            if stopping.has_changed().is_ok() {
                self.runtime.block_on(async {
                    tokio::select! { biased; _ = stopping.changed() => {}, _ = &mut local => {} }
                });
            }
        };
        #[cfg(feature = "esp32-compat")]
        crate::withStackBudget(stack, execute).expect("Host worker stack allocation failed");
        #[cfg(not(feature = "esp32-compat"))]
        execute();
        let mut state = self.state.lock().expect("Host executor state");
        let worker = &mut state.workers[index];
        worker.retiring = true;
        worker.class = None;
        drop(state);
        self.changed.notify_one();
    }

    /// Polls affine futures on their owner and suspends through durable events between ready turns.
    async fn workerLoop(
        self: &Arc<Self>,
        index: usize,
        activity: &Arc<WorkerActivity>,
        local: &tokio::task::LocalSet,
    ) {
        let mut stopping = self.stopping.clone();
        loop {
            let (task, idle) = {
                let mut state = self.state.lock().expect("Host executor state");
                let worker = &mut state.workers[index];
                let idle = activity.idle() && worker.class != Some(ExecutionClass::Platform);
                (worker.inbox.take(), idle)
            };
            if let Some(task) = task {
                match task {
                    ReadyTask::Affine(factory) => {
                        local.spawn_local(TrackedTask {
                            future: Some(Box::pin(async move { factory().await })),
                            executor: self.clone(),
                            activity: activity.clone(),
                            firstPoll: true,
                        });
                    }
                    ReadyTask::Pooled(id, future, wake) => self.pollPooled(activity, id, future, wake),
                }
                tokio::task::yield_now().await;
                continue;
            }
            tokio::select! {
                biased;
                _ = stopping.changed() => break,
                _ = activity.updates.notified() => {},
                _ = tokio::time::sleep(std::time::Duration::from_millis(self.idleMs)), if idle => {
                    let mut state = self.state.lock().expect("Host executor state");
                    let worker = &mut state.workers[index];
                    if activity.idle() && worker.inbox.is_none() && worker.class != Some(ExecutionClass::Platform) {
                        worker.draining = true;
                        drop(state);
                        self.changed.notify_one();
                        break;
                    }
                },
            }
        }
    }

    /// Releases a worker lease and re-arms retirement after its last task.
    fn releaseWorker(&self, activity: &WorkerActivity, reservation: usize) {
        if activity.state.fetch_sub(reservation, Ordering::AcqRel) == reservation {
            activity.updates.notify_one();
        }
        self.changed.notify_one();
    }

    /// Polls a movable continuation once and coalesces wakes racing its execution.
    fn pollPooled(
        self: &Arc<Self>,
        activity: &WorkerActivity,
        id: u64,
        mut future: HostRuntimePooledTask,
        wake: Arc<PooledWake>,
    ) {
        self.changed.notify_one();
        let lease = PollLease {
            executor: self,
            activity,
            reservation: WORKER_ASSIGNED,
        };
        let waker = Waker::from(wake);
        let mut cx = Context::from_waker(&waker);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            future.as_mut().poll(&mut cx)
        }));
        if matches!(outcome, Ok(Poll::Pending)) {
            let mut state = self.state.lock().expect("Host executor state");
            let entry = state.pooled.get_mut(&id).expect("admitted pooled task");
            entry.future = Some(future);
            if entry.queued {
                state.ready.push_back(id);
            }
        } else {
            self.state
                .lock()
                .expect("Host executor state")
                .pooled
                .remove(&id);
            let dropped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(future)));
            if outcome.is_err() || dropped.is_err() {
                operit_host_api::logHostError("HostRuntimePool", "Host continuation panicked");
            }
        }
        drop(lease);
    }
}

struct PollLease<'a> {
    executor: &'a Executor,
    activity: &'a WorkerActivity,
    reservation: usize,
}

impl Drop for PollLease<'_> {
    /// Releases execution accounting after success, suspension or unwinding.
    fn drop(&mut self) {
        self.executor.releaseWorker(self.activity, self.reservation);
    }
}

struct TrackedTask {
    future: Option<Pin<Box<dyn Future<Output = ()>>>>,
    executor: Arc<Executor>,
    activity: Arc<WorkerActivity>,
    firstPoll: bool,
}

impl TrackedTask {
    /// Transfers the initial dispatch lease to the affine task's first poll or destructor.
    fn beginPoll(&mut self) {
        if std::mem::take(&mut self.firstPoll) {
            self.activity
                .state
                .fetch_xor(WORKER_ASSIGNED | WORKER_POLLING, Ordering::AcqRel);
        } else {
            self.activity.state.fetch_or(WORKER_POLLING, Ordering::AcqRel);
        }
    }
}

impl Future for TrackedTask {
    type Output = ();

    /// Announces synchronous execution before entering application code.
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        this.beginPoll();
        this.executor.changed.notify_one();
        let _lease = PollLease {
            executor: &this.executor,
            activity: &this.activity,
            reservation: WORKER_POLLING,
        };
        this.future
            .as_mut()
            .expect("live Host future")
            .as_mut()
            .poll(cx)
    }
}

impl Drop for TrackedTask {
    /// Destroys user state outside scheduler locks before releasing its worker lease.
    fn drop(&mut self) {
        self.beginPoll();
        let dropped =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(self.future.take())));
        self.executor.releaseWorker(&self.activity, WORKER_AFFINE_TASK | WORKER_POLLING);
        if dropped.is_err() {
            operit_host_api::logHostError("HostRuntimePool", "Host task destructor panicked");
        }
    }
}

struct StorageWake(Weak<Executor>);

impl Wake for StorageWake {
    /// Wakes the supervisor when a storage lane can be polled again.
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    /// Shares the supervisor's wake event with the bounded storage lanes.
    fn wake_by_ref(self: &Arc<Self>) {
        if let Some(executor) = self.0.upgrade() {
            executor.changed.notify_one();
        }
    }
}

struct PooledWake {
    id: u64,
    executor: Weak<Executor>,
}

impl Wake for PooledWake {
    /// Schedules one ready continuation without assigning a persistent thread.
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    /// Retains a racing wake until the current poll returns its future to the queue.
    fn wake_by_ref(self: &Arc<Self>) {
        let Some(executor) = self.executor.upgrade() else {
            return;
        };
        let mut state = executor.state.lock().expect("Host executor state");
        let Some(entry) = state.pooled.get_mut(&self.id) else {
            return;
        };
        if entry.queued {
            return;
        }
        entry.queued = true;
        if entry.future.is_some() {
            state.ready.push_back(self.id);
        }
        drop(state);
        executor.changed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{rc::Rc, sync::mpsc, time::Duration};

    /// Builds an isolated executor so resource and saturation assertions do not share process state.
    fn executor(maxWorkers: usize, idleMs: u64, limit: Option<usize>) -> RuntimeTaskQueue {
        RuntimeTaskQueue::new(
            maxWorkers,
            2 * 1024 * 1024,
            2 * 1024 * 1024,
            true,
            idleMs,
            limit,
        )
        .unwrap()
    }

    /// Waits for scheduler bookkeeping using the platform clock with a bounded test deadline.
    fn until(mut predicate: impl FnMut() -> bool) {
        use operit_host_api::HostRuntimeTaskSchedulerHost;
        let clock = crate::NativeHostRuntimeTaskSchedulerHost;
        let started = clock.monotonicTimeMillis().unwrap();
        while !predicate() {
            assert!(
                clock.monotonicTimeMillis().unwrap() - started < 5_000,
                "Host executor did not make progress"
            );
            std::thread::yield_now();
        }
    }

    /// Uses one physical worker for sequential jobs from every execution class.
    #[test]
    fn feature_constraints_reuse_the_same_worker() {
        let queue = executor(1, 30_000, Some(1));
        let (sent, received) = mpsc::channel();
        let mut owners = std::collections::HashSet::new();
        for class in [
            ExecutionClass::Cooperative,
            ExecutionClass::Blocking,
            ExecutionClass::Synchronization,
            ExecutionClass::Affine,
            ExecutionClass::Dependency,
            ExecutionClass::Service,
            ExecutionClass::Platform,
        ] {
            let sent = sent.clone();
            queue
                .forClass(class)
                .send(Box::new(move || {
                    Box::pin(async move {
                        sent.send(std::thread::current().id()).unwrap();
                    })
                }))
                .unwrap();
            owners.insert(received.recv_timeout(Duration::from_secs(3)).unwrap());
            until(|| queue.owner.shared.state.lock().unwrap().occupied() == 0);
        }
        assert_eq!(owners.len(), 1);
    }

    /// Retires unused threads, keeps affine waiters alive, and creates workers again on later demand.
    #[test]
    fn idle_workers_retire_and_suspended_affine_state_survives() {
        let queue = executor(2, 20, Some(2));
        let (release, wait) = tokio::sync::oneshot::channel();
        let (sent, received) = mpsc::channel();
        queue
            .send(Box::new(move || {
                Box::pin(async move {
                    let value = Rc::new(std::thread::current().id());
                    sent.send(*value).unwrap();
                    wait.await.unwrap();
                    assert_eq!(*value, std::thread::current().id());
                    sent.send(*value).unwrap();
                })
            }))
            .unwrap();
        let owner = received.recv_timeout(Duration::from_secs(3)).unwrap();
        // The driver timer verifies the state remains suspended beyond the idle-retirement interval.
        let (timer, fired) = mpsc::channel();
        queue
            .forClass(ExecutionClass::Blocking)
            .sendDelayed(
                "idle-probe",
                60,
                Box::new(move || {
                    Box::pin(async move {
                        timer.send(()).unwrap();
                    })
                }),
            )
            .unwrap();
        fired.recv_timeout(Duration::from_secs(3)).unwrap();
        release.send(()).unwrap();
        assert_eq!(
            owner,
            received.recv_timeout(Duration::from_secs(3)).unwrap()
        );
        until(|| {
            queue
                .owner
                .shared
                .state
                .lock()
                .unwrap()
                .workers
                .iter()
                .all(|worker| worker.thread.is_none())
        });
        let (sent, received) = mpsc::channel();
        queue
            .send(Box::new(move || {
                Box::pin(async move {
                    sent.send(()).unwrap();
                })
            }))
            .unwrap();
        received.recv_timeout(Duration::from_secs(3)).unwrap();
    }

    /// Empty admission and long timers do not allocate business workers.
    #[test]
    fn pending_timers_reserve_capacity_without_starting_workers() {
        let queue = executor(2, 30_000, Some(2));
        for _ in 0..TASK_CAPACITY {
            queue
                .sendDelayed("reserved-timer", 60_000, Box::new(|| Box::pin(async {})))
                .unwrap();
        }
        assert!(queue.send(Box::new(|| Box::pin(async {}))).is_err());
        let state = queue.owner.shared.state.lock().unwrap();
        assert!(state.workers.is_empty());
        assert_eq!(state.occupied(), TASK_CAPACITY);
    }

    /// A full worker bank keeps accepting bounded work without blocking the submitting thread.
    #[test]
    fn global_thread_ceiling_and_async_admission_hold_under_saturation() {
        let queue = executor(2, 30_000, Some(2));
        let (entered, started) = mpsc::channel();
        let mut releases = Vec::new();
        for _ in 0..2 {
            let (release, wait) = mpsc::channel::<()>();
            releases.push(release);
            let entered = entered.clone();
            queue
                .send(Box::new(move || {
                    Box::pin(async move {
                        entered.send(()).unwrap();
                        wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    })
                }))
                .unwrap();
        }
        for _ in 0..2 {
            started.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        let (sent, received) = mpsc::channel();
        for _ in 0..128 {
            let sent = sent.clone();
            queue
                .send(Box::new(move || {
                    Box::pin(async move {
                        sent.send(()).unwrap();
                    })
                }))
                .unwrap();
        }
        assert_eq!(queue.owner.shared.state.lock().unwrap().workers.len(), 2);
        assert!(received.try_recv().is_err());
        for release in releases {
            release.send(()).unwrap();
        }
        for _ in 0..128 {
            received.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        assert_eq!(queue.owner.shared.state.lock().unwrap().workers.len(), 2);
    }

    /// Fully occupied services, blocking callers and script states leave dependency and I/O capacity.
    #[test]
    fn all_blocking_constraints_leave_dependencies_and_network_work_runnable() {
        let queue = executor(MAX_HOST_WORKERS, 30_000, None);
        let (entered, started) = mpsc::channel();
        let mut releases = Vec::new();
        let mut count = 0;
        for class in [
            ExecutionClass::Service,
            ExecutionClass::Blocking,
            ExecutionClass::Synchronization,
            ExecutionClass::Affine,
        ] {
            for _ in 0..class.limit() {
                count += 1;
                let (release, wait) = mpsc::channel::<()>();
                releases.push(release);
                let entered = entered.clone();
                queue
                    .forClass(class)
                    .send(Box::new(move || {
                        Box::pin(async move {
                            entered.send(()).unwrap();
                            let _ = wait.recv_timeout(Duration::from_secs(10));
                        })
                    }))
                    .unwrap();
            }
        }
        for _ in 0..count {
            started.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        let (sent, received) = mpsc::channel();
        for class in [
            ExecutionClass::Dependency,
            ExecutionClass::Cooperative,
            ExecutionClass::Platform,
        ] {
            let sent = sent.clone();
            queue
                .forClass(class)
                .send(Box::new(move || {
                    Box::pin(async move {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                        sent.send(()).unwrap();
                    })
                }))
                .unwrap();
        }
        for _ in 0..3 {
            received.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        assert!(queue.owner.shared.state.lock().unwrap().workers.len() <= MAX_HOST_WORKERS);
        drop(releases);
    }

    /// Wakes racing a poll coalesce, and a panicking poll does not remove execution capacity.
    #[test]
    fn pooled_wakes_and_panics_preserve_progress() {
        operit_host_api::setHostLogSink(Arc::new(|tag, message| eprintln!("{tag}: {message}")));
        let queue = executor(1, 30_000, Some(1));
        let (sent, received) = mpsc::channel();
        let mut polls = 0;
        queue
            .schedulePooled(
                "wake-storm",
                None,
                Box::pin(std::future::poll_fn(move |cx| {
                    polls += 1;
                    if polls == 1 {
                        for _ in 0..10_000 {
                            cx.waker().wake_by_ref();
                        }
                        return Poll::Pending;
                    }
                    sent.send(polls).unwrap();
                    Poll::Ready(())
                })),
            )
            .unwrap();
        assert_eq!(received.recv_timeout(Duration::from_secs(3)).unwrap(), 2);
        queue
            .schedulePooled(
                "panic-probe",
                None,
                Box::pin(async {
                    panic!("isolated continuation panic");
                }),
            )
            .unwrap();
        let (sent, received) = mpsc::channel();
        queue
            .schedulePooled(
                "after-panic",
                None,
                Box::pin(async move {
                    sent.send(()).unwrap();
                }),
            )
            .unwrap();
        received.recv_timeout(Duration::from_secs(3)).unwrap();
    }

    /// A suspended movable subscription consumes admission but no affine worker lease.
    #[test]
    fn suspended_pooled_tasks_retain_atomic_admission_and_release_it_on_completion() {
        let queue = executor(2, 30_000, Some(2));
        let (sent, received) = mpsc::channel();
        let mut releases = Vec::new();
        for _ in 0..TASK_CAPACITY {
            let (release, wait) = tokio::sync::oneshot::channel::<()>();
            releases.push(release);
            let sent = sent.clone();
            queue
                .schedulePooled(
                    "subscription",
                    None,
                    Box::pin(async move {
                        sent.send(()).unwrap();
                        let _ = wait.await;
                    }),
                )
                .unwrap();
        }
        for _ in 0..TASK_CAPACITY {
            received.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert!(queue
            .send(Box::new(|| panic!("rejected factory started")))
            .is_err());
        assert!(queue
            .schedulePooled(
                "rejected-pair",
                Some(Box::new(|| panic!("rejected opening started"))),
                Box::pin(async {})
            )
            .is_err());
        drop(releases);
        until(|| queue.owner.shared.state.lock().unwrap().occupied() == 0);
        queue.send(Box::new(|| Box::pin(async {}))).unwrap();
    }

    /// A movable continuation can escape its original worker after that owner enters a blocking poll.
    #[test]
    fn pooled_resume_escapes_a_blocked_affine_owner() {
        let queue = executor(2, 30_000, Some(2));
        let (firstEntered, firstReady) = mpsc::channel();
        let (releaseFirst, firstWait) = mpsc::channel();
        queue
            .send(Box::new(move || {
                Box::pin(async move {
                    firstEntered.send(()).unwrap();
                    let _ = firstWait.recv_timeout(Duration::from_secs(5));
                })
            }))
            .unwrap();
        firstReady.recv_timeout(Duration::from_secs(3)).unwrap();
        let (armed, armedReady) = mpsc::channel();
        let (resume, resumed) = tokio::sync::oneshot::channel();
        let (blocked, blockedReady) = mpsc::channel();
        let (releaseSecond, secondWait) = mpsc::channel();
        queue
            .send(Box::new(move || {
                Box::pin(async move {
                    armed.send(()).unwrap();
                    resumed.await.unwrap();
                    blocked.send(()).unwrap();
                    let _ = secondWait.recv_timeout(Duration::from_secs(5));
                })
            }))
            .unwrap();
        armedReady.recv_timeout(Duration::from_secs(3)).unwrap();
        let (wake, wait) = tokio::sync::oneshot::channel();
        let (pending, pendingReady) = mpsc::channel();
        let (sent, received) = mpsc::channel();
        queue
            .schedulePooled(
                "movable",
                None,
                Box::pin(async move {
                    pending.send(()).unwrap();
                    wait.await.unwrap();
                    sent.send(()).unwrap();
                }),
            )
            .unwrap();
        pendingReady.recv_timeout(Duration::from_secs(3)).unwrap();
        releaseFirst.send(()).unwrap();
        resume.send(()).unwrap();
        blockedReady.recv_timeout(Duration::from_secs(3)).unwrap();
        wake.send(()).unwrap();
        received.recv_timeout(Duration::from_secs(3)).unwrap();
        releaseSecond.send(()).unwrap();
    }

    /// Detached local children survive request completion and the idle retirement interval.
    #[test]
    fn local_children_finish_before_their_worker_is_reaped() {
        let queue = executor(1, 10, Some(1));
        let (sent, received) = mpsc::channel();
        queue
            .send(Box::new(move || {
                Box::pin(async move {
                    tokio::task::spawn_local(async move {
                        let local = Rc::new(42);
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        sent.send(*local).unwrap();
                    });
                })
            }))
            .unwrap();
        assert_eq!(received.recv_timeout(Duration::from_secs(3)).unwrap(), 42);
        until(|| {
            queue
                .owner
                .shared
                .state
                .lock()
                .unwrap()
                .workers
                .iter()
                .all(|worker| worker.thread.is_none())
        });
    }
}
