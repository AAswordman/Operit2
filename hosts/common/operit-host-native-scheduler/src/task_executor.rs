//! One bounded Host executor with shared drivers and demand-driven affine workers.

use operit_host_api::{HostError, HostResult, HostRuntimeAsyncTask, HostRuntimePooledTask, HostRuntimeTask};
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Condvar, Mutex, Weak},
    task::{Context, Poll, Wake, Waker},
    time::Duration,
};
use tokio::sync::{watch, Notify};

pub(crate) const MAX_HOST_WORKERS: usize = 36;
pub(crate) const MAX_BLOCKING_HELPERS: usize = 2;
const TASK_CAPACITY: usize = 4096;
const IDLE_WORKER_MS: u64 = 30_000;

/// Describes execution constraints, without owning threads or an independent runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExecutionClass {
    Cooperative,
    Blocking,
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
            Self::Blocking => 8,
            Self::Affine | Self::Dependency => 4,
            Self::Service => 16,
            Self::Platform => 1,
        }
    }
}

/// Holds admission ownership; releasing the last queue cancels its workers and driver.
struct ExecutorOwner {
    shared: Arc<Executor>,
    _stop: watch::Sender<()>,
}

/// Selects a scheduling constraint on the same physical executor.
#[derive(Clone)]
pub(crate) struct RuntimeTaskQueue {
    owner: Arc<ExecutorOwner>,
    class: ExecutionClass,
}

struct Admission {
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

struct Worker {
    thread: Option<std::thread::JoinHandle<()>>,
    updates: watch::Sender<()>,
    class: Option<ExecutionClass>,
    active: usize,
    polling: bool,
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
                .map(|worker| worker.active)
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
                    && !worker.polling
                    && worker.inbox.is_none()
                    && worker.stackSize == stackSize
            })
            .filter(|(_, worker)| {
                worker.class == Some(class) || (worker.class.is_none() && assigned < limit)
            })
            .min_by_key(|(_, worker)| worker.active)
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
    syncPool: SyncPool,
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
            .max_blocking_threads(MAX_BLOCKING_HELPERS)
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
        let syncLimit = classLimit
            .unwrap_or_else(|| ExecutionClass::Blocking.limit())
            .min(maxWorkers);
        let syncPool = SyncPool::new(
            syncLimit,
            blockingStackSize,
            idleMs,
            runtime.handle().clone(),
            stopping.clone(),
        );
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
            syncPool,
        });
        let driver = shared.clone();
        std::thread::Builder::new()
            .name("operit-io".into())
            .stack_size(if cfg!(target_os = "espidf") {
                32 * 1024
            } else {
                2 * 1024 * 1024
            })
            .spawn(move || runtime.block_on(driver.supervise()))
            .map_err(|error| HostError::new(error.to_string()))?;
        Ok(Self {
            owner: Arc::new(ExecutorOwner {
                shared,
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
                    .map(|worker| worker.active)
                    .sum::<usize>();
            if factories.len() > shared.limit(self.class).saturating_sub(admitted) {
                return Err(());
            }
        }
        state
            .pending
            .extend(factories.into_iter().map(|factory| Admission {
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
        if state.occupied() == TASK_CAPACITY {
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
                class: self.class,
                factory,
            });
        }
        drop(state);
        shared.changed.notify_one();
        Ok(())
    }

    /// Admits a synchronous closure to bounded OS blocking threads without occupying a LocalSet worker.
    pub(crate) fn sendSync(&self, name: &str, task: HostRuntimeTask) -> HostResult<()> {
        let monitored = crate::task_poll_monitor::monitorSync(name, task)?;
        self.owner.shared.syncPool.enqueue(name, monitored)
    }

    /// Suspends on the shared timer driver, then runs the synchronous closure on OS blocking capacity.
    pub(crate) fn sendDelayedSync(
        &self,
        name: &str,
        delayMs: u64,
        task: HostRuntimeTask,
    ) -> HostResult<()> {
        let monitored = crate::task_poll_monitor::monitorSync(name, task)?;
        let pool = self.owner.shared.syncPool.clone();
        let nameOwned = name.to_string();
        self.owner.shared.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(delayMs)).await;
            if let Err(error) = pool.enqueue(&nameOwned, monitored) {
                operit_host_api::logHostError(
                    "HostRuntimePool",
                    &format!("delayed synchronous task dropped: {}", error.message),
                );
            }
        });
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
        if class == ExecutionClass::Blocking {
            self.blockingStackSize
        } else {
            self.stackSize
        }
    }

    /// Creates workers only for runnable demand and reaps them before reusing their slots.
    async fn supervise(self: Arc<Self>) {
        let mut stopping = self.stopping.clone();
        loop {
            let retiring = self.dispatch();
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

    /// Selects eligible work fairly and transfers it without polling application code under a lock.
    fn dispatch(self: &Arc<Self>) -> bool {
        let mut state = self.state.lock().expect("Host executor state");
        let mut errors = Vec::new();
        for worker in &mut state.workers {
            if worker.retiring
                && worker
                    .thread
                    .as_ref()
                    .is_some_and(|thread| thread.is_finished())
            {
                let _ = worker.thread.take().expect("retired worker").join();
            }
        }
        loop {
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
            let task = if ready.is_some() && (state.preferPooled || pending.is_none()) {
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
                state.workers[worker].active += 1;
                state.preferPooled = true;
                ReadyTask::Affine(task.factory)
            };
            let slot = &mut state.workers[worker];
            slot.class = Some(class);
            slot.polling = true;
            slot.inbox = Some(task);
            let _ = slot.updates.send(());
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
        let (updates, receiver) = watch::channel(());
        let shared = self.clone();
        let stackSize = self.stackFor(class);
        let thread = std::thread::Builder::new()
            .name(format!("operit-w-{index}"))
            .stack_size(if cfg!(feature = "esp32-compat") {
                2 * 1024 * 1024
            } else {
                stackSize
            })
            .spawn(move || shared.runWorker(index, receiver))?;
        let worker = Worker {
            thread: Some(thread),
            updates,
            class: None,
            active: 0,
            polling: false,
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
    fn runWorker(self: Arc<Self>, index: usize, updates: watch::Receiver<()>) {
        let stack = {
            let state = self.state.lock().expect("Host executor state");
            state.workers[index].stackSize
        };
        let execute = || {
            super::runtime_task_scheduler::setManagedWorkerStack(stack >= 16 * 1024 * 1024);
            let mut local = tokio::task::LocalSet::new();
            self.runtime
                .block_on(local.run_until(self.workerLoop(index, updates, &local)));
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
        mut updates: watch::Receiver<()>,
        local: &tokio::task::LocalSet,
    ) {
        let mut stopping = self.stopping.clone();
        loop {
            let task = self.state.lock().expect("Host executor state").workers[index]
                .inbox
                .take();
            if let Some(task) = task {
                match task {
                    ReadyTask::Affine(factory) => {
                        local.spawn_local(TrackedTask {
                            future: Some(Box::pin(async move { factory().await })),
                            executor: self.clone(),
                            worker: index,
                        });
                    }
                    ReadyTask::Pooled(id, future, wake) => self.pollPooled(index, id, future, wake),
                }
                tokio::task::yield_now().await;
                continue;
            }
            let idle = {
                let state = self.state.lock().expect("Host executor state");
                let worker = &state.workers[index];
                worker.active == 0 && worker.class != Some(ExecutionClass::Platform)
            };
            tokio::select! {
                biased;
                _ = stopping.changed() => break,
                result = updates.changed() => { if result.is_err() { break; } },
                _ = tokio::time::sleep(std::time::Duration::from_millis(self.idleMs)), if idle => {
                    let mut state = self.state.lock().expect("Host executor state");
                    let worker = &mut state.workers[index];
                    if worker.active == 0 && worker.inbox.is_none() && worker.class != Some(ExecutionClass::Platform) {
                        worker.draining = true;
                        drop(state);
                        self.changed.notify_one();
                        break;
                    }
                },
            }
        }
    }

    /// Releases a poll lease without making a suspended affine future movable.
    fn finishPoll(&self, worker: usize) {
        let mut state = self.state.lock().expect("Host executor state");
        let slot = &mut state.workers[worker];
        slot.polling = false;
        if slot.active == 0 && slot.class != Some(ExecutionClass::Platform) {
            slot.class = None;
            // A dispatcher waiting beside suspended tasks must re-arm retirement after their last completion.
            let _ = slot.updates.send(());
        }
        drop(state);
        self.changed.notify_one();
    }

    /// Polls a movable continuation once and coalesces wakes racing its execution.
    fn pollPooled(
        self: &Arc<Self>,
        worker: usize,
        id: u64,
        mut future: HostRuntimePooledTask,
        wake: Arc<PooledWake>,
    ) {
        self.changed.notify_one();
        let lease = PollLease {
            executor: self,
            worker,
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

struct SyncTask {
    name: String,
    work: HostRuntimeTask,
}

struct SyncPoolInner {
    queue: VecDeque<SyncTask>,
    workers: usize,
    idle: usize,
}

struct SyncPoolShared {
    inner: Mutex<SyncPoolInner>,
    wake: Condvar,
    limit: usize,
    stackSize: usize,
    idleMs: u64,
    runtime: tokio::runtime::Handle,
    stopping: watch::Receiver<()>,
}

/// Runs synchronous closures on dedicated bounded OS threads that never host a LocalSet.
#[derive(Clone)]
struct SyncPool {
    shared: Arc<SyncPoolShared>,
}

impl SyncPool {
    fn new(
        limit: usize,
        stackSize: usize,
        idleMs: u64,
        runtime: tokio::runtime::Handle,
        stopping: watch::Receiver<()>,
    ) -> Self {
        Self {
            shared: Arc::new(SyncPoolShared {
                inner: Mutex::new(SyncPoolInner {
                    queue: VecDeque::new(),
                    workers: 0,
                    idle: 0,
                }),
                wake: Condvar::new(),
                limit: limit.max(1),
                stackSize,
                idleMs,
                runtime,
                stopping,
            }),
        }
    }

    /// Enqueues one synchronous closure and grows idle OS capacity without exceeding its bound.
    fn enqueue(&self, name: &str, task: HostRuntimeTask) -> HostResult<()> {
        let mut state = self.shared.inner.lock().unwrap_or_else(|error| error.into_inner());
        if self.shared.stopping.has_changed().is_err() {
            return Err(HostError::new(format!("Host blocking executor is stopping: {name}")));
        }
        if state.queue.len() >= TASK_CAPACITY {
            return Err(HostError::new(format!("Host blocking queue capacity exhausted: {name}")));
        }
        state.queue.push_back(SyncTask {
            name: name.to_string(),
            work: task,
        });
        self.shared.wake.notify_one();

        // Maintain workers = min(limit, running + queued) so backlog is drained promptly without exceeding the cap.
        let mut spawnFailure: Option<String> = None;
        loop {
            let busy = state.workers.saturating_sub(state.idle);
            let target = (state.queue.len() + busy).min(self.shared.limit);
            if state.workers >= target {
                break;
            }
            state.workers += 1;
            let shared = self.shared.clone();
            let stack = if cfg!(feature = "esp32-compat") {
                2 * 1024 * 1024
            } else {
                shared.stackSize
            };
            match std::thread::Builder::new()
                .name("operit-b-sync".into())
                .stack_size(stack)
                .spawn(move || shared.runWorkerLoop())
            {
                Ok(thread) => drop(thread),
                Err(error) => {
                    state.workers -= 1;
                    spawnFailure = Some(error.to_string());
                    break;
                }
            }
        }
        if let Some(error) = spawnFailure {
            if state.workers == 0 {
                // No live worker exists to consume the closure: report honest rejection and retract it.
                let retracted = state.queue.len() == 1;
                if retracted {
                    state.queue.pop_back();
                }
                return Err(HostError::new(format!(
                    "Host blocking worker spawn failed for {name}: {error}"
                )));
            }
            // Existing workers still drain the queued closure; keep admission semantics truthful.
            self.shared.wake.notify_all();
            operit_host_api::logHostError(
                "HostRuntimePool",
                &format!("Host blocking worker creation limited to {} threads: {error}", state.workers),
            );
        }
        Ok(())
    }
}

impl SyncPoolShared {
    fn runWorkerLoop(self: Arc<Self>) {
        let stack = self.stackSize;
        let execute = || {
            super::runtime_task_scheduler::setManagedWorkerStack(stack >= 16 * 1024 * 1024);
            // Provide Tokio Handle context for closures that spawn futures, without a LocalSet.
            let _enter = self.runtime.enter();
            loop {
                let next = {
                    let mut state = self.inner.lock().unwrap_or_else(|error| error.into_inner());
                    loop {
                        if let Some(task) = state.queue.pop_front() {
                            break Some(task);
                        }
                        if self.stopping.has_changed().is_err() {
                            break None;
                        }
                        state.idle += 1;
                        let (guard, timeout) = self
                            .wake
                            .wait_timeout(state, Duration::from_millis(self.idleMs.max(1)))
                            .unwrap_or_else(|error| error.into_inner());
                        state = guard;
                        state.idle = state.idle.saturating_sub(1);
                        if timeout.timed_out() && state.queue.is_empty() {
                            break None;
                        }
                    }
                };
                let Some(task) = next else { break };
                let SyncTask { name, work } = task;
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
                    operit_host_api::logHostError(
                        "HostRuntimePool",
                        &format!("Host synchronous task panicked: {name}"),
                    );
                }
            }
        };
        #[cfg(feature = "esp32-compat")]
        if let Err(error) = crate::withStackBudget(stack, execute) {
            operit_host_api::logHostError(
                "HostRuntimePool",
                &format!("Host blocking worker stack allocation failed: {error}"),
            );
        }
        #[cfg(not(feature = "esp32-compat"))]
        execute();

        let mut state = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        state.workers = state.workers.saturating_sub(1);
        let needsReplacement = state.workers == 0
            && !state.queue.is_empty()
            && !self.stopping.has_changed().is_err();
        drop(state);
        if needsReplacement {
            // A worker exited via panic or early exit while work remains queued.
            self.spawnReplacement();
        }
    }

    fn spawnReplacement(self: &Arc<Self>) {
        let mut state = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        if state.queue.is_empty() || state.workers >= self.limit || self.stopping.has_changed().is_err() {
            return;
        }
        state.workers += 1;
        let shared = self.clone();
        let stack = if cfg!(feature = "esp32-compat") {
            2 * 1024 * 1024
        } else {
            shared.stackSize
        };
        if std::thread::Builder::new()
            .name("operit-b-sync".into())
            .stack_size(stack)
            .spawn(move || shared.runWorkerLoop())
            .is_err()
        {
            state.workers -= 1;
        }
    }
}

struct PollLease<'a> {
    executor: &'a Executor,
    worker: usize,
}

impl Drop for PollLease<'_> {
    /// Releases execution accounting after success, suspension or unwinding.
    fn drop(&mut self) {
        self.executor.finishPoll(self.worker);
    }
}

struct TrackedTask {
    future: Option<Pin<Box<dyn Future<Output = ()>>>>,
    executor: Arc<Executor>,
    worker: usize,
}

impl Future for TrackedTask {
    type Output = ();

    /// Announces synchronous execution before entering application code.
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        this.executor
            .state
            .lock()
            .expect("Host executor state")
            .workers[this.worker]
            .polling = true;
        this.executor.changed.notify_one();
        let _lease = PollLease {
            executor: &this.executor,
            worker: this.worker,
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
        self.executor
            .state
            .lock()
            .expect("Host executor state")
            .workers[self.worker]
            .polling = true;
        let dropped =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(self.future.take())));
        self.executor
            .state
            .lock()
            .expect("Host executor state")
            .workers[self.worker]
            .active -= 1;
        self.executor.finishPoll(self.worker);
        if dropped.is_err() {
            operit_host_api::logHostError("HostRuntimePool", "Host task destructor panicked");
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

    /// Synchronous park_timeout closures submitted through the public Blocking API never freeze
    /// sibling futures suspended on the LocalSet timers, nor delayed sync callbacks.
    #[test]
    fn synchronous_tasks_never_freeze_sibling_localset_timers() {
        use operit_host_api::HostRuntimeTaskSchedulerHost;
        let host = crate::NativeHostRuntimeTaskSchedulerHost::new();

        // First suspend an async task inside Blocking LocalSet so a worker has a parked timer.
        let (suspendedAt, suspendedRx) = mpsc::channel();
        let (wokeAt, wokeRx) = mpsc::channel();
        host.scheduleHostRuntimeBlockingAsyncTask(
            "suspended-timer-probe",
            Box::new(move || {
                Box::pin(async move {
                    let _ = suspendedAt.send(std::thread::current().id());
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    let _ = wokeAt.send(std::time::Instant::now());
                })
            }),
        )
        .unwrap();
        let suspendedThread = suspendedRx.recv_timeout(Duration::from_secs(3)).unwrap();
        std::thread::sleep(Duration::from_millis(20));

        // Now submit a synchronous park_timeout closure of 1.2s through scheduleHostRuntimeTask.
        let (parkEntered, parkEnteredRx) = mpsc::channel();
        let (parkExitAt, parkExitRx) = mpsc::channel();
        host.scheduleHostRuntimeTask(
            "long-sync-park-probe",
            Box::new(move || {
                let _ = parkEntered.send(std::thread::current().id());
                std::thread::park_timeout(Duration::from_millis(1200));
                let _ = parkExitAt.send(std::time::Instant::now());
            }),
        )
        .unwrap();
        let parkThread = parkEnteredRx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_ne!(
            parkThread, suspendedThread,
            "synchronous closure must not run on a LocalSet worker"
        );

        let woke = wokeRx.recv_timeout(Duration::from_millis(600)).expect(
            "suspended LocalSet timer must fire while synchronous closure is still parked"
        );
        let parkExit = parkExitRx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(
            woke < parkExit,
            "timer completion must precede end of 1.2s synchronous park"
        );

        // Delayed synchronous callbacks also run off LocalSet and fire on schedule.
        let (delayedThread, delayedRx) = mpsc::channel();
        host.scheduleDelayedHostRuntimeTask(
            "delayed-sync-park",
            20,
            Box::new(move || {
                std::thread::park_timeout(Duration::from_millis(300));
                let _ = delayedThread.send(std::thread::current().id());
            }),
        )
        .unwrap();
        assert!(delayedRx.recv_timeout(Duration::from_secs(2)).is_ok());
    }

    /// Synchronous pool capacity stays bounded under saturation, survives panics, and retires when idle.
    #[test]
    fn sync_pool_bounds_threads_survives_panics_and_retires_idle_workers() {
        let queue = executor(8, 40, Some(3));
        let sync = queue.forClass(ExecutionClass::Blocking);
        let (entered, enteredRx) = mpsc::channel();
        let mut releases = Vec::new();
        for i in 0..3 {
            let (release, wait) = mpsc::channel::<()>();
            releases.push(release);
            let entered = entered.clone();
            sync.sendSync("hold-sync", Box::new(move || {
                entered.send(i).unwrap();
                let _ = wait.recv_timeout(Duration::from_secs(5));
            }))
            .unwrap();
        }
        for _ in 0..3 {
            enteredRx.recv_timeout(Duration::from_secs(3)).unwrap();
        }

        // Excess synchronous work queues without exceeding 3 OS blocking threads.
        let (extraDone, extraRx) = mpsc::channel();
        for i in 0..10 {
            let extraDone = extraDone.clone();
            sync.sendSync("queued-sync", Box::new(move || {
                extraDone.send(i).unwrap();
            }))
            .unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            sync.owner.shared.syncPool.shared.inner.lock().unwrap().workers,
            3,
        );
        assert!(extraRx.try_recv().is_err());

        // Panic does not kill capacity or poison bookkeeping.
        sync.sendSync("panic-sync", Box::new(|| panic!("expected sync panic"))).unwrap();
        for release in releases {
            release.send(()).unwrap();
        }
        let mut seen = std::collections::HashSet::new();
        for _ in 0..10 {
            seen.insert(extraRx.recv_timeout(Duration::from_secs(3)).unwrap());
        }
        assert_eq!(seen.len(), 10);
        until(|| sync.owner.shared.syncPool.shared.inner.lock().unwrap().workers == 0);
    }
}
