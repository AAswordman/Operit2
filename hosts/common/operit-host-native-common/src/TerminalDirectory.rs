//! Per-session directory capabilities for native filesystem callbacks.
use operit_host_api::{HostError, HostOperationFuture, HostResult, TerminalDirectory, TerminalDirectoryMount};
use std::sync::{Arc, LazyLock, Mutex};
use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CStr};

type Directory = Arc<dyn TerminalDirectory>;
/// Exposes peer files to a desktop shell through a process-owned filesystem driver.
#[cfg(all(feature = "http", any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub fn desktop(directory: Directory) -> HostResult<TerminalDirectoryMount> {
    operit_host_native_http::terminal_mount::attach(directory, uuid::Uuid::new_v4().simple().to_string())
}
static MOUNTS: LazyLock<Mutex<BTreeMap<String, Directory>>> = LazyLock::new(Default::default);
struct Lease(String);

impl Drop for Lease {
    /// Revokes access even when the terminal fails during startup.
    fn drop(&mut self) { MOUNTS.lock().unwrap().remove(&self.0); }
}

/// Runs network work on the host executor while the calling filesystem worker awaits its result.
pub fn fileOperation<T: Send + 'static>(operation: HostOperationFuture<'static, T>) -> HostResult<T> {
    crate::NativeHostRuntimeTaskSchedulerHost::new().runNetworkTask("terminal-files", move || operation)
}

/// Checks the selected directory and issues a capability for one guest only.
pub fn mount(directory: Directory) -> HostResult<TerminalDirectoryMount> {
    fileOperation(directory.list(""))?;
    let path = format!("/mnt/operit/{}", uuid::Uuid::new_v4().simple());
    MOUNTS.lock().unwrap().insert(path.clone(), directory);
    Ok(TerminalDirectoryMount { path: path.clone(), lease: Box::new(Lease(path)) })
}

/// Borrows an active mount without holding the registry across a device request.
pub fn directory(root: &str) -> HostResult<Directory> {
    MOUNTS.lock().unwrap().get(root).cloned().ok_or_else(|| HostError::new("Terminal mount is closed"))
}

type Emit = extern "C" fn(*mut c_void, *const u8, usize, i64);
pub type PeerReader = unsafe extern "C" fn(*const c_char, *const c_char, i32, *mut c_void, Emit) -> i32;

/// Streams borrowed names or bytes to the VM during a synchronous filesystem call.
/// Safety: the VM holds both C strings and the receiver valid until the call returns.
pub unsafe extern "C" fn operit_terminal_peer_read(root: *const c_char, path: *const c_char, list: i32, context: *mut c_void, emit: Emit) -> i32 {
    let (Ok(root), Ok(path)) = (CStr::from_ptr(root).to_str(), CStr::from_ptr(path).to_str()) else { return 0 };
    let Ok(mount) = directory(root) else { return 0 };
    if list != 0 {
        let Ok(entries) = fileOperation(mount.list(path)) else { return 0 };
        for entry in entries {
            emit(context, entry.name.as_ptr(), entry.name.len(), if entry.isDirectory { -1 } else { entry.size.max(0) });
        }
    } else {
        let Ok(bytes) = fileOperation(mount.read(path)) else { return 0 };
        emit(context, bytes.as_ptr(), bytes.len(), bytes.len() as i64);
    }
    1
}
