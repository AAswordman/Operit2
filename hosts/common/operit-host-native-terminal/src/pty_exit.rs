//! Observes process exit independently of the terminal output reader.

use operit_host_api::{HostError, HostResult, HostRuntimeTaskSchedulerHost};
use portable_pty::Child;
use std::io;
use std::os::fd::RawFd;
use tokio::sync::{oneshot, watch};

#[derive(Clone)]
pub(crate) struct PtyExit(watch::Sender<Option<HostResult<i32>>>);

impl PtyExit {
    /// Starts the sole owner of the child status and returns the session's termination handle.
    pub(crate) fn start(
        child: Box<dyn Child + Send + Sync>,
        terminalFd: RawFd,
    ) -> HostResult<(Self, oneshot::Sender<()>)> {
        let exit = Self(watch::channel(None).0);
        let (terminate, stopped) = oneshot::channel();
        let mut child = ObservedChild(child);
        let guestExit = if child.0.process_id().is_none() {
            Some(guestHangup(terminalFd)?)
        } else {
            None
        };
        let completion = ExitCompletion(exit.clone());
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()
            .scheduleHostRuntimeCooperativeAsyncTask(
                "operit-pty-exit",
                Box::new(move || {
                    Box::pin(async move {
                        let result = match guestExit {
                            Some(hangup) => waitForGuest(&mut child, hangup, stopped).await,
                            None => waitForChild(&mut child, stopped).await,
                        };
                        completion.0.complete(result);
                    })
                }),
            )?;
        Ok((exit, terminate))
    }

    /// Retains the first result for all current and future observers.
    fn complete(&self, result: HostResult<i32>) {
        self.0.send_if_modified(|value| {
            if value.is_some() {
                return false;
            }
            *value = Some(result);
            true
        });
    }

    /// Wakes exit observers as soon as registry ownership is removed.
    pub(crate) fn close(&self) {
        self.complete(Err(HostError::new("Terminal session was closed")));
    }

    /// Returns the published exit receipt to synchronous callers.
    pub(crate) fn cached(&self) -> HostResult<Option<i32>> {
        self.0.borrow().clone().transpose()
    }

    /// Waits for the same receipt without consuming it.
    pub(crate) async fn wait(&self) -> HostResult<i32> {
        let mut updates = self.0.subscribe();
        let result = updates
            .wait_for(Option::is_some)
            .await
            .map_err(|_| HostError::new("PTY exit observer stopped"))?;
        result.as_ref().expect("exit result is present").clone()
    }
}

struct ExitCompletion(PtyExit);

impl Drop for ExitCompletion {
    /// Wakes waiters if the scheduler drops the observer before it publishes a result.
    fn drop(&mut self) {
        self.0
            .complete(Err(HostError::new("PTY exit observer stopped")));
    }
}

struct ObservedChild(Box<dyn Child + Send + Sync>);

impl ObservedChild {
    /// Reads status through the sole reaper, including portable-pty's signal status mapping.
    fn status(&mut self) -> io::Result<Option<i32>> {
        loop {
            match self.0.try_wait() {
                Ok(status) => return Ok(status.map(|status| status.exit_code() as i32)),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }

    /// Sends termination without portable-pty's synchronous HUP grace period.
    fn terminate(&mut self) -> io::Result<()> {
        if let Some(pid) = self.0.process_id() {
            // Native PTY shells lead a separate process group. Stop their commands too,
            // falling back to the child if the group has not been established yet.
            let pid = pid as libc::pid_t;
            if pid > 1 && unsafe { libc::kill(-pid, libc::SIGKILL) } == 0 {
                return Ok(());
            }
            if unsafe { libc::kill(pid, libc::SIGKILL) } != 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::ESRCH) {
                    return Err(error);
                }
            }
            Ok(())
        } else {
            self.0.kill()
        }
    }
}

impl Drop for ObservedChild {
    /// Requests termination when setup or the scheduler ends before exit is observed.
    fn drop(&mut self) {
        if matches!(self.status(), Ok(None)) {
            let _ = self.terminate();
        }
    }
}

/// Reaps native children on SIGCHLD, subscribing before the first check to cover fast exits.
async fn waitForChild(
    child: &mut ObservedChild,
    mut stopped: oneshot::Receiver<()>,
) -> HostResult<i32> {
    use tokio::signal::unix::{signal, SignalKind};

    let mut changes = signal(SignalKind::child())?;
    let mut terminating = false;
    loop {
        if let Some(code) = child.status()? {
            return Ok(code);
        }
        tokio::select! {
            _ = &mut stopped, if !terminating => {
                child.terminate()?;
                terminating = true;
            }
            event = changes.recv() => {
                event.ok_or_else(|| HostError::new("PTY SIGCHLD observer stopped"))?;
            }
        }
    }
}

/// Reads the engine's guest receipt after peer shutdown without reading any terminal bytes.
async fn waitForGuest(
    child: &mut ObservedChild,
    hangup: std::os::fd::OwnedFd,
    mut stopped: oneshot::Receiver<()>,
) -> HostResult<i32> {
    let descriptor = tokio::io::unix::AsyncFd::new(hangup)?;
    tokio::select! {
        _ = &mut stopped => {
            child.terminate()?;
            Err(HostError::new("Terminal session was closed"))
        }
        ready = descriptor.readable() => {
            ready?;
            child.status()?.ok_or_else(|| HostError::new("Guest PTY closed before publishing an exit status"))
        }
    }
}

/// Registers only socket shutdown, leaving terminal data readiness to the output reader.
#[cfg(any(target_os = "linux", target_env = "ohos"))]
fn guestHangup(terminalFd: RawFd) -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    let descriptor = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    let descriptor = unsafe { OwnedFd::from_raw_fd(descriptor) };
    let mut event = libc::epoll_event {
        events: libc::EPOLLRDHUP as u32,
        u64: 0,
    };
    if unsafe {
        libc::epoll_ctl(
            descriptor.as_raw_fd(),
            libc::EPOLL_CTL_ADD,
            terminalFd,
            &mut event,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(descriptor)
}

/// Rejects a software PTY on hosts that expose only native child processes.
#[cfg(not(any(target_os = "linux", target_env = "ohos")))]
fn guestHangup(_: RawFd) -> io::Result<std::os::fd::OwnedFd> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Guest PTY exit requires a Linux socket",
    ))
}
