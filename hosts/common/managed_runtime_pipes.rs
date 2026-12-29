//! A single native service admits pairs of stdout/stderr readers. Each pass reads
//! at most one buffer per ready pipe, so an idle or noisy child cannot own the pool.
use operit_host_api::{HostError, HostResult};
use operit_host_native_common::scheduleNativeServiceTask;
use std::{
    io::{self, Read},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[cfg(unix)]
trait Pipe: Read + std::os::fd::AsRawFd + Send {}
#[cfg(unix)]
impl<T: Read + std::os::fd::AsRawFd + Send> Pipe for T {}
#[cfg(windows)]
trait Pipe: Read + std::os::windows::io::AsRawHandle + Send {}
#[cfg(windows)]
impl<T: Read + std::os::windows::io::AsRawHandle + Send> Pipe for T {}

struct Reader {
    pipe: Box<dyn Pipe>,
    pending: Vec<u8>,
    emit: Box<dyn FnMut(String) -> bool + Send>,
    stopped: Arc<AtomicBool>,
    stopping: bool,
    drain_until: Option<Instant>,
    // The shutdown waiter is released after both readers and emitters have dropped.
    _released: Sender<()>,
}

impl Reader {
    fn emit_line(&mut self) -> bool {
        match String::from_utf8(std::mem::take(&mut self.pending)) {
            Ok(line) => (self.emit)(line),
            Err(_) => true, // Discard only the invalid UTF-8 line.
        }
    }

    fn accept(&mut self, bytes: &[u8]) -> bool {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            if let Some(line) = part.strip_suffix(b"\n") {
                self.pending.extend_from_slice(line);
                if self.pending.last() == Some(&b'\r') {
                    self.pending.pop();
                }
                if !self.emit_line() {
                    return false;
                }
            } else {
                self.pending.extend_from_slice(part);
            }
        }
        true
    }

    // Capture cancellation before fetching readiness. A writer may have produced its
    // last bytes between the previous poll and the child exit observed by isRunning.
    fn begin_pass(&mut self) {
        self.stopping = self.stopped.load(Ordering::Acquire);
    }

    /// A child may exit with a final unterminated line or leave a writer in a descendant.
    fn service(&mut self, limit: Option<usize>, buffer: &mut [u8]) -> bool {
        let Some(limit) = limit else {
            if !self.pending.is_empty() {
                self.emit_line();
            }
            return false;
        };
        if self.stopping {
            // The first drain pass must have a chance to read even if the OS
            // suspended this worker while poll was in progress.
            let now = Instant::now();
            let deadline = *self.drain_until.get_or_insert(now + Duration::from_millis(100));
            if limit == 0 || now >= deadline {
                if !self.pending.is_empty() {
                    self.emit_line();
                }
                return false;
            }
        }
        if limit == 0 {
            return true;
        }
        let count = buffer.len().min(limit);
        match self.pipe.read(&mut buffer[..count]) {
            Ok(0) => {
                if !self.pending.is_empty() {
                    self.emit_line();
                }
                false
            }
            Ok(n) => self.accept(&buffer[..n]),
            Err(err) => matches!(
                err.kind(),
                io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
            ),
        }
    }
}

struct Inbox {
    running: bool,
    pending: Vec<Reader>,
}

static READERS: Mutex<Inbox> = Mutex::new(Inbox {
    running: false,
    pending: Vec::new(),
});

/// Register both pipes under the same lock used to retire the last idle service.
fn register(
    stdout: impl Pipe + 'static,
    stderr: impl Pipe + 'static,
    stopped: Arc<AtomicBool>,
    output: impl FnMut(String) -> bool + Send + 'static,
    error: impl FnMut(String) -> bool + Send + 'static,
) -> HostResult<Receiver<()>> {
    let (released, done) = mpsc::channel();
    let mut inbox = READERS
        .lock()
        .map_err(|_| HostError::new("managed pipe inbox poisoned"))?;
    if !inbox.running {
        scheduleNativeServiceTask("managed-runtime-pipes", pump)?;
        inbox.running = true;
    }
    let reader = |pipe: Box<dyn Pipe>, emit: Box<dyn FnMut(String) -> bool + Send>| Reader {
        pipe,
        pending: Vec::new(),
        emit,
        stopped: stopped.clone(),
        stopping: false,
        drain_until: None,
        _released: released.clone(),
    };
    inbox
        .pending
        .push(reader(Box::new(stdout), Box::new(output)));
    inbox
        .pending
        .push(reader(Box::new(stderr), Box::new(error)));
    Ok(done)
}

pub(super) fn start(
    stdout: std::process::ChildStdout,
    stderr: std::process::ChildStderr,
    stopped: Arc<AtomicBool>,
    output: impl FnMut(String) -> bool + Send + 'static,
    error: impl FnMut(String) -> bool + Send + 'static,
) -> HostResult<Receiver<()>> {
    register(stdout, stderr, stopped, output, error)
}

fn pump() {
    let mut readers = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut ready = Ready::default();
    loop {
        {
            let mut inbox = READERS.lock().unwrap_or_else(|e| e.into_inner());
            readers.append(&mut inbox.pending);
            if readers.is_empty() {
                inbox.running = false;
                return;
            }
        }
        // No global mutex is held while waiting, reading or delivering a line.
        for reader in &mut readers {
            reader.begin_pass();
        }
        ready.poll(&readers);
        let mut next = 0;
        readers.retain_mut(|reader| {
            let limit = ready.limit(next, reader);
            next += 1;
            reader.service(limit, &mut buffer)
        });
    }
}

#[cfg(unix)]
#[derive(Default)]
struct Ready(Vec<libc::pollfd>);

#[cfg(unix)]
impl Ready {
    fn poll(&mut self, readers: &[Reader]) {
        self.0.clear();
        self.0.extend(readers.iter().map(|r| libc::pollfd {
            fd: r.pipe.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }));
        loop {
            // SAFETY: all descriptors are owned by readers for the duration of poll.
            let result = unsafe { libc::poll(self.0.as_mut_ptr(), self.0.len() as _, 25) };
            if result >= 0 {
                return;
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                // Retire the failed set instead of spinning or treating it as idle.
                self.0.clear();
                return;
            }
        }
    }

    fn limit(&self, index: usize, _: &Reader) -> Option<usize> {
        Some(if self.0.get(index)?.revents == 0 {
            0
        } else {
            usize::MAX
        })
    }
}

#[cfg(windows)]
#[derive(Default)]
struct Ready {
    idle: bool,
}

#[cfg(windows)]
impl Ready {
    fn poll(&mut self, _: &[Reader]) {
        if self.idle {
            std::thread::sleep(Duration::from_millis(10));
        }
        self.idle = true;
    }

    fn limit(&mut self, _: usize, reader: &Reader) -> Option<usize> {
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        let mut available = 0;
        // SAFETY: the service exclusively owns the pipe. Only the count is requested.
        let ok = unsafe {
            PeekNamedPipe(
                reader.pipe.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            // Never attempt a blocking read on a failed availability check.
            return None;
        }
        if available > 0 {
            self.idle = false;
        }
        Some(available as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn idle_and_partial_line_writers_do_not_occupy_service_slots_or_block_other_pipes() {
        let mut pipes = Vec::new();
        for _ in 0..18 {
            let (out, writer) = io::pipe().unwrap();
            let (err, errors) = io::pipe().unwrap();
            let (send, received) = mpsc::channel();
            let stderr = send.clone();
            let stopped = Arc::new(AtomicBool::new(false));
            let done = register(
                out,
                err,
                stopped.clone(),
                move |line| send.send((false, line)).is_ok(),
                move |line| stderr.send((true, line)).is_ok(),
            )
            .unwrap();
            pipes.push((writer, errors, stopped, done, received));
        }
        let wait = Duration::from_secs(3);
        pipes[0].0.write_all(b"incomplete").unwrap();
        for (index, (out, err, _, _, received)) in pipes.iter_mut().enumerate().skip(1) {
            writeln!(err, "note-{index}").unwrap();
            assert_eq!(
                received.recv_timeout(wait).unwrap(),
                (true, format!("note-{index}"))
            );
            out.write_all(&[0xff, b'\n', 0xe7]).unwrap();
            out.write_all(&[0xba, 0xb8, b'\r']).unwrap();
            out.write_all(b"\n\n").unwrap();
            assert_eq!(received.recv_timeout(wait).unwrap(), (false, "纸".into()));
            assert_eq!(received.recv_timeout(wait).unwrap(), (false, String::new()));
        }
        for (_, _, stop, _, _) in &pipes {
            stop.store(true, Ordering::Release);
        }
        for (_, _, _, done, _) in &pipes {
            assert_eq!(
                done.recv_timeout(wait),
                Err(mpsc::RecvTimeoutError::Disconnected)
            );
        }
        assert_eq!(
            pipes[0].4.recv_timeout(wait).unwrap(),
            (false, "incomplete".into())
        );
    }

    #[test]
    fn stopping_after_an_idle_poll_rechecks_the_final_line() {
        let (pipe, mut writer) = io::pipe().unwrap();
        let (released, _done) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let mut reader = Reader {
            pipe: Box::new(pipe),
            pending: Vec::new(),
            emit: Box::new(move |s| tx.send(s).is_ok()),
            stopped: Arc::new(AtomicBool::new(false)),
            stopping: false,
            drain_until: None,
            _released: released,
        };
        let mut buffer = [0u8; 32];
        reader.begin_pass();
        writeln!(writer, "tail").unwrap();
        reader.stopped.store(true, Ordering::Release);
        assert!(reader.service(Some(0), &mut buffer));
        reader.begin_pass();
        assert!(reader.drain_until.is_none());
        assert!(reader.service(Some(5), &mut buffer));
        assert_eq!(rx.try_recv().unwrap(), "tail");
        assert!(!reader.service(Some(0), &mut buffer));
    }

    #[test]
    fn eof_preserves_large_and_unterminated_lines_across_reader_restarts() {
        for _ in 0..3 {
            let (out, mut writer) = io::pipe().unwrap();
            let (err, errors) = io::pipe().unwrap();
            let (send, received) = mpsc::channel();
            let done = register(
                out,
                err,
                Arc::new(AtomicBool::new(false)),
                move |line| send.send(line).is_ok(),
                |_| true,
            )
            .unwrap();
            let large = "a".repeat(192 * 1024);
            let bytes = format!("{large}\nend");
            let writing = operit_host_native_common::scheduleNativeBlockingTask(
                "managed-runtime-pipe-test",
                move || writer.write_all(bytes.as_bytes()),
            )
            .unwrap();
            drop(errors);
            let wait = Duration::from_secs(3);
            assert_eq!(received.recv_timeout(wait).unwrap(), large);
            assert_eq!(received.recv_timeout(wait).unwrap(), "end");
            writing.join_timeout(wait).unwrap().unwrap().unwrap();
            assert_eq!(
                done.recv_timeout(wait),
                Err(mpsc::RecvTimeoutError::Disconnected)
            );
        }
    }
}
