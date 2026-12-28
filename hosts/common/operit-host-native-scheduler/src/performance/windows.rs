use super::*;
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use windows_sys::{
    Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
    Win32::{
        Foundation::{CloseHandle, LocalFree, FILETIME, STATUS_INFO_LENGTH_MISMATCH},
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{
                GetCurrentProcess, GetCurrentThreadId, GetProcessTimes, GetThreadDescription,
                GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
            },
            WindowsProgramming::{SYSTEM_PROCESS_INFORMATION, SYSTEM_THREAD_INFORMATION},
        },
    },
};

/// Uses the OS id, which also appears in ETW captures.
pub(crate) fn thread_id() -> Option<u64> {
    Some(unsafe { GetCurrentThreadId() }.into())
}

/// Converts the kernel's 100 ns user and kernel counters to microseconds.
fn cpu(times: &[FILETIME; 4]) -> u64 {
    times[2..]
        .iter()
        .map(|t| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64)
        .sum::<u64>()
        / 10
}

/// Reads only this process's working set and CPU on regular ticks.
pub(crate) fn sample(threads: bool) -> HostResult<HostProcessSample> {
    let pid = std::process::id();
    let mut result = HostProcessSample {
        pid: Some(pid),
        ..Default::default()
    };
    // SAFETY: the current-process pseudo handle needs no close; all outputs are writable.
    unsafe {
        let process = GetCurrentProcess();
        let mut times = [zeroed(); 4];
        if GetProcessTimes(
            process,
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        ) != 0
        {
            result.cpuUs = Some(cpu(&times));
        }
        let mut memory: PROCESS_MEMORY_COUNTERS = zeroed();
        memory.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(process, &mut memory, memory.cb) != 0 {
            result.rssBytes = Some(memory.WorkingSetSize as u64);
        }
    }
    if threads {
        result.threads = snapshot_threads(pid)?;
    }
    Ok(result)
}

/// Reads scheduler states on demand, retaining only records belonging to the current process.
fn snapshot_threads(pid: u32) -> HostResult<Vec<HostThreadSample>> {
    let mut bytes = 512 * 1024u32;
    while bytes <= 64 * 1024 * 1024 {
        let mut data = vec![0u64; bytes.div_ceil(8) as usize];
        let mut used = 0;
        // SAFETY: the allocated buffer has at least `bytes` writable bytes and 8-byte alignment.
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                data.as_mut_ptr().cast(),
                bytes,
                &mut used,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            bytes = used.saturating_add(128 * 1024).max(bytes * 2);
            continue;
        }
        if status < 0 || used > bytes {
            return Err(HostError::new(format!(
                "Process snapshot failed ({status:#x})"
            )));
        }
        let mut offset = 0;
        let base = data.as_ptr().cast::<u8>();
        while offset + size_of::<SYSTEM_PROCESS_INFORMATION>() <= used as usize {
            // SAFETY: each variable-sized record is bounded by the returned byte count.
            let info = unsafe {
                base.add(offset)
                    .cast::<SYSTEM_PROCESS_INFORMATION>()
                    .read_unaligned()
            };
            if info.UniqueProcessId as usize == pid as usize {
                offset += size_of::<SYSTEM_PROCESS_INFORMATION>();
                let count = info.NumberOfThreads as usize;
                if count > (used as usize - offset) / size_of::<SYSTEM_THREAD_INFORMATION>() {
                    break;
                }
                let mut threads = Vec::with_capacity(count);
                for _ in 0..count {
                    // SAFETY: the checked record count covers this thread entry.
                    let thread = unsafe {
                        base.add(offset)
                            .cast::<SYSTEM_THREAD_INFORMATION>()
                            .read_unaligned()
                    };
                    threads.push(describe(thread));
                    offset += size_of::<SYSTEM_THREAD_INFORMATION>();
                }
                return Ok(threads);
            }
            if info.NextEntryOffset == 0 || info.NextEntryOffset > used {
                break;
            }
            offset += info.NextEntryOffset as usize;
        }
        break;
    }
    Err(HostError::new(
        "Cannot read the current process's thread table",
    ))
}

/// A thread can exit between enumeration and opening its query handle.
fn describe(thread: SYSTEM_THREAD_INFORMATION) -> HostThreadSample {
    let tid = thread.ClientId.UniqueThread as usize as u32;
    let state = match thread.ThreadState {
        0 => "initialized".into(),
        1 => "ready".into(),
        2 => "running".into(),
        3 => "standby".into(),
        4 => "terminated".into(),
        5 => format!("waiting ({})", thread.WaitReason),
        6 => "transition".into(),
        n => format!("state {n}"),
    };
    let mut row = HostThreadSample {
        tid: tid.into(),
        name: None,
        state,
        cpuUs: None,
    };
    // SAFETY: only limited query access is requested. The handle and string are released here.
    unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, tid);
        if !handle.is_null() {
            let mut name = null_mut();
            if GetThreadDescription(handle, &mut name) >= 0 && !name.is_null() {
                let mut len = 0;
                while len < 96 && *name.add(len) != 0 {
                    len += 1;
                }
                if len != 0 {
                    row.name = Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                        name, len,
                    )));
                }
                LocalFree(name.cast());
            }
            let mut times = [zeroed(); 4];
            if GetThreadTimes(
                handle,
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            ) != 0
            {
                row.cpuUs = Some(cpu(&times));
            }
            CloseHandle(handle);
        }
    }
    row
}
