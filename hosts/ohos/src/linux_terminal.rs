//! Adapts the shared interpreter's nonblocking socket to the existing terminal protocol.
use std::ffi::{c_char, c_void, CString};
use std::io;
use std::mem::ManuallyDrop;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use operit_host_api::{HostError, HostResult};
use portable_pty::{Child, ChildKiller, CommandBuilder, ExitStatus, MasterPty, PtyPair, PtySize, SlavePty};

type Start = unsafe extern "C" fn(*const c_char, *const *const c_char, *const *const c_char, *const c_char,
    *const *const c_char, *const *const c_char, u32, u32, *mut i32) -> *mut c_void;
#[derive(Debug)]
pub(crate) struct LinuxTerminalApi {
    _library: ManuallyDrop<libloading::Library>,
    start: Start,
    resize: unsafe extern "C" fn(*mut c_void, u32, u32) -> i32,
    status: unsafe extern "C" fn(*mut c_void, *mut i32) -> i32,
    signal: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    release: unsafe extern "C" fn(*mut c_void),
}

impl LinuxTerminalApi {
    /// Requires an engine that actually exports virtual directory support.
    pub(crate) fn enablePeerMounts(&self) -> HostResult<()> {
        use operit_host_native_common::TerminalDirectory::{operit_terminal_peer_read, PeerReader};
        unsafe {
            let register = self._library.get::<extern "C" fn(PeerReader)>(b"ort_linux_terminal_peer_reader\0")
                .map_err(|_| HostError::new("This OpenHarmony interpreter does not support remote workspace mounts"))?;
            register(operit_terminal_peer_read);
        }
        Ok(())
    }

    /// Resolves the architecture-selected runtime from the application's native libraries.
    pub(crate) fn load() -> HostResult<Arc<Self>> {
        unsafe {
            let library = libloading::Library::new("liboperit_linux_terminal.so")
                .map_err(|error| HostError::new(format!("Linux terminal library: {error}")))?;
            let api = Self {
                start: *library.get(b"ort_linux_terminal_start\0").map_err(abi_error)?,
                resize: *library.get(b"ort_linux_terminal_resize\0").map_err(abi_error)?,
                status: *library.get(b"ort_linux_terminal_status\0").map_err(abi_error)?,
                signal: *library.get(b"ort_linux_terminal_signal\0").map_err(abi_error)?,
                release: *library.get(b"ort_linux_terminal_release\0").map_err(abi_error)?,
                // Detached guest workers and iSH's kernel remain process-owned after Host teardown.
                _library: ManuallyDrop::new(library),
            };
            Ok(Arc::new(api))
        }
    }

    /// Allocates transport ownership; guest execution starts only when the shared host spawns.
    pub(crate) fn open(self: &Arc<Self>, root: &Path, hosts: &[PathBuf], size: PtySize) -> HostResult<PtyPair> {
        let state = Arc::new(State { api: self.clone(), root: root.into(), hosts: hosts.to_vec(),
            size: AtomicU32::new((u32::from(size.cols) << 16) | u32::from(size.rows)), session: OnceLock::new() });
        Ok(PtyPair { master: Box::new(Master(state.clone())), slave: Box::new(Slave(state)) })
    }
}

/// Attaches one precise loader failure to the terminal ABI boundary.
fn abi_error(error: libloading::Error) -> HostError { HostError::new(format!("Linux terminal ABI: {error}")) }

#[derive(Debug)]
struct EngineSession { api: Arc<LinuxTerminalApi>, handle: usize, descriptor: OwnedFd }
impl Drop for EngineSession {
    /// Releases public ownership while the engine worker completes teardown independently.
    fn drop(&mut self) { unsafe { (self.api.release)(self.handle as *mut c_void); } }
}
#[derive(Debug)]
struct State { api: Arc<LinuxTerminalApi>, root: PathBuf, hosts: Vec<PathBuf>, size: AtomicU32, session: OnceLock<EngineSession> }
impl State {
    /// Requires successful publication of the engine's owned session.
    fn session(&self) -> io::Result<&EngineSession> {
        self.session.get().ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "Linux terminal has not started"))
    }
    /// Reads the atomic exit receipt and preserves explicit interpreter failures.
    fn status(&self) -> io::Result<Option<ExitStatus>> {
        let session = self.session()?;
        let mut code = 0;
        match unsafe { (self.api.status)(session.handle as *mut c_void, &mut code) } {
            0 => Ok(None), 1 => Ok(Some(ExitStatus::with_exit_code(code as u32))),
            error => Err(io::Error::from_raw_os_error(-error)),
        }
    }
    /// Queues termination instead of synchronously waiting for interpreter work.
    fn kill(&self) -> io::Result<()> {
        let session = self.session()?;
        result(unsafe { (self.api.signal)(session.handle as *mut c_void, 9) })
    }
}
/// Converts the engine's Linux-style status into a portable native error.
fn result(value: i32) -> io::Result<()> { if value < 0 { Err(io::Error::from_raw_os_error(-value)) } else { Ok(()) } }

#[derive(Debug)]
struct Master(Arc<State>);
impl MasterPty for Master {
    /// Publishes geometry through the engine's nonblocking control queue.
    fn resize(&self, size: PtySize) -> anyhow::Result<()> {
        let session = self.0.session()?;
        result(unsafe { (self.0.api.resize)(session.handle as *mut c_void, size.cols.into(), size.rows.into()) })?;
        self.0.size.store((u32::from(size.cols) << 16) | u32::from(size.rows), Ordering::Release); Ok(())
    }
    /// Reads the last accepted terminal dimensions.
    fn get_size(&self) -> anyhow::Result<PtySize> {
        let value = self.0.size.load(Ordering::Acquire);
        Ok(PtySize { cols: (value >> 16) as u16, rows: value as u16, pixel_width: 0, pixel_height: 0 })
    }
    /// Provides a descriptor clone without changing engine ownership.
    fn try_clone_reader(&self) -> anyhow::Result<Box<dyn io::Read + Send>> {
        Ok(Box::new(std::fs::File::from(self.0.session()?.descriptor.try_clone()?)))
    }
    /// Uses the Host scheduler's readiness-aware writer for the socket.
    fn take_writer(&self) -> anyhow::Result<Box<dyn io::Write + Send>> {
        Ok(Box::new(operit_host_native_scheduler::NativeFdWriter(std::fs::File::from(self.0.session()?.descriptor.try_clone()?))))
    }
    /// Guest process identifiers never identify host operating-system processes.
    fn process_group_leader(&self) -> Option<libc::pid_t> { None }
    /// Exposes the socket to the shared Host readiness reader.
    fn as_raw_fd(&self) -> Option<i32> { self.0.session.get().map(|session| session.descriptor.as_raw_fd()) }
    /// Software PTYs do not require a privileged host device path.
    fn tty_name(&self) -> Option<PathBuf> { None }
}

struct Slave(Arc<State>);
impl SlavePty for Slave {
    /// Copies shell arguments and starts the architecture-selected interpreter asynchronously.
    fn spawn_command(&self, command: CommandBuilder) -> anyhow::Result<Box<dyn Child + Send + Sync>> {
        let root = CString::new(self.0.root.as_os_str().as_bytes())?;
        // The launcher itself starts at /, but the interpreter must mount the requested guest cwd first.
        let working_directory = command.iter_extra_env_as_str()
            .find_map(|(key, value)| (key == super::terminal::VROOT_HOST_WORKING_DIRECTORY_ENV).then_some(value))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Linux cwd is required"))?;
        let mut host_paths = self.0.hosts.clone();
        if let Ok(host_path) = Path::new(working_directory).strip_prefix(super::terminal::VROOT_HOST_MOUNT_ROOT) {
            let host_path = Path::new("/").join(host_path);
            if !host_path.is_absolute() || !host_path.is_dir() {
                return Err(io::Error::new(io::ErrorKind::NotFound, "Linux terminal working directory is not an accessible host directory").into());
            }
            if !host_paths.iter().any(|mounted| host_path.starts_with(mounted)) {
                host_paths.push(host_path);
            }
        }
        let hosts: Vec<CString> = host_paths.iter().map(|path| CString::new(path.as_os_str().as_bytes())).collect::<Result<_,_>>()?;
        let guests: Vec<CString> = host_paths.iter().map(|path| CString::new(format!("/mnt/host-root{}", path.display()))).collect::<Result<_,_>>()?;
        let mut sources: Vec<_> = hosts.iter().map(|path| path.as_ptr()).collect(); sources.push(std::ptr::null());
        let mut targets: Vec<_> = guests.iter().map(|path| path.as_ptr()).collect(); targets.push(std::ptr::null());
        let cwd = CString::new(working_directory.as_bytes())?;
        let args: Vec<CString> = command.get_argv().iter().map(|value| CString::new(value.as_bytes())).collect::<Result<_, _>>()?;
        let env: Vec<CString> = command.iter_extra_env_as_str().map(|(key,value)| CString::new(format!("{key}={value}"))).collect::<Result<_, _>>()?;
        let mut argv: Vec<_> = args.iter().map(|value| value.as_ptr()).collect(); argv.push(std::ptr::null());
        let mut envp: Vec<_> = env.iter().map(|value| value.as_ptr()).collect(); envp.push(std::ptr::null());
        let size = self.0.size.load(Ordering::Acquire);
        let mut fd = -1;
        let handle = unsafe { (self.0.api.start)(root.as_ptr(), sources.as_ptr(), targets.as_ptr(), cwd.as_ptr(), argv.as_ptr(), envp.as_ptr(), size >> 16, size & 65535, &mut fd) };
        if handle.is_null() { return Err(io::Error::last_os_error().into()); }
        let session = EngineSession { api: self.0.api.clone(), handle: handle as usize, descriptor: unsafe { OwnedFd::from_raw_fd(fd) } };
        self.0.session.set(session).map_err(|_| io::Error::new(io::ErrorKind::AlreadyExists, "Linux PTY already started"))?;
        Ok(Box::new(Process(self.0.clone())))
    }
}
#[derive(Debug)]
struct Process(Arc<State>);
impl ChildKiller for Process {
    /// Requests guest cancellation through the engine's control queue.
    fn kill(&mut self) -> io::Result<()> { self.0.kill() }
    /// Shares only cancellation ownership, without creating host child handles.
    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> { Box::new(Process(self.0.clone())) }
}
impl Child for Process {
    /// Polls a published receipt without blocking the calling Host task.
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> { self.0.status() }
    /// Rejects synchronous waits; callers observe exit through the output readiness stream.
    fn wait(&mut self) -> io::Result<ExitStatus> {
        self.0.status()?.ok_or_else(|| io::Error::new(io::ErrorKind::WouldBlock, "Linux terminal exit is asynchronous"))
    }
    /// Keeps guest identifiers separate from host process signals.
    fn process_id(&self) -> Option<u32> { None }
}
