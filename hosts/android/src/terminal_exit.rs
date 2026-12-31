//! Session exit state and the independent status channel used by Android PTYs.

use operit_host_api::{HostError, HostResult};
use tokio::sync::watch;

#[derive(Clone)]
pub(crate) struct PtyExit(watch::Sender<Option<HostResult<i32>>>);

impl PtyExit {
    /// Creates the single-assignment result for a running session.
    pub(crate) fn new() -> Self {
        Self(watch::channel(None).0)
    }

    /// Retains the first terminal result for every current and future observer.
    fn complete(&self, result: HostResult<i32>) {
        self.0.send_if_modified(|value| {
            if value.is_some() { return false; }
            *value = Some(result);
            true
        });
    }

    /// Wakes exit waiters as soon as the owning session closes.
    pub(crate) fn close(&self) {
        self.complete(Err(HostError::new("Terminal session was closed")));
    }

    /// Returns the result already published by the exit producer.
    pub(crate) fn cached(&self) -> HostResult<Option<i32>> {
        self.0.borrow().clone().transpose()
    }

    /// Subscribes without consuming the result or the terminal output.
    pub(crate) async fn wait(&self) -> HostResult<i32> {
        let mut updates = self.0.subscribe();
        let result = updates.wait_for(Option::is_some).await
            .map_err(|error| HostError::new(error.to_string()))?;
        result.as_ref().expect("exit result is present").clone()
    }

    /// Registers the four-byte status channel separately from the PTY reader.
    #[cfg(target_os = "android")]
    pub(crate) fn readFrom(&self, descriptor: std::fs::File)
        -> HostResult<Box<dyn FnOnce() + Send>> {
        let result = self.clone();
        let disconnected = self.clone();
        let mut status = [0; 4];
        let mut received = 0;
        let reader = operit_host_native_common::scheduleNativeFdReader(
            "android-pty-exit", descriptor.into(),
            move |bytes| {
                let remaining = &mut status[received..];
                if bytes.len() > remaining.len() {
                    return Err(HostError::new("Invalid Android PTY exit status"));
                }
                remaining[..bytes.len()].copy_from_slice(bytes);
                received += bytes.len();
                if received == status.len() { result.complete(Ok(i32::from_be_bytes(status))); }
                Ok(())
            },
            move |error| disconnected.complete(Err(HostError::new(format!(
                "Android PTY exit channel closed before reporting status: {}", error.message
            )))),
        )?;
        Ok(Box::new(move || drop(reader)))
    }
}

/// Reaps only the owned child, after an initial check and subsequent SIGCHLD events.
#[cfg(target_os = "android")]
pub(crate) async fn waitChild(pid: libc::pid_t) -> HostResult<i32> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut exited = signal(SignalKind::child())?;
    loop {
        if let Some(code) = tryReapChild(pid)? { return Ok(code); }
        exited.recv().await.ok_or_else(|| HostError::new("Android SIGCHLD listener stopped"))?;
    }
}

/// Reaps a terminated child without waiting or treating a ptrace stop as exit.
#[cfg(target_os = "android")]
pub(crate) fn tryReapChild(pid: libc::pid_t) -> std::io::Result<Option<i32>> {
    loop {
        let mut status = 0;
        let waited = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        if waited == 0 { return Ok(None); }
        if waited < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted { continue; }
            return Err(error);
        }
        if libc::WIFEXITED(status) { return Ok(Some(libc::WEXITSTATUS(status))); }
        if libc::WIFSIGNALED(status) { return Ok(Some(128 + libc::WTERMSIG(status))); }
    }
}
