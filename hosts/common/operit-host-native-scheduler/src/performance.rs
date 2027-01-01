//! Process-local diagnostics for the native scheduler. No thread is suspended.
use operit_host_api::{HostError, HostProcessSample, HostResult, HostThreadSample};
use std::{sync::OnceLock, time::Instant};

#[cfg(windows)]
#[path = "performance/windows.rs"]
mod platform;
#[cfg(target_vendor = "apple")]
#[path = "performance/apple.rs"]
mod platform;
#[cfg(any(target_os = "linux", target_os = "android"))]
#[path = "performance/procfs.rs"]
mod platform;

#[cfg(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android"
))]
pub(crate) use platform::{sample, thread_id};

/// Measures work on a process-wide monotonic clock, including across executor migrations.
pub(crate) fn micros() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// Hosts without a process model do not expose process counters.
#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android"
)))]
pub(crate) fn sample(_: bool) -> HostResult<HostProcessSample> {
    Err(HostError::new("Process counters unavailable on this host"))
}

/// A board executor has no OS thread identifier to correlate.
#[cfg(not(any(
    windows,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android"
)))]
pub(crate) fn thread_id() -> Option<u64> {
    None
}
