//! Cooperative command observation, with finite OS operations kept on the host blocking boundary.

use crate::{HostError, HostResult, HostRuntimeTaskSchedulerHost, TerminalCommandOutput};
use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Advances one session-owned command without waiting for additional terminal bytes.
pub trait TerminalCommandExecution: Send {
    /// Drains available output and returns a receipt only after the command finishes.
    fn pollOutput(
        &mut self,
        context: &mut Context<'_>,
        expired: bool,
        onOutput: &mut dyn FnMut(&[u8]) -> HostResult<()>,
    ) -> Poll<HostResult<TerminalCommandOutput>>;

    /// Reports the command lifetime; zero retains session-owned execution until completion or close.
    fn timeoutMs(&self) -> u64;

    /// Sends an interrupt without waiting for the shell to acknowledge it.
    fn beginInterrupt(&mut self) -> HostResult<()>;

    /// Registers an output wakeup until the interrupted shell acknowledges readiness.
    fn pollInterrupt(&mut self, context: &mut Context<'_>, expired: bool) -> Poll<HostResult<()>>;

    /// Retires failed sessions and preserves the command result after interrupt settlement.
    fn finish(
        self: Box<Self>,
        result: HostResult<TerminalCommandOutput>,
        settled: HostResult<()>,
    ) -> HostResult<TerminalCommandOutput>;
}

/// Preserves the owning backend state while adapting the public completion metadata.
pub fn mapTerminalCommandExecution(
    execution: Box<dyn TerminalCommandExecution>,
    map: impl FnOnce(TerminalCommandOutput) -> HostResult<TerminalCommandOutput> + Send + 'static,
) -> Box<dyn TerminalCommandExecution> {
    Box::new(MappedCommand { execution, map })
}

/// Delegates progress and cancellation to the backend that owns the command.
struct MappedCommand<F> {
    execution: Box<dyn TerminalCommandExecution>,
    map: F,
}

impl<F> TerminalCommandExecution for MappedCommand<F>
where
    F: FnOnce(TerminalCommandOutput) -> HostResult<TerminalCommandOutput> + Send,
{
    /// Polls the original backend's producer events.
    fn pollOutput(
        &mut self,
        context: &mut Context<'_>,
        expired: bool,
        onOutput: &mut dyn FnMut(&[u8]) -> HostResult<()>,
    ) -> Poll<HostResult<TerminalCommandOutput>> {
        self.execution.pollOutput(context, expired, onOutput)
    }
    /// Retains the original execution deadline.
    fn timeoutMs(&self) -> u64 {
        self.execution.timeoutMs()
    }
    /// Interrupts the exact backend that submitted the command.
    fn beginInterrupt(&mut self) -> HostResult<()> {
        self.execution.beginInterrupt()
    }
    /// Waits for the original backend to acknowledge interruption.
    fn pollInterrupt(&mut self, context: &mut Context<'_>, expired: bool) -> Poll<HostResult<()>> {
        self.execution.pollInterrupt(context, expired)
    }
    /// Applies metadata conversion only after backend ownership has been released.
    fn finish(
        self: Box<Self>,
        result: HostResult<TerminalCommandOutput>,
        settled: HostResult<()>,
    ) -> HostResult<TerminalCommandOutput> {
        self.execution.finish(result, settled).and_then(self.map)
    }
}

/// Retains a blocking operation's result and the current asynchronous consumer.
struct BlockingCompletion<T> {
    result: Option<T>,
    waker: Option<Waker>,
}

/// Awaits finite host work without occupying the caller's asynchronous executor thread.
pub async fn runTerminalBlocking<T: Send + 'static>(
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    name: &'static str,
    work: impl FnOnce() -> HostResult<T> + Send + 'static,
) -> HostResult<T> {
    let state = Arc::new(Mutex::new(BlockingCompletion {
        result: None,
        waker: None,
    }));
    let completed = state.clone();
    scheduler.scheduleHostRuntimeTask(
        name,
        Box::new(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err(HostError::new("Terminal host operation panicked")));
            let waker = {
                let mut state = completed.lock().unwrap_or_else(|error| error.into_inner());
                state.result = Some(result);
                state.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        }),
    )?;
    poll_fn(move |context| {
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(result) = state.result.take() {
            return Poll::Ready(result);
        }
        state.waker = Some(context.waker().clone());
        Poll::Pending
    })
    .await
}

/// Observes real process exit independently of terminal input and drains its final output.
/// Quiet time is used only after exit; a silent live process remains running.
pub async fn observeTerminalProcess(
    host: Arc<dyn crate::TerminalHost>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    sessionId: String,
    onOutput: crate::TerminalOutputCallback,
) -> HostResult<i32> {
    observeProcessLoop(host, scheduler, sessionId, 0, false, onOutput)
        .await
        .and_then(|code| code.ok_or_else(|| HostError::new("Terminal process observation timed out")))
}

/// Observes a managed process stream with an absolute lifetime budget and guaranteed session cleanup.
///
/// `timeoutMs == 0` disables the wall-clock budget. When the budget expires or the returned future is
/// dropped before completion, the owning PTY session is closed off-thread so its process tree cannot
/// keep running unobserved in the background.
pub async fn observeTerminalProcessManaged(
    host: Arc<dyn crate::TerminalHost>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    sessionId: String,
    timeoutMs: u64,
    onOutput: crate::TerminalOutputCallback,
) -> HostResult<Option<i32>> {
    let mut guard = ProcessSessionCleanupGuard::new(host.clone(), scheduler.clone(), sessionId.clone());
    let result = observeProcessLoop(host, scheduler, sessionId, timeoutMs, true, onOutput).await;
    if result.is_ok() {
        // Ok(Some(code)): main process exited; session ownership stays with the caller's explicit close.
        // Ok(None): budget expired; closeSession already ran inside observeProcessLoop.
        // Either way the cleanup guard must NOT close a second time on drop.
        guard.disarm();
    }
    result
}

struct ProcessSessionCleanupGuard {
    host: Arc<dyn crate::TerminalHost>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    sessionId: String,
    armed: bool,
}

impl ProcessSessionCleanupGuard {
    fn new(host: Arc<dyn crate::TerminalHost>, scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>, sessionId: String) -> Self {
        Self { host, scheduler, sessionId, armed: true }
    }
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ProcessSessionCleanupGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let host = self.host.clone();
        let id = self.sessionId.clone();
        let work: Arc<std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>> =
            Arc::new(std::sync::Mutex::new(Some(Box::new(move || {
                let _ = host.closeSession(&id);
            }))));
        let fallback = work.clone();
        if self
            .scheduler
            .scheduleHostRuntimeTask(
                "terminal-process-close",
                Box::new(move || {
                    if let Some(run) = work.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        run();
                    }
                }),
            )
            .is_err()
        {
            std::thread::spawn(move || {
                if let Some(run) = fallback.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    run();
                }
            });
        }
    }
}

async fn observeProcessLoop(
    host: Arc<dyn crate::TerminalHost>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    sessionId: String,
    timeoutMs: u64,
    closeOnTimeout: bool,
    mut onOutput: crate::TerminalOutputCallback,
) -> HostResult<Option<i32>> {
    let startedAt = scheduler.monotonicTimeMillis()?;
    let mut exit = None;
    let mut exitedAt = 0;
    let mut lastOutputAt = 0;
    loop {
        let reader = host.clone();
        let id = sessionId.clone();
        let polled = runTerminalBlocking(scheduler.clone(), "terminal-process-poll", move || {
            let status = match reader.pollPtyExitCode(&id) {
                Ok(status) => status,
                Err(error) => {
                    // Session was closed concurrently (for example by close/timeout); treat as retired.
                    return Err(error);
                }
            };
            Ok((reader.readPtySession(&id)?, status))
        }).await;
        let (bytes, status) = match polled {
            Ok(value) => value,
            Err(error) => {
                return Err(error);
            }
        };
        let now = scheduler.monotonicTimeMillis()?;
        if exit.is_none() && status.is_some() {
            exit = status;
            exitedAt = now;
            lastOutputAt = now;
        }
        if !bytes.is_empty() {
            onOutput(&bytes, false)?;
            lastOutputAt = now;
        }
        if let Some(code) = exit {
            // Descendants may keep the PTY open; their lifetime cannot delay the parent's receipt.
            if now.saturating_sub(lastOutputAt) >= 100 || now.saturating_sub(exitedAt) >= 1000 {
                onOutput(&[], true)?;
                return Ok(Some(code));
            }
        }
        if timeoutMs != 0 && now.saturating_sub(startedAt) >= timeoutMs {
            if closeOnTimeout {
                let closer = host.clone();
                let id = sessionId.clone();
                let _ = runTerminalBlocking(scheduler.clone(), "terminal-process-timeout-close", move || {
                    closer.closeSession(&id).map(|_| ())
                }).await;
            }
            let _ = onOutput(&[], true);
            return Ok(None);
        }
        scheduler.waitForHostRuntimeDelay(25).await?;
    }
}

/// Polls command output cooperatively; execution ownership survives the caller's foreground wait.
pub async fn observeTerminalCommand(
    mut execution: Box<dyn TerminalCommandExecution>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    mut onOutput: crate::TerminalOutputCallback,
) -> HostResult<TerminalCommandOutput> {
    let result = waitForCommandEvent(
        scheduler.clone(),
        execution.timeoutMs(),
        |context, expired| {
            execution.pollOutput(context, expired, &mut |bytes| onOutput(bytes, false))
        },
    )
    .await
    .and_then(|receipt| onOutput(&[], true).map(|_| receipt));
    let settled = if result.as_ref().is_ok_and(|receipt| receipt.timedOut) {
        let (returned, started) =
            runTerminalBlocking(scheduler.clone(), "terminal-command-interrupt", move || {
                let started = execution.beginInterrupt();
                Ok((execution, started))
            })
            .await?;
        execution = returned;
        match started {
            Ok(()) => {
                waitForCommandEvent(scheduler.clone(), 3000, |context, expired| {
                    execution.pollInterrupt(context, expired)
                })
                .await
            }
            Err(error) => Err(error),
        }
    } else {
        Ok(())
    };
    runTerminalBlocking(scheduler, "terminal-command-finish", move || {
        execution.finish(result, settled)
    })
    .await
}

/// Waits only for a producer wakeup or a single absolute deadline.
async fn waitForCommandEvent<T>(
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    timeoutMs: u64,
    mut poll: impl FnMut(&mut Context<'_>, bool) -> Poll<HostResult<T>>,
) -> HostResult<T> {
    let mut deadline = (timeoutMs != 0).then(|| scheduler.waitForHostRuntimeDelay(timeoutMs));
    let mut expired = false;
    poll_fn(|context| {
        if let Some(timer) = deadline.as_mut() {
            match timer.as_mut().poll(context) {
                Poll::Ready(Ok(())) => {
                    expired = true;
                    deadline = None;
                }
                Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                Poll::Pending => {}
            }
        }
        poll(context, expired)
    })
    .await
}

/// Retains terminal bytes and terminal failures independently of a consumer's waiting strategy.
pub struct TerminalCommandBuffer {
    state: Mutex<CommandBufferState>,
    limit: usize,
}

/// Registers output and its wakeup atomically so fragmented output cannot lose notifications.
#[derive(Default)]
struct CommandBufferState {
    bytes: VecDeque<u8>,
    error: Option<HostError>,
    waker: Option<Waker>,
}

impl TerminalCommandBuffer {
    /// Creates a bounded session-owned buffer.
    pub fn new(limit: usize) -> Self {
        Self {
            state: Mutex::new(CommandBufferState::default()),
            limit,
        }
    }

    /// Publishes bytes before waking either asynchronous or explicit synchronous consumers.
    pub fn append(&self, bytes: &[u8]) {
        let waker = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            state.bytes.extend(bytes.iter().copied());
            while state.bytes.len() > self.limit {
                state.bytes.pop_front();
            }
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Makes close and reader failures observable even while the command produces no output.
    pub fn fail(&self, error: HostError) {
        let waker = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            state.error.get_or_insert(error);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Discards consumed command bytes while retaining a permanent reader failure.
    pub fn clear(&self) -> HostResult<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| HostError::new("Terminal output state poisoned"))?;
        if let Some(error) = &state.error {
            return Err(HostError::new(error.message.clone()));
        }
        state.bytes.clear();
        state.waker = None;
        Ok(())
    }

    /// Drains available bytes and installs the wakeup for subsequent output under the same lock.
    pub fn pollDrain(
        &self,
        context: &Context<'_>,
        collected: &mut Vec<u8>,
    ) -> HostResult<Option<HostError>> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| HostError::new("Terminal output state poisoned"))?;
        collected.extend(state.bytes.drain(..));
        state.waker = Some(context.waker().clone());
        Ok(state
            .error
            .as_ref()
            .map(|error| HostError::new(error.message.clone())))
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTurnFuture};
    use std::future::Future;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::task::Wake;

    #[derive(Default)]
    struct EventWake(AtomicUsize);
    impl Wake for EventWake {
        /// Counts actual producer wakeups without running a timer or executor thread.
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Default)]
    struct DeadlineState {
        expired: AtomicBool,
        waker: Mutex<Option<Waker>>,
    }
    impl DeadlineState {
        /// Resolves exactly one controlled deadline and wakes its registered observer.
        fn expire(&self) {
            self.expired.store(true, Ordering::SeqCst);
            if let Some(waker) = self.waker.lock().unwrap().take() {
                waker.wake();
            }
        }
    }

    #[derive(Default)]
    struct Scheduler {
        blocking: AtomicUsize,
        deadlines: Mutex<Vec<Arc<DeadlineState>>>,
    }
    impl HostRuntimeTaskSchedulerHost for Scheduler {
        /// Supplies a stable test clock; deadlines are explicitly triggered by each test.
        fn monotonicTimeMillis(&self) -> HostResult<u64> {
            Ok(0)
        }
        /// Executes finite operations inline so an accidental output wait would stall the test.
        fn scheduleHostRuntimeTask(&self, _: &str, work: HostRuntimeTask) -> HostResult<()> {
            self.blocking.fetch_add(1, Ordering::SeqCst);
            work();
            Ok(())
        }
        /// Rejects unexpected background execution in manually polled observer tests.
        fn scheduleHostRuntimeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> {
            panic!("unexpected task")
        }
        /// Rejects unexpected background execution in manually polled observer tests.
        fn scheduleHostRuntimeCooperativeAsyncTask(
            &self,
            _: &str,
            _: HostRuntimeAsyncTask,
        ) -> HostResult<()> {
            panic!("unexpected task")
        }
        /// Ensures observation never substitutes delayed work for output events.
        fn scheduleDelayedHostRuntimeTask(
            &self,
            _: &str,
            _: u64,
            _: HostRuntimeTask,
        ) -> HostResult<()> {
            panic!("unexpected delayed task")
        }
        /// Registers a single manually controlled absolute deadline.
        fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
            let deadline = Arc::new(DeadlineState::default());
            self.deadlines.lock().unwrap().push(deadline.clone());
            Box::pin(poll_fn(move |context| {
                let mut waker = deadline.waker.lock().unwrap();
                if deadline.expired.load(Ordering::SeqCst) {
                    return Poll::Ready(Ok(()));
                }
                *waker = Some(context.waker().clone());
                Poll::Pending
            }))
        }
    }

    struct Command {
        output: Arc<TerminalCommandBuffer>,
        timeout: u64,
        interrupted: Arc<AtomicBool>,
        finished: Arc<AtomicBool>,
        collected: Vec<u8>,
    }
    impl TerminalCommandExecution for Command {
        /// Models a fragmented completion record and preserves failure notifications.
        fn pollOutput(
            &mut self,
            context: &mut Context<'_>,
            expired: bool,
            onOutput: &mut dyn FnMut(&[u8]) -> HostResult<()>,
        ) -> Poll<HostResult<TerminalCommandOutput>> {
            let offset = self.collected.len();
            let error = self.output.pollDrain(context, &mut self.collected).unwrap();
            if let Err(error) = onOutput(&self.collected[offset..]) {
                return Poll::Ready(Err(error));
            }
            if self.collected.ends_with(b"done") || expired {
                return Poll::Ready(Ok(TerminalCommandOutput {
                    command: "test".into(),
                    sessionId: "session".into(),
                    platform: "test".into(),
                    terminal: "test".into(),
                    terminalType: "shell".into(),
                    output: String::from_utf8_lossy(&self.collected).into(),
                    exitCode: if expired { -1 } else { 0 },
                    timedOut: expired,
                }));
            }
            match error {
                Some(error) => Poll::Ready(Err(error)),
                None => Poll::Pending,
            }
        }
        /// Supplies the test execution budget independently from any foreground observer.
        fn timeoutMs(&self) -> u64 {
            self.timeout
        }
        /// Marks submission without waiting for an acknowledgement.
        fn beginInterrupt(&mut self) -> HostResult<()> {
            self.interrupted.store(true, Ordering::SeqCst);
            self.collected.clear();
            Ok(())
        }
        /// Requires an actual cancellation acknowledgement or a close event.
        fn pollInterrupt(
            &mut self,
            context: &mut Context<'_>,
            expired: bool,
        ) -> Poll<HostResult<()>> {
            let error = self.output.pollDrain(context, &mut self.collected).unwrap();
            if self.collected == b"ready" {
                return Poll::Ready(Ok(()));
            }
            if let Some(error) = error {
                return Poll::Ready(Err(error));
            }
            if expired {
                return Poll::Ready(Err(HostError::new("interrupt expired")));
            }
            Poll::Pending
        }
        /// Publishes release only after the same command state settles.
        fn finish(
            self: Box<Self>,
            result: HostResult<TerminalCommandOutput>,
            settled: HostResult<()>,
        ) -> HostResult<TerminalCommandOutput> {
            self.finished.store(true, Ordering::SeqCst);
            settled.and(result)
        }
    }

    /// Constructs observable command state without using a real shell or blocking reader.
    fn command(timeout: u64) -> Command {
        Command {
            output: Arc::new(TerminalCommandBuffer::new(1024)),
            timeout,
            interrupted: Arc::default(),
            finished: Arc::default(),
            collected: Vec::new(),
        }
    }

    /// More pending commands than blocking workers must suspend without timers or worker work.
    #[test]
    fn silent_commands_do_not_reserve_workers_or_polling_timers() {
        let scheduler = Arc::new(Scheduler::default());
        let wake = Arc::new(EventWake::default());
        let waker = Waker::from(wake.clone());
        let mut context = Context::from_waker(&waker);
        let mut commands = Vec::new();
        for _ in 0..32 {
            let command = command(0);
            let output = command.output.clone();
            let mut observation = Box::pin(observeTerminalCommand(
                Box::new(command),
                scheduler.clone(),
                Box::new(|_, _| Ok(())),
            ));
            assert!(observation.as_mut().poll(&mut context).is_pending());
            commands.push((output, observation));
        }
        assert_eq!(scheduler.blocking.load(Ordering::SeqCst), 0);
        assert!(scheduler.deadlines.lock().unwrap().is_empty());
        assert_eq!(wake.0.load(Ordering::SeqCst), 0);
        for (output, mut observation) in commands {
            output.append(b"do");
            assert!(observation.as_mut().poll(&mut context).is_pending());
            output.append(b"ne");
            assert!(matches!(
                observation.as_mut().poll(&mut context),
                Poll::Ready(Ok(_))
            ));
        }
        assert_eq!(
            scheduler.blocking.load(Ordering::SeqCst),
            32,
            "only finite finalization may use a worker"
        );
        assert!(scheduler.deadlines.lock().unwrap().is_empty());
    }

    /// Execution timeout must suspend through cancellation and retain busy ownership until readiness.
    #[test]
    fn timeout_waits_for_interrupt_event_without_a_worker_or_periodic_timer() {
        let scheduler = Arc::new(Scheduler::default());
        let command = command(50);
        let output = command.output.clone();
        let interrupted = command.interrupted.clone();
        let finished = command.finished.clone();
        let waker = Waker::from(Arc::new(EventWake::default()));
        let mut context = Context::from_waker(&waker);
        let mut observation = Box::pin(observeTerminalCommand(
            Box::new(command),
            scheduler.clone(),
            Box::new(|_, _| Ok(())),
        ));
        assert!(observation.as_mut().poll(&mut context).is_pending());
        scheduler.deadlines.lock().unwrap()[0].expire();
        assert!(observation.as_mut().poll(&mut context).is_pending());
        assert!(interrupted.load(Ordering::SeqCst));
        assert!(!finished.load(Ordering::SeqCst));
        assert_eq!(scheduler.blocking.load(Ordering::SeqCst), 1);
        assert_eq!(
            scheduler.deadlines.lock().unwrap().len(),
            2,
            "one execution and one cancellation deadline"
        );
        output.append(b"ready");
        let Poll::Ready(Ok(receipt)) = observation.as_mut().poll(&mut context) else {
            panic!("missing receipt")
        };
        assert!(receipt.timedOut);
        assert!(finished.load(Ordering::SeqCst));
    }

    /// A silent EOF must wake the observer and release execution without another output frame.
    #[test]
    fn close_wakes_a_silent_command_and_final_marker_precedes_eof() {
        for finalOutput in [false, true] {
            let scheduler = Arc::new(Scheduler::default());
            let command = command(0);
            let output = command.output.clone();
            let finished = command.finished.clone();
            let interrupted = command.interrupted.clone();
            let wake = Arc::new(EventWake::default());
            let waker = Waker::from(wake.clone());
            let mut context = Context::from_waker(&waker);
            let mut observation = Box::pin(observeTerminalCommand(
                Box::new(command),
                scheduler,
                Box::new(|_, _| Ok(())),
            ));
            assert!(observation.as_mut().poll(&mut context).is_pending());
            if finalOutput {
                output.append(b"done");
            }
            output.fail(HostError::new("closed"));
            assert!(wake.0.load(Ordering::SeqCst) > 0);
            let Poll::Ready(result) = observation.as_mut().poll(&mut context) else {
                panic!("silent close did not settle")
            };
            assert_eq!(result.is_ok(), finalOutput);
            assert!(finished.load(Ordering::SeqCst));
            assert!(!interrupted.load(Ordering::SeqCst));
        }
    }

    struct MockPtyHost {
        exit_code: std::sync::atomic::AtomicI32,
        close_calls: AtomicUsize,
    }

    impl crate::TerminalHost for MockPtyHost {
        fn resolveWorkingDirectory(&self, _: &str, _: &str, workingDir: &str, _: &dyn Fn(&str) -> HostResult<String>) -> HostResult<String> { Ok(workingDir.into()) }
        fn terminalInfo(&self) -> HostResult<crate::TerminalInfo> {
            Ok(crate::TerminalInfo { platform: "test".into(), terminal: "test".into(), terminalType: "bash".into(), types: Vec::new() })
        }
        fn startPtySession(&self, _: &str, _: &str, _: &str, _: &str, _: u16, _: u16) -> HostResult<String> { Ok("s".into()) }
        fn readPtySession(&self, _: &str) -> HostResult<Vec<u8>> { Ok(Vec::new()) }
        fn nextPtySessionOutput<'a>(&'a self, _: &'a str) -> crate::TerminalPtyOutputFuture<'a> { Box::pin(std::future::pending()) }
        fn writePtySession(&self, _: &str, data: &[u8]) -> HostResult<usize> { Ok(data.len()) }
        fn resizePtySession(&self, _: &str, _: u16, _: u16) -> HostResult<()> { Ok(()) }
        fn pollPtyExitCode(&self, sessionId: &str) -> HostResult<Option<i32>> {
            let code = self.exit_code.load(Ordering::SeqCst);
            if code == i32::MIN {
                Err(HostError::new(format!("Android PTY session does not exist: {sessionId}")))
            } else if code < 0 {
                Ok(None)
            } else {
                Ok(Some(code))
            }
        }
        fn closePtySession(&self, _: &str) -> HostResult<()> { Ok(()) }
        fn listSessions(&self) -> HostResult<Vec<crate::TerminalSessionListEntry>> { Ok(Vec::new()) }
        fn createOrGetSession(&self, _: &str) -> HostResult<crate::TerminalSessionInfo> { Err(HostError::new("unsupported")) }
        fn createOrGetTypedSession(&self, _: &str, _: &str) -> HostResult<crate::TerminalSessionInfo> { Err(HostError::new("unsupported")) }
        fn executeInSession(&self, _: &str, _: &str, _: u64) -> HostResult<TerminalCommandOutput> { Err(HostError::new("unsupported")) }
        fn executeHiddenCommand(&self, _: &str, _: &str, _: u64) -> HostResult<crate::HiddenTerminalCommandOutput> { Err(HostError::new("unsupported")) }
        fn inputInSession(&self, _: &str, _: Option<&str>, _: Option<&str>) -> HostResult<crate::TerminalInputOutput> { Err(HostError::new("unsupported")) }
        fn closeSession(&self, sessionId: &str) -> HostResult<crate::TerminalCloseOutput> {
            self.close_calls.fetch_add(1, Ordering::SeqCst);
            self.exit_code.store(i32::MIN, Ordering::SeqCst);
            Ok(crate::TerminalCloseOutput { sessionId: sessionId.into(), success: true, message: "closed".into() })
        }
        fn getSessionScreen(&self, _: &str) -> HostResult<crate::TerminalScreenOutput> { Err(HostError::new("unsupported")) }
    }

    struct AdvancingScheduler(AtomicUsize);
    impl HostRuntimeTaskSchedulerHost for AdvancingScheduler {
        fn monotonicTimeMillis(&self) -> HostResult<u64> { Ok(self.0.load(Ordering::SeqCst) as u64) }
        fn scheduleHostRuntimeTask(&self, _: &str, work: HostRuntimeTask) -> HostResult<()> { work(); Ok(()) }
        fn scheduleHostRuntimeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> { Ok(()) }
        fn scheduleHostRuntimeCooperativeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> { Ok(()) }
        fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: HostRuntimeTask) -> HostResult<()> { Ok(()) }
        fn waitForHostRuntimeDelay(&self, ms: u64) -> HostRuntimeTurnFuture {
            self.0.fetch_add(ms as usize, Ordering::SeqCst);
            Box::pin(std::future::ready(Ok(())))
        }
    }

    /// A bounded managed process observation closes its owning session on budget expiry.
    #[test]
    fn managed_process_timeout_closes_session_and_returns_none() {
        let host = Arc::new(MockPtyHost { exit_code: std::sync::atomic::AtomicI32::new(-1), close_calls: AtomicUsize::new(0) });
        let scheduler = Arc::new(AdvancingScheduler(AtomicUsize::new(0)));
        let wake = Waker::from(Arc::new(EventWake::default()));
        let mut cx = Context::from_waker(&wake);
        let mut future = Box::pin(observeTerminalProcessManaged(host.clone(), scheduler, "s1".into(), 100, Box::new(|_, _| Ok(()))));
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(Ok(None)) => {}
            other => panic!("expected timeout Ok(None), got {:?}", other.is_ready()),
        }
        assert_eq!(host.close_calls.load(Ordering::SeqCst), 1);
    }

    /// Normal process exit returns its code without tearing down the session in the observer guard.
    #[test]
    fn managed_process_clean_exit_does_not_close_session() {
        let host = Arc::new(MockPtyHost { exit_code: std::sync::atomic::AtomicI32::new(0), close_calls: AtomicUsize::new(0) });
        let scheduler = Arc::new(AdvancingScheduler(AtomicUsize::new(0)));
        let wake = Waker::from(Arc::new(EventWake::default()));
        let mut cx = Context::from_waker(&wake);
        let mut future = Box::pin(observeTerminalProcessManaged(host.clone(), scheduler, "s1".into(), 5000, Box::new(|_, _| Ok(()))));
        assert!(matches!(future.as_mut().poll(&mut cx), Poll::Ready(Ok(Some(0)))));
        assert_eq!(host.close_calls.load(Ordering::SeqCst), 0);
    }

    /// Dropping an in-flight managed observation future closes the owning session so it cannot leak.
    #[test]
    fn dropping_managed_process_observation_closes_session() {
        let host = Arc::new(MockPtyHost { exit_code: std::sync::atomic::AtomicI32::new(-1), close_calls: AtomicUsize::new(0) });
        let scheduler = Arc::new(Scheduler::default());
        let wake = Waker::from(Arc::new(EventWake::default()));
        let mut cx = Context::from_waker(&wake);
        let mut future = Box::pin(observeTerminalProcessManaged(host.clone(), scheduler, "s1".into(), 0, Box::new(|_, _| Ok(()))));
        assert!(future.as_mut().poll(&mut cx).is_pending());
        drop(future);
        assert_eq!(host.close_calls.load(Ordering::SeqCst), 1);
    }
}
