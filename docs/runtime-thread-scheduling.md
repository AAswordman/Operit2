# Native Host thread scheduling

`NativeHostRuntimeTaskSchedulerHost` admits tasks to one process-owned executor in
`hosts/common/operit-host-native-scheduler`. Network, JavaScript, compilation,
owner callbacks, services and platform calls do not construct their own pools.

## Resource ownership

- One `operit-io` thread owns the Tokio runtime, I/O reactor, timers, worker
  supervisor and asynchronous ANR observer. Its runtime uses the current-thread
  executor. Worker handles share this runtime; cloning a handle creates no new
  reactor or file descriptor.
- Up to **36** `operit-w-*` threads execute admitted work. The supervisor creates
  workers only for runnable demand. A worker whose affine tasks have completed
  can immediately serve another execution class. A worker with no remaining
  tasks retires after 30 seconds. OS thread completion is joined before its
  slot can be reused.
- Tokio's synchronous helpers, used by facilities such as asynchronous file
  operations, have a process-executor limit of **2**. They belong to the shared
  runtime, rather than to each worker. Consequently this native Host executor
  has a ceiling of **39 threads**, including its driver. Flutter, V8, multimedia
  libraries and other owners' threads are outside this budget.
- Admission has a global ceiling of **4096 live tasks**, including suspended
  movable continuations, affine tasks and delayed callbacks. An opener and its
  continuation are admitted atomically. Full admission returns an error without
  blocking the submitting thread or creating extra capacity.

The previous implementation could create 69 business workers, with one runtime
per worker. The new worker ceiling is a limit, not a startup allocation. Creating
a scheduler handle or using another feature does not preallocate its class limit.

## Execution constraints

The shared queue carries execution constraints to prevent dependency starvation.
These constraints own neither threads nor runtimes:

| Constraint | Concurrent worker leases | Purpose |
| --- | ---: | --- |
| Cooperative | 3 | Ordinary async work, network I/O, descriptor readiness and movable source polls |
| Blocking | 8 | Existing Host calls and business polls that can synchronously block |
| Affine | 4 | JS execution states whose callers may be waiting for their results |
| Dependency | 4 | Compilation and owner callbacks awaited by other execution classes |
| Service | 16 | Unavoidable blocking OS service loops; groups reserve admission together |
| Platform | 1 | OS APIs with process-lifetime thread affinity, including Windows MCI |

Their concurrent ceilings add up to 36. When business and service tasks occupy
their allowances, cooperative and dependency work can still obtain workers.
An idle physical worker can take any constraint with a compatible stack budget;
it has no persistent feature identity. While a non-Send future is live, its
worker retains the appropriate constraint so a blocking task cannot be assigned
alongside an unrelated cooperative future. Multiple suspended affine futures
can share a worker.

The platform constraint keeps its first worker leased for process-lifetime APIs
that store state in the calling OS thread. It does not create a separate pool.
Movable continuations retain no worker lease across `Pending` and can resume on
another eligible worker. Repeated wakes coalesce, including wakes racing a poll.
The native event-schedule coordinator and JS deadline listeners use these movable
continuations, so their long-lived timer/channel waits do not retain idle workers.

## Asynchronous entry and completion

Submitting a task appends its factory to the shared queue and notifies the
supervisor. It does not wait for a thread to start, a queue to drain or a result.
The supervisor transfers ready work to worker inboxes; each worker creates and
polls its affine futures in a LocalSet. The central runtime keeps I/O, timers
and `tokio::spawn` children running independently of these business polls.

Delayed callbacks reserve admission on the central timer and enter the runnable
queue only at their deadline. They create no waiting business worker. Awaiting
an I/O operation or a future releases execution until the future is woken.
Non-Send state retains its owner, rather than moving unsafely between threads.
Detached local children finish on their original worker before it is reaped.

The synchronous contracts `runNetworkTask`, `runPlatformTask`, service closures
and some JS operations still contain synchronous waits at their explicit API
boundaries. Scheduling them asynchronously does not make the OS call itself
nonblocking. Their constrained worker leases keep these waits from consuming
all execution capacity. New asynchronous operations should return futures and
complete through wakeups instead of waiting synchronously for another task.

Only successful executor initialization is published. If creating the shared
I/O driver fails with EMFILE, releasing descriptors permits a subsequent
submission to initialize it. Once initialized, adding execution constraints or
workers needs no additional I/O driver descriptors.

## Device embeddings

`LocalHostRuntimeTaskSchedulerHost` uses the same queue, supervisor and shared
driver implementation with a two-worker limit, one asynchronous lease and one
blocking lease. Existing 24 KiB and 20 KiB guarded device stack budgets remain
distinct. Device sockets select the Host's I/O policy at construction.

## Verification

The scheduler tests cover cross-class worker reuse, global worker bounds,
asynchronous admission during saturation, dependency progress with occupied
service/business/script capacity, idle retirement, timer-only waiting,
affine state lifetime, detached local children, movable continuation migration,
coalesced wakes, panic isolation and atomic live-task admission.

`tests/descriptor_budget.rs` runs in an isolated Unix child with a low
`RLIMIT_NOFILE`. It first exhausts descriptors and verifies initialization fails,
then releases them and verifies successful initialization. It exhausts the
budget again and exercises execution, compilation, owner, service, platform and
network work through the already shared driver.

This test does not open a new network socket at EMFILE: opening an actual socket
still requires a descriptor. Native macOS application FD/thread measurements and
device acceptance remain separate from the portable scheduler tests.

Validation on 2026-12-02: Windows with the real V8 feature passed 63 tests with one
manual benchmark ignored; Linux without V8 passed 32 library tests and the Unix
descriptor-budget regression. The ESP32 compatibility configuration passed all
four device-scheduler tests with the existing guarded stack budgets. The Windows
suite includes real V8 state creation, asynchronous execution and destruction on
the owning shared worker. Windows and Linux library suites also passed with four
test threads. No macOS application or physical ESP32 acceptance was performed.
