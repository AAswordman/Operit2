//! Routes every native task through one process-owned Host executor.

use crate::task_executor::{ExecutionClass, RuntimeTaskQueue};
use operit_host_api::{
    HostError, HostResult, HostRuntimeAsyncTask, HostRuntimePooledTask, HostRuntimeTask,
    HostRuntimeTaskSchedulerHost, HostRuntimeTurnFuture,
};
use std::sync::{Mutex, OnceLock};

tokio::task_local! {
    static SYNCHRONIZATION: ();
}

thread_local! {
    static HOST_RUNTIME_WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Identifies workers whose native stack reservation is owned by this scheduler.
pub(crate) fn hasManagedWorkerStack() -> bool {
    HOST_RUNTIME_WORKER.get()
}

/// Publishes the stack reservation before executing a Host-owned LocalSet.
pub(crate) fn setManagedWorkerStack(managed: bool) {
    HOST_RUNTIME_WORKER.set(managed);
}

/// Publishes only successful initialization; a resource error never poisons future submissions.
fn runtimeTaskQueue(class: ExecutionClass) -> HostResult<RuntimeTaskQueue> {
    static EXECUTOR: OnceLock<RuntimeTaskQueue> = OnceLock::new();
    if let Some(queue) = EXECUTOR.get() { return Ok(queue.forClass(class)); }
    static INITIALIZE: Mutex<()> = Mutex::new(());
    let _initializing = INITIALIZE.lock().expect("native Host executor initialization");
    if EXECUTOR.get().is_none() {
        let _ = EXECUTOR.set(RuntimeTaskQueue::native()?);
    }
    Ok(EXECUTOR.get().expect("initialized Host executor").forClass(class))
}

/// Adds diagnostics and asynchronously admits one task to the common Host queue.
#[track_caller]
fn schedule(class: ExecutionClass, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
    runtimeTaskQueue(class)?
        .send(crate::task_poll_monitor::monitorTask(name, task)?)
        .map_err(|_| HostError::new(format!("Host task admission capacity exhausted: {name}")))
}

/// Admits a Send continuation whose suspended waits retain no physical worker lease.
#[track_caller]
pub(crate) fn scheduleMovableTask(
    class: ExecutionClass,
    name: &str,
    task: HostRuntimePooledTask,
) -> HostResult<()> {
    runtimeTaskQueue(class)?.schedulePooled(name, None, task)
}

/// Runs diagnostics on the existing I/O supervisor without allocating an observer thread.
pub(crate) fn scheduleObserver(
    task: impl std::future::Future<Output = ()> + Send + 'static,
) -> HostResult<()> {
    #[cfg(any(feature = "esp32-compat", target_os = "espidf"))]
    crate::LocalHostRuntimeTaskSchedulerHost::new()?.spawnObserver(task);
    #[cfg(not(any(feature = "esp32-compat", target_os = "espidf")))]
    runtimeTaskQueue(ExecutionClass::Cooperative)?.spawnObserver(task);
    Ok(())
}

/// Supplies task admission, timers and execution constraints through the native Host boundary.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeHostRuntimeTaskSchedulerHost;

impl NativeHostRuntimeTaskSchedulerHost {
    /// Creates a lightweight handle; resources are allocated on first submission.
    pub fn new() -> Self {
        Self
    }

    /// Shares cooperative workers and the central I/O driver with ordinary asynchronous tasks.
    pub fn scheduleNetworkAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        #[cfg(feature = "esp32-compat")]
        {
            crate::LocalHostRuntimeTaskSchedulerHost::new()?
                .scheduleHostRuntimeAsyncTask(name, task)
        }
        #[cfg(not(feature = "esp32-compat"))]
        {
            schedule(ExecutionClass::Cooperative, name, task)
        }
    }

    /// Preserve the caller's execution class across the asynchronous storage handoff.
    /// Background synchronization cannot consume the workers serving foreground SQL and files.
    pub fn scheduleStorageTask(&self, name: &'static str, task: HostRuntimePooledTask) -> HostRuntimeTurnFuture {
        let background = SYNCHRONIZATION.try_with(|_| ()).is_ok();
        let class = if background { ExecutionClass::Synchronization } else { ExecutionClass::Dependency };
        Box::pin(async move {
            let queue = runtimeTaskQueue(class)?;
            queue.sendStorage(Box::new(move || Box::pin(async move {
                let _span = operit_host_api::profile::Span::new("task", name, None);
                if background { SYNCHRONIZATION.scope((), task).await; } else { task.await; }
            }))).await
        })
    }

    /// Admits owner callbacks with dependency capacity available to synchronous Host callers.
    pub fn scheduleOwnerTask(&self, name: &str, task: HostRuntimeTask) -> HostResult<()> {
        schedule(
            ExecutionClass::Dependency,
            name,
            Box::new(move || {
                Box::pin(async move {
                    task();
                })
            }),
        )
    }

    /// Preserves affine state ownership and compilation progress without owning feature threads.
    pub fn scheduleJavaScriptStateTask(
        &self,
        name: &str,
        kind: operit_host_api::HostJavaScriptRuntimeStateKind,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        let class = match kind {
            operit_host_api::HostJavaScriptRuntimeStateKind::Execution => ExecutionClass::Affine,
            operit_host_api::HostJavaScriptRuntimeStateKind::Compilation => {
                ExecutionClass::Dependency
            }
        };
        schedule(class, name, task)
    }

    /// Admits one unavoidable synchronous OS service to bounded execution capacity.
    pub fn scheduleServiceTask(&self, name: &str, task: HostRuntimeTask) -> HostResult<()> {
        self.scheduleServiceTasks(name, vec![task])
    }

    /// Reserves the whole service pipeline before any component is visible to the supervisor.
    pub fn scheduleServiceTasks(&self, name: &str, tasks: Vec<HostRuntimeTask>) -> HostResult<()> {
        if tasks.is_empty() {
            return Err(HostError::new("Host service group is empty"));
        }
        let tasks = tasks
            .into_iter()
            .map(|task| {
                Box::new(
                    move || -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
                        Box::pin(async move {
                            task();
                        })
                    },
                ) as HostRuntimeAsyncTask
            })
            .collect();
        runtimeTaskQueue(ExecutionClass::Service)?
            .sendMany(tasks)
            .map_err(|_| {
                HostError::new(format!("Host service admission capacity exhausted: {name}"))
            })
    }

    /// Keeps platform-affine APIs on one stable leased worker within the common thread budget.
    pub fn runPlatformTask<T: Send + 'static>(
        &self,
        name: &str,
        work: impl FnOnce() -> HostResult<T> + Send + 'static,
    ) -> HostResult<T> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        schedule(
            ExecutionClass::Platform,
            name,
            Box::new(move || {
                Box::pin(async move {
                    let _ = sender.send(work());
                })
            }),
        )?;
        receiver
            .recv()
            .map_err(|error| HostError::new(format!("platform task stopped: {error}")))?
    }

    /// Bridges an explicitly synchronous Host API while its network future uses asynchronous I/O.
    pub fn runNetworkTask<T, F>(
        &self,
        name: &str,
        factory: impl FnOnce() -> F + Send + 'static,
    ) -> HostResult<T>
    where
        T: Send + 'static,
        F: std::future::Future<Output = HostResult<T>> + 'static,
    {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        self.scheduleNetworkAsyncTask(
            name,
            Box::new(move || {
                Box::pin(async move {
                    let _ = sender.send(factory().await);
                })
            }),
        )?;
        receiver
            .recv()
            .map_err(|error| HostError::new(format!("network task stopped: {error}")))?
    }
}

impl HostRuntimeTaskSchedulerHost for NativeHostRuntimeTaskSchedulerHost {
    /// Identifies this owner without sampling process counters.
    #[cfg(any(windows, all(unix, not(target_os = "espidf"))))]
    fn runtimeProcessId(&self) -> Option<u32> { Some(std::process::id()) }

    /// Signal zero checks for existence without delivering a signal or waiting.
    #[cfg(all(unix, not(target_os = "espidf")))]
    fn processHasExited(&self, pid: u32) -> bool {
        let Ok(pid) = libc::pid_t::try_from(pid) else { return false; };
        // SAFETY: only positive process IDs are queried, with no signal delivery.
        pid > 0 && unsafe { libc::kill(pid, 0) } == -1
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }

    /// Windows distinguishes a nonexistent process from one we cannot inspect.
    #[cfg(windows)]
    fn processHasExited(&self, pid: u32) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_INVALID_PARAMETER};
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        // SAFETY: a successful query returns one owned handle, closed exactly once here.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() { return GetLastError() == ERROR_INVALID_PARAMETER; }
            CloseHandle(handle);
            false
        }
    }

    /// Collects process data only for explicitly requested profiler samples.
    fn performanceSample(&self, threads: bool) -> HostResult<operit_host_api::HostProcessSample> {
        crate::performance::sample(threads)
    }

    /// Correlates a task poll with the actual executing OS thread.
    fn performanceThreadId(&self) -> Option<u64> {
        crate::performance::thread_id()
    }

    /// Uses the shared high-resolution monotonic timeline.
    fn performanceMicros(&self) -> HostResult<u64> {
        Ok(crate::performance::micros())
    }

    /// Reads the process-local monotonic clock shared by all native Host tasks.
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        Ok(START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u64)
    }

    /// Admits synchronous work without blocking task submission or cooperative execution.
    fn scheduleHostRuntimeTask(&self, name: &str, task: HostRuntimeTask) -> HostResult<()> {
        schedule(
            ExecutionClass::Blocking,
            name,
            Box::new(move || {
                Box::pin(async move {
                    task();
                })
            }),
        )
    }

    /// Admits an affine asynchronous factory to the common cooperative queue.
    fn scheduleHostRuntimeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        schedule(ExecutionClass::Cooperative, name, task)
    }

    /// Keeps possibly blocking polls from retaining workers that own cooperative futures.
    fn scheduleHostRuntimeBlockingAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        schedule(ExecutionClass::Blocking, name, task)
    }

    /// Keep long synchronization polls off workers that own foreground calls.
    fn scheduleSynchronizationTask(&self, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        schedule(ExecutionClass::Synchronization, name, Box::new(move || {
            Box::pin(SYNCHRONIZATION.scope((), async move { task().await }))
        }))
    }

    /// Uses the same admission path as ordinary asynchronous and network work.
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }

    /// Admits movable continuations without reserving an owner while they await a wake.
    fn scheduleHostRuntimePooledTask(
        &self,
        name: &str,
        opening: Option<HostRuntimeAsyncTask>,
        task: HostRuntimePooledTask,
    ) -> HostResult<()> {
        let class = if opening.is_some() {
            ExecutionClass::Blocking
        } else {
            ExecutionClass::Cooperative
        };
        runtimeTaskQueue(class)?.schedulePooled(name, opening, task)
    }

    /// Suspends a deadline through the central timer before executing its synchronous callback.
    fn scheduleDelayedHostRuntimeTask(
        &self,
        name: &str,
        delayMs: u64,
        task: HostRuntimeTask,
    ) -> HostResult<()> {
        let factory = Box::new(
            move || -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
                Box::pin(async move {
                    task();
                })
            },
        );
        runtimeTaskQueue(ExecutionClass::Blocking)?.sendDelayed(
            name,
            delayMs,
            crate::task_poll_monitor::monitorTask(name, factory)?,
        )
    }

    /// Registers one delay on the shared Host event driver without reserving a worker thread.
    fn waitForHostRuntimeDelay(&self, delayMs: u64) -> HostRuntimeTurnFuture {
        Box::pin(async move {
            tokio::time::sleep(std::time::Duration::from_millis(delayMs)).await;
            Ok(())
        })
    }
}

#[cfg(all(test, feature = "javascript"))]
mod state_scheduler_tests {
    use super::*;
    use operit_host_api::{
        HostJavaScriptExecutionInterrupt, HostJavaScriptRuntime, HostJavaScriptRuntimeHost,
        HostJavaScriptRuntimeStateKind,
    };
    use std::{sync::mpsc, thread::ThreadId, time::Duration};

    struct Realm {
        owner: ThreadId,
        runtime: Box<dyn HostJavaScriptRuntime>,
        dropped: mpsc::Sender<ThreadId>,
    }

    impl Drop for Realm {
        /// Verifies V8 state destruction remains on the same physical owner as construction.
        fn drop(&mut self) {
            assert_eq!(self.owner, std::thread::current().id());
            self.dropped.send(self.owner).unwrap();
        }
    }

    /// Exercises the actual Host state mailbox and V8 across asynchronous suspension and teardown.
    #[test]
    fn v8_state_execution_and_destruction_keep_the_shared_worker_owner() {
        let host = crate::NativeHostJavaScriptRuntimeHost::new();
        let factory = host.clone();
        let (dropped, destroyed) = mpsc::channel();
        let handle = host
            .createHostJavaScriptRuntimeState(
                "shared-v8-state",
                HostJavaScriptRuntimeStateKind::Execution,
                Box::new(move || {
                    Ok(Box::new(Realm {
                        owner: std::thread::current().id(),
                        runtime: factory.createHostJavaScriptRuntime()?,
                        dropped,
                    }))
                }),
            )
            .unwrap();
        let worker = host.clone();
        let (sent, received) = mpsc::channel();
        NativeHostRuntimeTaskSchedulerHost
            .scheduleHostRuntimeBlockingAsyncTask(
                "shared-v8-caller",
                Box::new(move || {
                    Box::pin(async move {
                        let result = worker
                            .executeHostJavaScriptRuntimeStateAsyncTask(
                                handle,
                                HostJavaScriptExecutionInterrupt::unlimited(),
                                Box::new(|state, _| {
                                    Box::pin(async move {
                                        let state = state.downcast_mut::<Realm>().unwrap();
                                        NativeHostRuntimeTaskSchedulerHost
                                            .waitForHostRuntimeDelay(2)
                                            .await?;
                                        assert_eq!(state.owner, std::thread::current().id());
                                        let value = state.runtime.evaluateHostJavaScriptString(
                                            "shared-v8",
                                            "String(6*7)",
                                        )?;
                                        Ok(Box::new((state.owner, value))
                                            as operit_host_api::HostJavaScriptRuntimeStateOutput)
                                    })
                                }),
                            )
                            .await
                            .unwrap();
                        sent.send(*result.downcast::<(ThreadId, String)>().unwrap())
                            .unwrap();
                    })
                }),
            )
            .unwrap();
        let (owner, result) = received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(result, "42");
        host.destroyHostJavaScriptRuntimeState(handle).unwrap();
        assert_eq!(
            owner,
            destroyed.recv_timeout(Duration::from_secs(5)).unwrap()
        );
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    use std::{rc::Rc, sync::mpsc, time::Duration};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    /// Waits for one pooled request to finish before accessing shared resources.
    fn runRequest(task: HostRuntimeAsyncTask) {
        let (done, completion) = mpsc::channel();
        NativeHostRuntimeTaskSchedulerHost
            .scheduleHostRuntimeAsyncTask(
                "test-request",
                Box::new(move || {
                    Box::pin(async move {
                        task().await;
                        done.send(()).unwrap();
                    })
                }),
            )
            .unwrap();
        completion.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    /// Verifies socket I/O remains valid after the creating request ends.
    #[test]
    fn connectionSurvivesBetweenRequests() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (sender, receiver) = mpsc::channel();
        runRequest(Box::new(move || {
            Box::pin(async move {
                let stream = tokio::net::TcpStream::connect(address).await.unwrap();
                sender.send(stream).unwrap();
            })
        }));
        let mut stream = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        runRequest(Box::new(move || {
            Box::pin(async move {
                // Start/finish pairing must be able to use the very same socket.
                std::io::Write::write_all(&mut peer, b"code").unwrap();
                let mut received = [0; 4];
                tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut received))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(&received, b"code");
                stream.write_all(b"done").await.unwrap();
            })
        }));
    }

    /// Verifies spawned receivers outlive their initiating request.
    #[test]
    fn spawnedReceiverSurvivesRequestCompletion() {
        let (release, released) = tokio::sync::oneshot::channel();
        let (done, completion) = mpsc::channel();
        runRequest(Box::new(move || {
            Box::pin(async move {
                tokio::spawn(async move {
                    released.await.unwrap();
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    done.send(()).unwrap();
                });
            })
        }));
        release
            .send(())
            .expect("receiver was aborted when request ended");
        completion.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    /// Verifies non-Send futures remain on the same pooled owner across waits.
    #[test]
    fn requestFutureCanRemainNonSend() {
        runRequest(Box::new(|| {
            Box::pin(async {
                let local = Rc::new(42);
                let thread = std::thread::current().id();
                tokio::time::sleep(Duration::from_millis(1)).await;
                assert_eq!(*local, 42);
                assert_eq!(std::thread::current().id(), thread);
            })
        }));
    }
}

#[cfg(test)]
mod timer_clock_tests {
    use super::*;

    /// Verifies wall-clock timestamps are not used and readings advance with native delays.
    #[test]
    fn scheduler_clock_is_monotonic_and_shared_between_instances() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
        let before = scheduler.monotonicTimeMillis().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let after = NativeHostRuntimeTaskSchedulerHost::new()
            .monotonicTimeMillis()
            .unwrap();
        assert!(after >= before + 1);
    }

    /// Verifies the local executor and its delegated timer use the same clock origin.
    #[test]
    fn local_scheduler_uses_the_native_timer_clock() {
        let local = crate::LocalHostRuntimeTaskSchedulerHost::new().unwrap();
        let before = NativeHostRuntimeTaskSchedulerHost
            .monotonicTimeMillis()
            .unwrap();
        let now = local.monotonicTimeMillis().unwrap();
        let after = NativeHostRuntimeTaskSchedulerHost
            .monotonicTimeMillis()
            .unwrap();
        assert!(before <= now && now <= after);
    }
}

#[cfg(test)]
mod cooperative_tests {
    use super::*;
    use std::{collections::HashSet, rc::Rc, sync::mpsc, time::Duration};

    /// Verifies cooperative tasks share the native pool and keep non-Send values affine.
    #[test]
    fn cooperative_tasks_reuse_threads_and_keep_non_send_futures_affine() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost;
        let (send, receive) = mpsc::channel();
        for _ in 0..64 {
            let send = send.clone();
            scheduler
                .scheduleHostRuntimeCooperativeAsyncTask(
                    "test-cooperative",
                    Box::new(move || {
                        Box::pin(async move {
                            let local = Rc::new(7);
                            let thread = std::thread::current().id();
                            tokio::time::sleep(Duration::from_millis(1)).await;
                            assert_eq!(thread, std::thread::current().id());
                            assert_eq!(*local, 7);
                            send.send(thread).unwrap();
                        })
                    }),
                )
                .unwrap();
        }
        let threads = (0..64)
            .map(|_| receive.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect::<HashSet<_>>();
        assert!(threads.len() <= 3);
    }

    /// Verifies suspended work leaves every owner available to another ready task.
    #[test]
    fn cooperative_waiting_task_does_not_block_other_tasks_on_the_same_worker() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost;
        let (release, wait) = tokio::sync::oneshot::channel();
        let (done, receive) = mpsc::channel();
        scheduler
            .scheduleHostRuntimeCooperativeAsyncTask(
                "waiting",
                Box::new(move || {
                    Box::pin(async move {
                        wait.await.unwrap();
                    })
                }),
            )
            .unwrap();
        // Cover the whole pool so ready tasks also reach the waiting task's owner.
        for _ in 0..3 {
            let done = done.clone();
            scheduler
                .scheduleHostRuntimeCooperativeAsyncTask(
                    "ready",
                    Box::new(move || {
                        Box::pin(async move {
                            done.send(()).unwrap();
                        })
                    }),
                )
                .unwrap();
        }
        for _ in 0..3 {
            receive.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        release.send(()).unwrap();
    }

    /// Verifies a panicking factory cannot destroy a worker or force a new thread.
    #[test]
    fn cooperative_factory_panic_does_not_kill_its_owner_thread() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost;
        let (entered, receive) = mpsc::channel();
        scheduler
            .scheduleHostRuntimeCooperativeAsyncTask(
                "panicking-factory",
                Box::new(move || {
                    entered.send(std::thread::current().id()).unwrap();
                    panic!("test task factory panic");
                }),
            )
            .unwrap();
        let original = receive.recv_timeout(Duration::from_secs(5)).unwrap();
        let (done, receive) = mpsc::channel();
        // Enough consecutive submissions to cover all owners, even when other
        // scheduler tests concurrently advance the round-robin index.
        for _ in 0..64 {
            let done = done.clone();
            scheduler
                .scheduleHostRuntimeCooperativeAsyncTask(
                    "after-panic",
                    Box::new(move || {
                        Box::pin(async move {
                            done.send(std::thread::current().id()).unwrap();
                        })
                    }),
                )
                .unwrap();
        }
        let threads = (0..64)
            .map(|_| receive.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect::<HashSet<_>>();
        assert!(threads.contains(&original));
        assert!(threads.len() <= 3);
    }

    /// Verifies spawned I/O children survive the completion of their parent request.
    #[test]
    fn cooperative_spawned_io_child_survives_parent_completion() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost;
        let (release, wait) = tokio::sync::oneshot::channel();
        let (done, receive) = mpsc::channel();
        scheduler
            .scheduleHostRuntimeCooperativeAsyncTask(
                "parent",
                Box::new(move || {
                    Box::pin(async move {
                        tokio::spawn(async move {
                            wait.await.unwrap();
                            tokio::time::sleep(Duration::from_millis(1)).await;
                            done.send(()).unwrap();
                        });
                    })
                }),
            )
            .unwrap();
        release.send(()).unwrap();
        receive.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}

#[cfg(test)]
mod javascript_dependency_tests {
    use super::*;
    use operit_host_api::HostJavaScriptRuntimeStateKind;
    use std::sync::mpsc;
    use std::time::Duration;

    /// Independent compiler tasks must enter four distinct workers before any task can finish.
    #[test]
    fn compilation_tasks_execute_on_all_workers_in_parallel() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
        let (entered, started) = mpsc::channel();
        let mut releases = Vec::new();
        for _ in 0..4 {
            let (release, waiting) = mpsc::channel::<()>();
            releases.push(release);
            let entered = entered.clone();
            scheduler
                .scheduleJavaScriptStateTask(
                    "compiler-parallel-probe",
                    HostJavaScriptRuntimeStateKind::Compilation,
                    Box::new(move || {
                        Box::pin(async move {
                            entered.send(std::thread::current().id()).unwrap();
                            let _ = waiting.recv();
                        })
                    }),
                )
                .unwrap();
        }
        let owners = (0..4)
            .map(|_| started.recv_timeout(Duration::from_secs(5)))
            .collect::<Result<std::collections::HashSet<_>, _>>();
        drop(releases);
        assert_eq!(
            owners
                .expect("Compiler tasks serialized on fewer workers")
                .len(),
            4
        );
    }

    /// Compiles source while every script worker synchronously waits for compilation capacity.
    #[test]
    fn compilation_progresses_with_all_execution_workers_waiting() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
        let (ready, started) = mpsc::channel();
        let (done, completed) = mpsc::channel();
        let mut releases = Vec::new();
        for _ in 0..4 {
            let (release, released) = mpsc::channel();
            releases.push(release);
            let ready = ready.clone();
            let done = done.clone();
            scheduler
                .scheduleJavaScriptStateTask(
                    "waiting-script",
                    HostJavaScriptRuntimeStateKind::Execution,
                    Box::new(move || {
                        Box::pin(async move {
                            ready.send(()).unwrap();
                            released.recv_timeout(Duration::from_secs(3)).unwrap();
                            let (compiled, result) = mpsc::channel();
                            scheduler
                                .scheduleJavaScriptStateTask(
                                    "source-compiler",
                                    HostJavaScriptRuntimeStateKind::Compilation,
                                    Box::new(move || {
                                        Box::pin(async move {
                                            compiled.send(()).unwrap();
                                        })
                                    }),
                                )
                                .unwrap();
                            let result = result.recv_timeout(Duration::from_secs(3));
                            done.send(result).unwrap();
                        })
                    }),
                )
                .unwrap();
        }
        for _ in 0..4 {
            started.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        for release in releases {
            release.send(()).unwrap();
        }
        for _ in 0..4 {
            completed
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap();
        }
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// Network waits share the bounded cooperative workers instead of owning a feature pool.
    #[test]
    fn network_futures_share_cooperative_workers() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
        let (sender, receiver) = mpsc::channel();
        let mut releases = Vec::new();
        for _ in 0..128 {
            let (release, wait) = tokio::sync::oneshot::channel();
            releases.push(release);
            let sender = sender.clone();
            scheduler
                .scheduleNetworkAsyncTask(
                    "network-affinity",
                    Box::new(move || {
                        Box::pin(async move {
                            let owner = std::thread::current().id();
                            sender
                                .send((owner, std::thread::current().name().unwrap().to_owned()))
                                .unwrap();
                            wait.await.unwrap();
                            assert_eq!(owner, std::thread::current().id());
                            sender
                                .send((owner, std::thread::current().name().unwrap().to_owned()))
                                .unwrap();
                        })
                    }),
                )
                .unwrap();
        }
        let owners = (0..128)
            .map(|_| receiver.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect::<std::collections::HashSet<_>>();
        assert!(!owners.is_empty() && owners.len() <= 3);
        let worker_count = if cfg!(feature = "esp32-compat") { 1 } else { 3 };
        assert!(owners.len() <= worker_count);
        assert!(owners.iter().all(|(_, name)| name.starts_with("operit-w-")));
        for release in releases {
            release.send(()).unwrap();
        }
        for _ in 0..128 {
            assert!(owners.contains(&receiver.recv_timeout(Duration::from_secs(5)).unwrap()));
        }
    }

    /// An oversized service group must fail before any of its jobs can start.
    #[test]
    fn service_group_reservation_is_atomic() {
        let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
        let (sender, receiver) = mpsc::channel();
        let too_many = (0..16 + 1)
            .map(|_| {
                let sender = sender.clone();
                Box::new(move || {
                    sender.send(()).unwrap();
                }) as HostRuntimeTask
            })
            .collect();
        assert!(scheduler
            .scheduleServiceTasks("oversized", too_many)
            .is_err());
        assert!(receiver.try_recv().is_err());
        let mut releases = Vec::new();
        let admitted = (0..16)
            .map(|_| {
                let sender = sender.clone();
                let (release, wait) = mpsc::channel();
                releases.push(release);
                Box::new(move || {
                    sender.send(()).unwrap();
                    let _ = wait.recv_timeout(Duration::from_secs(5));
                }) as HostRuntimeTask
            })
            .collect();
        scheduler
            .scheduleServiceTasks("complete-pipeline", admitted)
            .unwrap();
        for _ in 0..16 {
            receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        let rejected = scheduler.scheduleServiceTask(
            "over-capacity",
            Box::new(|| panic!("rejected task started")),
        );
        for release in releases {
            release.send(()).unwrap();
        }
        assert!(rejected.is_err());
    }

    /// Releasing a non-global scheduler stops workers and drops their suspended futures.
    #[test]
    fn dropping_pool_releases_affine_tasks() {
        struct Released(mpsc::Sender<()>);
        impl Drop for Released {
            /// Reports destruction of a worker-owned future.
            fn drop(&mut self) {
                self.0.send(()).unwrap();
            }
        }
        let pool =
            RuntimeTaskQueue::new(2, 2 * 1024 * 1024, 2 * 1024 * 1024, false, 30_000, Some(2))
                .unwrap();
        let (started, ready) = mpsc::channel();
        let (released, dropped) = mpsc::channel();
        for _ in 0..2 {
            let started = started.clone();
            let released = released.clone();
            pool.send(Box::new(move || {
                Box::pin(async move {
                    let _released = Released(released);
                    started.send(()).unwrap();
                    std::future::pending::<()>().await;
                })
            }))
            .unwrap();
        }
        for _ in 0..2 {
            ready.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        drop(pool);
        for _ in 0..2 {
            dropped.recv_timeout(Duration::from_secs(3)).unwrap();
        }
    }
}
