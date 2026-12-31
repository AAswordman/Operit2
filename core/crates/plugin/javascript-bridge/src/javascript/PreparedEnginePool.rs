use std::collections::VecDeque;
use std::sync::Arc;

use arc_swap::ArcSwap;
use super::AtomicState::{TakeOnce, update};

use operit_host_api::HostRuntimeAsyncTask;
use tokio::sync::oneshot;

const READY_ENGINE_COUNT: usize = 4;
type Schedule = Arc<dyn Fn(HostRuntimeAsyncTask) -> Result<(), String> + Send + Sync>;
type Create<T> = Arc<dyn Fn() -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<T, String>> + Send + Sync>;

/// Keeps one execution wave of pristine resources ready using bounded Host tasks.
pub(super) struct PreparedEnginePool<T: Send> {
    state: ArcSwap<PoolState<T>>,
    create: Create<T>,
    schedule: Schedule,
}

struct PoolState<T: Send> {
    ready: VecDeque<Arc<TakeOnce<T>>>,
    creating: usize,
    waiters: VecDeque<Arc<TakeOnce<oneshot::Sender<Result<T, String>>>>>,
    error: Option<String>,
}

impl<T: Send> Clone for PoolState<T> {
    /// Shares resources and waiters between competing immutable snapshots.
    fn clone(&self) -> Self {
        Self {
            ready: self.ready.clone(),
            creating: self.creating,
            waiters: self.waiters.clone(),
            error: self.error.clone(),
        }
    }
}

impl<T: Send + 'static> PreparedEnginePool<T> {
    /// Starts bounded preparation immediately without binding any package owner.
    pub(super) fn new(create: Create<T>, schedule: Schedule) -> Arc<Self> {
        let pool = Arc::new(Self {
            state: ArcSwap::from_pointee(PoolState {
                ready: VecDeque::new(),
                creating: 0,
                waiters: VecDeque::new(),
                error: None,
            }),
            create,
            schedule,
        });
        pool.replenish();
        pool
    }

    /// Takes one ready resource or queues a cancellable asynchronous request.
    pub(super) fn request(self: &Arc<Self>) -> oneshot::Receiver<Result<T, String>> {
        let (sender, receiver) = oneshot::channel();
        let sender = Arc::new(TakeOnce::new(sender));
        let immediate = update(&self.state, |state| {
            if let Some(error) = &state.error {
                Some(Err(error.clone()))
            } else if let Some(engine) = state.ready.pop_front() {
                Some(Ok(engine))
            } else {
                state.waiters.push_back(sender.clone());
                None
            }
        });
        if let Some(result) = immediate {
            let result = result.map(|engine| engine.take().expect("Reserved prepared engine"));
            let _ = sender.take().expect("Unqueued prepared engine request").send(result);
        }
        self.replenish();
        receiver
    }

    /// Reserves creation slots before scheduling, so simultaneous requests cannot overfill.
    fn replenish(self: &Arc<Self>) {
        let slots = update(&self.state, |state| {
            if state.error.is_some() {
                return 0;
            }
            let slots = READY_ENGINE_COUNT - state.ready.len() - state.creating;
            state.creating += slots;
            slots
        });
        for _ in 0..slots {
            let weak = Arc::downgrade(self);
            let scheduled = (self.schedule)(Box::new(move || {
                Box::pin(async move {
                    // The provider may have shut down before this Host task started.
                    if let Some(pool) = weak.upgrade() {
                        let result = (pool.create)().await;
                        pool.complete(result);
                    }
                })
            }));
            if let Err(error) = scheduled {
                self.complete(Err(error));
            }
        }
    }

    /// Delivers a prepared resource in FIFO order and replenishes after every consumption.
    fn complete(self: &Arc<Self>, result: Result<T, String>) {
        let engine = match result {
            Ok(engine) => Arc::new(TakeOnce::new(engine)),
            Err(error) => {
                let (ready, waiters) = update(&self.state, |state| {
                    state.creating -= 1;
                    if state.error.is_some() {
                        return (VecDeque::new(), VecDeque::new());
                    }
                    state.error = Some(error.clone());
                    (std::mem::take(&mut state.ready), std::mem::take(&mut state.waiters))
                });
                for engine in ready {
                    drop(engine.take());
                }
                for waiter in waiters {
                    let _ = waiter.take().expect("Queued prepared engine request").send(Err(error.clone()));
                }
                return;
            }
        };
        self.deliver(engine);
    }

    /// Assigns the reserved resource to one waiter or publishes it to the ready queue.
    fn deliver(self: &Arc<Self>, mut engine: Arc<TakeOnce<T>>) {
        loop {
            let waiter = update(&self.state, |state| {
                if state.error.is_none() {
                    if let Some(waiter) = state.waiters.pop_front() {
                        return Some(waiter);
                    }
                    state.ready.push_back(engine.clone());
                }
                state.creating -= 1;
                None
            });
            let Some(waiter) = waiter else { return; };
            let sender = waiter.take().expect("Reserved prepared engine request");
            match sender.send(Ok(engine.take().expect("Reserved prepared engine"))) {
                Ok(()) => {
                    update(&self.state, |state| state.creating -= 1);
                    self.replenish();
                    return;
                }
                Err(Ok(returned)) => engine = Arc::new(TakeOnce::new(returned)),
                Err(Err(_)) => unreachable!("Only successful resources are delivered here"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Polls an immediate preparation fixture once.
    fn run_task(task: HostRuntimeAsyncTask) {
        let mut future = task();
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(future.as_mut().poll(&mut context).is_ready());
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture {
        pool: Arc<PreparedEnginePool<usize>>,
        tasks: Arc<Mutex<VecDeque<HostRuntimeAsyncTask>>>,
        creations: Arc<AtomicUsize>,
    }

    impl Fixture {
        /// Uses a deterministic task queue to exercise the production pool state machine.
        fn new() -> Self {
            let tasks = Arc::new(Mutex::new(VecDeque::<HostRuntimeAsyncTask>::new()));
            let creations = Arc::new(AtomicUsize::new(0));
            let queue = tasks.clone();
            let count = creations.clone();
            let pool = PreparedEnginePool::new(
                Arc::new(move || Box::pin(std::future::ready(Ok(count.fetch_add(1, Ordering::SeqCst))))),
                Arc::new(move |task| {
                    queue.lock().unwrap().push_back(task);
                    Ok(())
                }),
            );
            Self {
                pool,
                tasks,
                creations,
            }
        }

        /// Advances a single scheduled creation without sleeping or starting another executor.
        fn run(&self) {
            let task = self
                .tasks
                .lock()
                .unwrap()
                .pop_front()
                .expect("Expected a scheduled preparation");
            run_task(task);
        }
    }

    /// Startup fills the ready target and consuming one schedules exactly one replacement.
    #[test]
    fn prepares_ready_wave_and_replenishes_after_consumption() {
        let fixture = Fixture::new();
        assert_eq!(fixture.tasks.lock().unwrap().len(), READY_ENGINE_COUNT);
        for _ in 0..READY_ENGINE_COUNT {
            fixture.run();
        }
        let mut request = fixture.pool.request();
        assert_eq!(request.try_recv().unwrap().unwrap(), 0);
        assert_eq!(fixture.tasks.lock().unwrap().len(), 1);
        fixture.run();
        let state = fixture.pool.state.load();
        assert_eq!(state.ready.len(), READY_ENGINE_COUNT);
        assert_eq!(state.creating, 0);
    }

    /// Burst requests await bounded preparation in order, including a cancelled waiter.
    #[test]
    fn burst_waits_without_overfilling_and_skips_cancelled_waiters() {
        let fixture = Fixture::new();
        let cancelled = fixture.pool.request();
        let mut first = fixture.pool.request();
        let mut second = fixture.pool.request();
        drop(cancelled);
        assert_eq!(fixture.tasks.lock().unwrap().len(), READY_ENGINE_COUNT);
        fixture.run();
        fixture.run();
        assert_eq!(first.try_recv().unwrap().unwrap(), 0);
        assert_eq!(second.try_recv().unwrap().unwrap(), 1);
        for _ in 0..READY_ENGINE_COUNT {
            fixture.run();
        }
        assert_eq!(fixture.creations.load(Ordering::SeqCst), READY_ENGINE_COUNT + 2);
        assert_eq!(fixture.pool.state.load().ready.len(), READY_ENGINE_COUNT);
    }

    /// Preparation failures reject current and future requests without hidden retries.
    #[test]
    fn preparation_error_is_retained_and_reported() {
        let tasks = Arc::new(Mutex::new(VecDeque::<HostRuntimeAsyncTask>::new()));
        let queue = tasks.clone();
        let pool = PreparedEnginePool::<usize>::new(
            Arc::new(|| Box::pin(std::future::ready(Err("bootstrap failed".into())))),
            Arc::new(move |task| {
                queue.lock().unwrap().push_back(task);
                Ok(())
            }),
        );
        let mut waiting = pool.request();
        let task = tasks.lock().unwrap().pop_front().unwrap();
        run_task(task);
        assert_eq!(waiting.try_recv().unwrap().unwrap_err(), "bootstrap failed");
        assert_eq!(
            pool.request().try_recv().unwrap().unwrap_err(),
            "bootstrap failed"
        );
        while let Some(task) = { tasks.lock().unwrap().pop_front() } {
            run_task(task);
        }
        assert!(tasks.lock().unwrap().is_empty());
        assert_eq!(pool.state.load().creating, 0);
    }

    /// Host scheduling errors are surfaced before any request can become stranded.
    #[test]
    fn scheduling_error_rejects_acquisition() {
        let pool = PreparedEnginePool::<usize>::new(
            Arc::new(|| Box::pin(std::future::ready(Ok(0)))),
            Arc::new(|_| Err("scheduler stopped".into())),
        );
        assert_eq!(
            pool.request().try_recv().unwrap().unwrap_err(),
            "scheduler stopped"
        );
        assert_eq!(pool.state.load().creating, 0);
    }

    struct DropProbe(Arc<AtomicUsize>);

    impl Drop for DropProbe {
        /// Counts release of an owned pristine resource without starting a native runtime.
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Cancelled ready delivery and provider shutdown both destroy owned resources.
    #[test]
    fn cancellation_and_shutdown_release_ready_resources() {
        let tasks = Arc::new(Mutex::new(VecDeque::<HostRuntimeAsyncTask>::new()));
        let destroyed = Arc::new(AtomicUsize::new(0));
        let queue = tasks.clone();
        let drops = destroyed.clone();
        let pool = PreparedEnginePool::new(
            Arc::new(move || Box::pin(std::future::ready(Ok(DropProbe(drops.clone()))))),
            Arc::new(move |task| {
                queue.lock().unwrap().push_back(task);
                Ok(())
            }),
        );
        for _ in 0..READY_ENGINE_COUNT {
            let task = tasks.lock().unwrap().pop_front().unwrap();
            run_task(task);
        }
        drop(pool.request());
        assert_eq!(destroyed.load(Ordering::SeqCst), 1);
        drop(pool);
        assert_eq!(destroyed.load(Ordering::SeqCst), READY_ENGINE_COUNT);
        let task = tasks.lock().unwrap().pop_front().unwrap();
        run_task(task);
        assert_eq!(destroyed.load(Ordering::SeqCst), READY_ENGINE_COUNT);
    }

    /// Provider shutdown releases ready resources and queued tasks do not create new ones.
    #[test]
    fn shutdown_cancels_unstarted_preparation() {
        let fixture = Fixture::new();
        let Fixture {
            pool,
            tasks,
            creations,
        } = fixture;
        drop(pool);
        while let Some(task) = { tasks.lock().unwrap().pop_front() } {
            run_task(task);
        }
        assert_eq!(creations.load(Ordering::SeqCst), 0);
    }
}
