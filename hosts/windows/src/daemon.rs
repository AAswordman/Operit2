//! Windows daemon transport, private files, background launch, and termination signals.

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr;
use std::sync::Mutex;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{
    GetHandleInformation, LocalFree, SetHandleInformation, ERROR_PIPE_BUSY, ERROR_PIPE_LISTENING, HANDLE,
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_PIPE};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcessToken, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, CREATE_NO_WINDOW,
};

use operit_host_native_common::DaemonHost::ControlStream;

/// Resolves the identity's local named pipe without using filesystem socket probes.
pub fn control_endpoint(directory: &Path, identity_hash: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    let namespace = format!("{:x}", Sha256::digest(directory.as_os_str().as_encoded_bytes()));
    PathBuf::from(format!(r"\\.\pipe\operit2-{}-{identity_hash}-control", &namespace[..20]))
}

/// Creates daemon directories beneath the identity's Windows storage root.
pub fn ensure_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

/// Uses the identity directory's inherited Windows permissions for daemon files.
pub fn private_open_options() -> OpenOptions {
    OpenOptions::new()
}

/// Leaves named pipe lifetime to the kernel and its open handles.
pub fn cleanup_endpoint(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Releases a security API allocation with the allocator that created it.
struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
    /// Releases the Windows local allocation exactly once.
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

#[repr(C)]
struct TokenUserBuffer {
    user: TOKEN_USER,
    sid: [u8; SECURITY_MAX_SID_SIZE as usize],
}

/// Opens a query-only token for a borrowed process handle.
fn process_token(process: windows_sys::Win32::Foundation::HANDLE) -> io::Result<OwnedHandle> {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// Reports whether the current process token is elevated by UAC.
pub fn process_is_elevated() -> io::Result<bool> {
    elevated(unsafe { GetCurrentProcess() })
}

/// Detects the locked or pre-logon desktop whose capture and input need a system token.
pub fn secure_desktop_active() -> io::Result<bool> {
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSFreeMemory, WTSQuerySessionInformationW, WTSINFOEXW, WTSSessionInfoEx,
        WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSUserName,
    };
    let mut buffer = std::ptr::null_mut();
    let mut size = 0;
    unsafe {
        if WTSQuerySessionInformationW(
            std::ptr::null_mut(), WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buffer, &mut size,
        ) == 0 {
            return Err(io::Error::last_os_error());
        }
        let info = buffer.cast::<WTSINFOEXW>();
        let flags = if size as usize >= size_of::<WTSINFOEXW>() && (*info).Level == 1 {
            Ok((*info).Data.WTSInfoExLevel1.SessionFlags)
        } else {
            Err(io::Error::other("Invalid Windows session information"))
        };
        WTSFreeMemory(buffer.cast());
        let flags = flags?;
        if flags == WTS_SESSIONSTATE_LOCK as i32 {
            return Ok(true);
        }
        let mut user = std::ptr::null_mut();
        let mut user_size = 0;
        if WTSQuerySessionInformationW(
            std::ptr::null_mut(), WTS_CURRENT_SESSION, WTSUserName, &mut user, &mut user_size,
        ) == 0 {
            return Err(io::Error::last_os_error());
        }
        let name = std::slice::from_raw_parts(user.cast::<u16>(), user_size as usize / 2);
        let text = String::from_utf16_lossy(name);
        let username = text.trim_end_matches('\0');
        WTSFreeMemory(user.cast());
        Ok(username.is_empty() || username == "SYSTEM")
    }
}

/// Checks the actual UAC token rather than membership in the Administrators group.
fn elevated(process: windows_sys::Win32::Foundation::HANDLE) -> io::Result<bool> {
    use windows_sys::Win32::Security::{TokenElevation, TOKEN_ELEVATION};
    let token = process_token(process)?;
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut length = 0;
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(), TokenElevation, ptr::addr_of_mut!(elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32, &mut length,
        )
    } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(elevation.TokenIsElevated != 0)
}

/// An elevated frontend must launch a fresh owner if the running Core has a filtered token.
pub fn gateway_needs_elevation(
    socket: &Path,
    connector: &operit_host_native_common::GatewayControlClient::GatewayConnector,
) -> Result<bool, String> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    if !elevated(unsafe { GetCurrentProcess() }).map_err(|error| error.to_string())? {
        return Ok(false);
    }
    let pid = operit_host_native_common::GatewayControlClient::gateway_process_id(socket, connector)?;
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(format!("Cannot inspect gateway {pid}: {}", io::Error::last_os_error()));
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    elevated(process.as_raw_handle()).map(|value| !value).map_err(|error| error.to_string())
}

/// Reads the process user's SID for an explicit owner-only pipe DACL.
fn current_user_sid() -> io::Result<String> {
    let token = process_token(unsafe { GetCurrentProcess() })?;
    let mut buffer: TokenUserBuffer = unsafe { std::mem::zeroed() };
    let mut length = 0;
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            &mut buffer as *mut _ as *mut c_void,
            size_of::<TokenUserBuffer>() as u32,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut text = ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(buffer.user.User.Sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let allocation = LocalAllocation(text.cast());
    let mut count = 0;
    while unsafe { *text.add(count) } != 0 {
        count += 1;
    }
    let sid = String::from_utf16(unsafe { std::slice::from_raw_parts(text, count) })
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    drop(allocation);
    Ok(sid)
}

/// Creates a local-only pipe instance with access restricted to the process user.
fn create_pipe(path: &Path, first: bool) -> io::Result<NamedPipeServer> {
    let sid = current_user_sid()?;
    let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut descriptor = ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let allocation = LocalAllocation(descriptor);
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let server = unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(path, &mut attributes as *mut _ as *mut c_void)
    };
    drop(allocation);
    server
}

/// Mio registers a read before ConnectNamedPipe completes. Its completion can
/// still report the listening state after connect() has admitted the client.
struct AcceptedPipe<T> {
    pipe: T,
    first_read: bool,
}

impl<T: AsyncRead + Unpin> AsyncRead for AcceptedPipe<T> {
    /// Consume only the stale pre-connect completion. Mio has already armed
    /// the connected read, whose readiness, EOF and errors must pass through.
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if buf.remaining() == 0 { return Poll::Ready(Ok(())); }
        let result = Pin::new(&mut self.pipe).poll_read(cx, buf);
        if self.first_read && result.is_ready() {
            self.first_read = false;
            if matches!(&result, Poll::Ready(Err(error)) if error.raw_os_error() == Some(ERROR_PIPE_LISTENING as i32)) {
                return Pin::new(&mut self.pipe).poll_read(cx, buf);
            }
        }
        result
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for AcceptedPipe<T> {
    /// Forward writes to the same connected instance.
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.pipe).poll_write(cx, bytes)
    }

    /// Forward flush readiness without waiting on the caller thread.
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_flush(cx)
    }

    /// Preserve Tokio's shutdown semantics.
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_shutdown(cx)
    }
}

/// Owns the pending pipe instance while accepted clients execute independently.
pub struct ControlListener {
    path: PathBuf,
    pending: NamedPipeServer,
}

impl ControlListener {
    /// Claims the pipe name exclusively for this identity's Core owner.
    pub fn bind(path: &Path) -> io::Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            pending: create_pipe(path, true)?,
        })
    }

    /// Arms the next instance before handing an accepted connection to Core.
    pub async fn accept(&mut self) -> io::Result<ControlStream> {
        self.pending.connect().await?;
        let next = create_pipe(&self.path, false)?;
        let connected = std::mem::replace(&mut self.pending, next);
        Ok(Box::new(AcceptedPipe { pipe: connected, first_read: true }))
    }
}

/// Waits for an available instance of the same named pipe under the caller's timeout.
pub async fn connect(path: &Path) -> io::Result<ControlStream> {
    loop {
        match ClientOptions::new().open(path) {
            Ok(client) => return Ok(Box::new(client)),
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Hides short-lived management commands launched by a desktop frontend.
pub fn configure_hidden_command(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Borrows a launcher's standard pipe only for the duration of CreateProcess.
/// The owner keeps the open handle and its original standard-stream assignment.
struct LauncherPipe(HANDLE);

impl LauncherPipe {
    fn isolate(handle: HANDLE) -> io::Result<Option<Self>> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE
            || unsafe { GetFileType(handle) } != FILE_TYPE_PIPE
        {
            return Ok(None);
        }
        let mut flags = 0;
        if unsafe { GetHandleInformation(handle, &mut flags) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if flags & HANDLE_FLAG_INHERIT == 0 {
            return Ok(None);
        }
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(Self(handle)))
    }
}

impl Drop for LauncherPipe {
    fn drop(&mut self) {
        // Restore only the flag we changed, including on spawn or setup failure.
        unsafe { SetHandleInformation(self.0, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    }
}

/// Starts the daemon without a console or attachment to the invoking process group.
pub fn spawn_detached(command: &mut Command) -> io::Result<Child> {
    // DETACHED_PROCESS controls console attachment. Even with stdout/stderr
    // redirected to gateway.out, extra inheritable pipe handles would keep a
    // caller capturing `gateway start` from seeing EOF until the daemon exits.
    // Serialize the short borrow so overlapping launches cannot restore early.
    static SPAWN: Mutex<()> = Mutex::new(());
    let _lock = SPAWN.lock().map_err(|_| io::Error::other("daemon spawn lock poisoned"))?;
    let _pipes = [
        LauncherPipe::isolate(io::stdin().as_raw_handle())?,
        LauncherPipe::isolate(io::stdout().as_raw_handle())?,
        LauncherPipe::isolate(io::stderr().as_raw_handle())?,
    ];
    command
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
}

/// Waits for Windows console close, logoff, or system shutdown notifications.
pub async fn termination_signal() -> io::Result<()> {
    let mut close = tokio::signal::windows::ctrl_close()?;
    let mut logoff = tokio::signal::windows::ctrl_logoff()?;
    let mut shutdown = tokio::signal::windows::ctrl_shutdown()?;
    tokio::select! {
        _ = close.recv() => Ok(()),
        _ = logoff.recv() => Ok(()),
        _ = shutdown.recv() => Ok(()),
    }
}

#[cfg(test)]
#[path = "../../tests/daemon.rs"]
mod transport_tests;

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use windows_sys::Win32::System::Console::GetConsoleWindow;

    use super::transport_tests::TestEndpoint;
    use super::{connect, spawn_detached, termination_signal, ControlListener};

    /// Exercise capture -> short-lived launcher -> long-lived redirected service.
    #[test]
    fn detached_service_releases_launcher_pipes() {
        use std::fs;
        use std::io::{self, Write};
        use std::os::windows::io::AsRawHandle;
        use std::path::PathBuf;
        use std::time::Instant;
        use windows_sys::Win32::Foundation::{
            GetHandleInformation, SetHandleInformation, HANDLE_FLAG_INHERIT,
        };

        const DIR: &str = "OPERIT_DAEMON_CAPTURE_PROBE_DIR";
        const SERVICE: &str = "OPERIT_DAEMON_CAPTURE_SERVICE";
        const TEST: &str = "daemon::tests::detached_service_releases_launcher_pipes";
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", TEST, "--nocapture"]).stdin(Stdio::null());
        if let Some(dir) = std::env::var_os(DIR).map(PathBuf::from) {
            if std::env::var_os(SERVICE).is_some() {
                writeln!(io::stdout(), "daemon stdout").unwrap();
                writeln!(io::stderr(), "daemon stderr").unwrap();
                fs::write(dir.join("ready"), []).unwrap();
                let deadline = Instant::now() + Duration::from_secs(30);
                while dir.join("hold").exists() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(20));
                }
                return;
            }

            // Only this isolated launcher has its pipe flags changed by the test.
            let pipes = [io::stdout().as_raw_handle(), io::stderr().as_raw_handle()];
            for pipe in pipes {
                assert_ne!(unsafe { SetHandleInformation(pipe, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }, 0);
            }
            let check_flags = || {
                for pipe in pipes {
                    let mut flags = 0;
                    assert_ne!(unsafe { GetHandleInformation(pipe, &mut flags) }, 0);
                    assert_ne!(flags & HANDLE_FLAG_INHERIT, 0);
                }
            };
            assert!(spawn_detached(&mut Command::new(dir.join("absent.exe"))).is_err());
            check_flags();
            let log = fs::File::create(dir.join("daemon.log")).unwrap();
            command.env(SERVICE, "1").stderr(log.try_clone().unwrap()).stdout(log);
            let _service = spawn_detached(&mut command).unwrap();
            check_flags();
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("hold"), []).unwrap();
        command.env(DIR, dir.path()).env_remove(SERVICE);
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let _ = tx.send(command.output());
        });
        let result = rx.recv_timeout(Duration::from_secs(10));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !dir.path().join("ready").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        fs::remove_file(dir.path().join("hold")).unwrap();
        let output = result.expect("launcher pipes still open while daemon is running").unwrap();
        reader.join().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(dir.path().join("ready").exists());
        let log = fs::read_to_string(dir.path().join("daemon.log")).unwrap();
        assert!(log.contains("daemon stdout") && log.contains("daemon stderr"));
    }

    /// Injects the delayed Windows completion before data and again after it.
    #[tokio::test]
    async fn only_preconnect_listening_completion_is_consumed() {
        use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};
        use std::{io, pin::Pin, task::{Context, Poll}};
        struct Completions(u8);
        impl AsyncRead for Completions {
            /// Emit listening, pending, data, then a real transport failure.
            fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
                self.0 += 1;
                match self.0 {
                    2 => { cx.waker().wake_by_ref(); Poll::Pending }
                    3 => { buf.put_slice(b"x"); Poll::Ready(Ok(())) }
                    _ => Poll::Ready(Err(io::Error::from_raw_os_error(536))),
                }
            }
        }
        let mut pipe = super::AcceptedPipe { pipe: Completions(0), first_read: true };
        assert_eq!(pipe.read_u8().await.unwrap(), b'x');
        assert_eq!(pipe.read_u8().await.unwrap_err().raw_os_error(), Some(536));
    }

    /// Checks that an existing named pipe cannot be taken over by another listener.
    #[tokio::test]
    async fn first_pipe_instance_rejects_another_listener() {
        let endpoint = TestEndpoint::new();
        let listener = ControlListener::bind(&endpoint.0).expect("owner bind");
        assert!(ControlListener::bind(&endpoint.0).is_err());
        drop(listener);
    }

    /// Checks that busy pipe waits yield to the executor and respect caller deadlines.
    #[tokio::test]
    async fn busy_pipe_wait_is_cancellable() {
        let endpoint = TestEndpoint::new();
        let mut listener = ControlListener::bind(&endpoint.0).expect("bind");
        let first = connect(&endpoint.0).await.expect("first client");
        assert!(
            tokio::time::timeout(Duration::from_millis(80), connect(&endpoint.0))
                .await
                .is_err()
        );
        let accepted = listener.accept().await.expect("accept first client");
        let second = connect(&endpoint.0).await.expect("next instance");
        drop((first, accepted, second, listener));
    }

    /// Re-executes this probe through the production launcher and checks its console isolation.
    #[test]
    fn detached_process_has_no_console() {
        const PROBE: &str = "OPERIT_DAEMON_DETACHED_CHILD_PROBE";
        if std::env::var_os(PROBE) == Some(OsString::from("1")) {
            assert!(
                unsafe { GetConsoleWindow() }.is_null(),
                "detached child acquired a console"
            );
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("probe runtime");
            runtime.block_on(async {
                let signal = tokio::time::timeout(Duration::from_millis(100), async {
                    tokio::select! {
                        result = tokio::signal::ctrl_c() => result,
                        result = termination_signal() => result,
                    }
                })
                .await;
                assert!(
                    signal.is_err(),
                    "detached signal registration failed or terminated: {signal:?}"
                );
            });
            return;
        }
        let mut command = Command::new(std::env::current_exe().expect("test executable"));
        command
            .args(["--exact", "daemon::tests::detached_process_has_no_console"])
            .env(PROBE, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = spawn_detached(&mut command)
            .expect("detached spawn")
            .wait_with_output()
            .expect("probe exit");
        assert!(
            output.status.success(),
            "detached probe failed: {}\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
