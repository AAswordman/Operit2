//! Bind to the packaged app, never to a title or an arbitrary URL handler.
use operit_host_api::{AgentDesktopWindow, HostError, HostResult};
use std::sync::Arc;
use windows::core::HSTRING;
use windows::Foundation::Uri;
use windows::System::{Launcher, LauncherOptions};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM},
    Storage::Packaging::Appx::GetPackageFamilyName,
    System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId,
        IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    },
};

const PACKAGE: &str = "OpenAI.Codex_2p2nqsd0c76g0";
const LOST: &str = "Codex desktop window changed. Select the window again.";

struct Desktop {
    hwnd: isize,
    pid: u32,
}

fn owner(hwnd: HWND) -> Option<u32> {
    unsafe {
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null()
            || GetWindowTextLengthW(hwnd) == 0
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
        {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() { return None; }
        let mut family = [0u16; 256];
        let mut len = family.len() as u32;
        let result = GetPackageFamilyName(process, &mut len, family.as_mut_ptr());
        CloseHandle(process);
        if result != 0 || len < 2 || len as usize > family.len() { return None; }
        family[..len as usize - 1].iter().copied().eq(PACKAGE.encode_utf16()).then_some(pid)
    }
}

unsafe extern "system" fn enumerate(hwnd: HWND, param: LPARAM) -> i32 {
    if let Some(pid) = owner(hwnd) {
        // EnumWindows invokes us synchronously during bind().
        unsafe { &mut *(param as *mut Vec<Desktop>) }.push(Desktop { hwnd: hwnd as isize, pid });
    }
    1
}

pub(super) fn bind() -> HostResult<Arc<dyn AgentDesktopWindow>> {
    let mut targets = Vec::<Desktop>::new();
    if unsafe { EnumWindows(Some(enumerate), (&mut targets as *mut Vec<Desktop>) as LPARAM) } == 0 {
        return Err(HostError::new(LOST));
    }
    match targets.len() {
        0 => Err(HostError::new("Open the official Codex desktop app on the source computer.")),
        1 => Ok(Arc::new(targets.remove(0))),
        _ => Err(HostError::new("Multiple Codex desktop windows. Keep only the intended window open.")),
    }
}

impl AgentDesktopWindow for Desktop {
    fn verified_window_id(&self) -> HostResult<String> {
        if owner(self.hwnd as HWND) != Some(self.pid) {
            return Err(HostError::new(LOST));
        }
        Ok(self.hwnd.to_string())
    }

    fn open_thread(&self, thread: &str) -> HostResult<()> {
        self.verified_window_id()?;
        let id = uuid::Uuid::parse_str(thread).map_err(|_| HostError::new("Invalid Codex thread"))?;
        let open = || -> windows::core::Result<bool> {
            let uri = Uri::CreateUri(&HSTRING::from(format!("codex://threads/{id}")))?;
            let options = LauncherOptions::new()?;
            options.SetTargetApplicationPackageFamilyName(&HSTRING::from(PACKAGE))?;
            Launcher::LaunchUriWithOptionsAsync(&uri, &options)?.join()
        };
        if !matches!(open(), Ok(true)) {
            return Err(HostError::new("Codex desktop did not accept the thread link."));
        }
        self.verified_window_id().map(|_| ())
    }
}
