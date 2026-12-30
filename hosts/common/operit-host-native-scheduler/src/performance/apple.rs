use super::*;
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
};

extern "C" {
    /// Releases the send right returned for each thread by task_threads.
    fn mach_port_deallocate(
        task: libc::mach_port_t,
        name: libc::mach_port_t,
    ) -> libc::kern_return_t;
}

/// Returns the same kernel identifier as THREAD_IDENTIFIER_INFO.
pub(crate) fn thread_id() -> Option<u64> {
    let mut id = 0;
    let status = unsafe { libc::pthread_threadid_np(libc::pthread_self(), &mut id) };
    (status == 0).then_some(id)
}

/// Reads task residency and total process time independently of thread churn.
pub(crate) fn sample(threads: bool) -> HostResult<HostProcessSample> {
    let mut sample = HostProcessSample {
        pid: Some(std::process::id()),
        ..Default::default()
    };
    // SAFETY: all Mach info buffers use the matching flavor and count in natural words.
    unsafe {
        let task = libc::mach_task_self();
        let mut usage: libc::rusage = zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut usage) == 0 {
            let micros = |t: libc::timeval| t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64;
            sample.cpuUs = Some(micros(usage.ru_utime) + micros(usage.ru_stime));
        }
        let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
        let mut info: libc::mach_task_basic_info = zeroed();
        if libc::task_info(
            task,
            libc::MACH_TASK_BASIC_INFO,
            (&raw mut info).cast(),
            &mut count,
        ) == 0
        {
            sample.rssBytes = Some(info.resident_size);
        }
        if threads {
            let mut list = null_mut();
            let mut len = 0;
            if libc::task_threads(task, &mut list, &mut len) != 0 {
                return Err(HostError::new("Mach thread enumeration failed"));
            }
            for i in 0..len as usize {
                let port = *list.add(i);
                if let Some(row) = describe(port) {
                    sample.threads.push(row);
                }
                mach_port_deallocate(task, port);
            }
            libc::vm_deallocate(
                task,
                list as usize,
                len as usize * size_of::<libc::thread_act_t>(),
            );
        }
    }
    Ok(sample)
}

/// Reads a single thread without suspending it or retaining a pthread pointer.
fn describe(port: libc::thread_act_t) -> Option<HostThreadSample> {
    // SAFETY: the caller retains the thread port throughout both read-only queries.
    unsafe {
        let mut id: libc::thread_identifier_info = zeroed();
        let mut basic: libc::thread_basic_info = zeroed();
        let mut count = libc::THREAD_IDENTIFIER_INFO_COUNT;
        if libc::thread_info(
            port,
            libc::THREAD_IDENTIFIER_INFO as _,
            (&raw mut id).cast(),
            &mut count,
        ) != 0
        {
            return None;
        }
        count = libc::THREAD_BASIC_INFO_COUNT;
        if libc::thread_info(
            port,
            libc::THREAD_BASIC_INFO as _,
            (&raw mut basic).cast(),
            &mut count,
        ) != 0
        {
            return None;
        }
        let micros = |t: libc::time_value_t| t.seconds as u64 * 1_000_000 + t.microseconds as u64;
        let state = match basic.run_state {
            libc::TH_STATE_RUNNING => "running",
            libc::TH_STATE_STOPPED => "stopped",
            libc::TH_STATE_WAITING => "waiting",
            libc::TH_STATE_UNINTERRUPTIBLE => "uninterruptible",
            libc::TH_STATE_HALTED => "halted",
            _ => "unknown",
        };
        Some(HostThreadSample {
            tid: id.thread_id,
            name: None,
            state: state.into(),
            cpuUs: Some(micros(basic.user_time) + micros(basic.system_time)),
        })
    }
}
