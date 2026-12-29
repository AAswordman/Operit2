//! Owns piped subprocesses and cancellable readers for native managed-runtime hosts.
use operit_host_api::{
    HostError, HostResult, ManagedRuntimeProcess, RuntimeCommandOutput, RuntimeProcessRequest,
};
use std::{
    collections::VecDeque,
    io::{self, Write},
    process::{Child, ChildStdin},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    time::Duration,
};

#[path = "managed_runtime_pipes.rs"]
mod pipes;

pub struct NativeManagedRuntimeProcess {
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    stdoutRx: Mutex<Receiver<String>>,
    stderrLines: Arc<Mutex<VecDeque<String>>>,
    stopped: Arc<AtomicBool>,
    readers: Mutex<Option<Receiver<()>>>,
}

impl NativeManagedRuntimeProcess {
    /// Takes ownership before any fallible setup so errors also terminate and reap the child.
    pub fn start(child: Child) -> HostResult<Box<dyn ManagedRuntimeProcess>> {
        let (stdoutTx, stdoutRx) = mpsc::channel();
        let stderrLines = Arc::new(Mutex::new(VecDeque::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let mut process = Self {
            child: Mutex::new(child),
            stdin: Mutex::new(None),
            stdoutRx: Mutex::new(stdoutRx),
            stderrLines: stderrLines.clone(),
            stopped: stopped.clone(),
            readers: Mutex::new(None),
        };
        let child = process.child.get_mut().unwrap();
        let missingPipe = || HostError::new("managed runtime stdio pipe unavailable");
        *process.stdin.get_mut().unwrap() = Some(child.stdin.take().ok_or_else(missingPipe)?);
        let stdout = child.stdout.take().ok_or_else(missingPipe)?;
        let stderr = child.stderr.take().ok_or_else(missingPipe)?;
        *process.readers.get_mut().unwrap() = Some(pipes::start(
            stdout,
            stderr,
            stopped,
            move |line| stdoutTx.send(line).is_ok(),
            move |line| {
                let mut lines = stderrLines.lock().unwrap_or_else(|error| error.into_inner());
                lines.push_back(line + "\n");
                while lines.len() > 400 {
                    lines.pop_front();
                }
                true
            },
        )?);
        Ok(Box::new(process))
    }

    pub fn run(mut command: std::process::Command) -> HostResult<RuntimeCommandOutput> {
        let output = command.output()?;
        Ok(RuntimeCommandOutput {
            exitCode: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        })
    }

    fn writeFrames<'a>(&self, lines: impl IntoIterator<Item = &'a str>) -> HostResult<()> {
        let frame: Vec<u8> = lines
            .into_iter()
            .flat_map(|line| line.bytes().chain([b'\n']))
            .collect();
        let mut stdin = self
            .stdin
            .lock()
            .map_err(|_| HostError::new("stdin mutex poisoned"))?;
        let stdin = stdin
            .as_mut()
            .ok_or_else(|| HostError::new("managed runtime stdin is closed"))?;
        stdin.write_all(&frame)?;
        Ok(stdin.flush()?)
    }

    fn closePipes(&self) -> HostResult<()> {
        self.stopped.store(true, Ordering::Release);
        self.stdin
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let mut readers = self.readers.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(done) = readers.as_ref() {
            if done.recv_timeout(Duration::from_secs(1)) == Err(mpsc::RecvTimeoutError::Timeout) {
                return Err(HostError::new("Timed out draining managed process output"));
            }
            readers.take();
        }
        Ok(())
    }
}

impl Drop for NativeManagedRuntimeProcess {
    fn drop(&mut self) {
        let _ = self.kill();
    }
}

impl ManagedRuntimeProcess for NativeManagedRuntimeProcess {
    fn writeLine(&self, line: &str) -> HostResult<()> {
        self.writeFrames([line])
    }
    fn writeLines(&self, lines: &[String]) -> HostResult<()> {
        self.writeFrames(lines.iter().map(String::as_str))
    }
    fn readStdoutLine(&self, timeoutMs: u64) -> HostResult<Option<String>> {
        let receiver = self
            .stdoutRx
            .lock()
            .map_err(|_| HostError::new("stdout mutex poisoned"))?;
        Ok(receiver.recv_timeout(Duration::from_millis(timeoutMs)).ok())
    }
    fn drainStderr(&self) -> HostResult<String> {
        let lines = {
            let mut pending = self.stderrLines.lock().map_err(|_| HostError::new("stderr mutex poisoned"))?;
            std::mem::take(&mut *pending)
        };
        Ok(lines.into_iter().collect())
    }

    fn isRunning(&self) -> HostResult<bool> {
        let running = self
            .child
            .lock()
            .map_err(|_| HostError::new("child mutex poisoned"))?
            .try_wait()?
            .is_none();
        if !running {
            self.closePipes()?;
        }
        Ok(running)
    }
    fn kill(&self) -> HostResult<()> {
        let result = (|| -> io::Result<()> {
            let mut child = self.child.lock().unwrap_or_else(|error| error.into_inner());
            if child.try_wait()?.is_none() {
                child.kill()?;
                child.wait()?;
            }
            Ok(())
        })();
        let drained = self.closePipes();
        result.map_err(HostError::from)?;
        drained
    }
}

/// Applies the same arguments, environment, and working directory to persistent and one-shot commands.
pub fn runtimeCommand(executable: String, request: RuntimeProcessRequest) -> std::process::Command {
    #[cfg(windows)]
    let mut command = crate::process::background_command(executable);
    #[cfg(unix)]
    let mut command = std::process::Command::new(executable);
    command.args(request.args).envs(request.env);
    if let Some(cwd) = request.cwd {
        command.current_dir(cwd);
    }
    command
}

/// Resolves explicit paths before falling back to PATH, consistently across native hosts.
pub fn ensureExecutablePath(path: &str) -> HostResult<String> {
    if std::path::Path::new(path).exists() {
        return Ok(path.to_owned());
    }
    findExecutable(&[path]).ok_or_else(|| HostError::new(format!("Executable not found: {path}")))
}

pub fn findExecutable(names: &[&str]) -> Option<String> {
    for dir in std::env::split_paths(&std::env::var_os("PATH")?) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
            #[cfg(windows)]
            if candidate.extension().is_none() {
                if let Some(extensions) = std::env::var_os("PATHEXT") {
                    for extension in extensions.to_string_lossy().split(';') {
                        let executable = dir.join(format!("{name}{extension}"));
                        if executable.is_file() {
                            return Some(executable.to_string_lossy().to_string());
                        }
                    }
                }
            }
        }
    }
    None
}
