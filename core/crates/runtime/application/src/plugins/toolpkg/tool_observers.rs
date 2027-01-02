//! Limit retained tool payloads before fan-out, then isolate per-runtime owners.
use super::observer_lanes::{Pool, Task};
use operit_util::AppLogger::AppLogger;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
const TRACE: &str = "ToolPkgHookTrace";
static INGRESS: Mutex<(usize, usize)> = Mutex::new((0, 0));
pub(super) struct Reservation(usize);
impl Drop for Reservation {
    fn drop(&mut self) {
        let mut state = INGRESS.lock().unwrap_or_else(|e| e.into_inner());
        state.0 -= 1;
        state.1 -= self.0;
    }
}
pub(super) fn reserve(bytes: usize, id: u64) -> Option<Reservation> {
    let mut state = INGRESS.lock().unwrap_or_else(|e| e.into_inner());
    if state.0 >= 256 || bytes > (16usize << 20).saturating_sub(state.1) {
        drop(state);
        AppLogger::e(
            TRACE,
            &format!("observer.gap stage=ingress notificationId={id} bytes={bytes}"),
        );
        return None;
    }
    state.0 += 1;
    state.1 += bytes;
    Some(Reservation(bytes))
}
fn schedule(task: Task) -> Result<(), String> {
    operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask("operit-tool-observer", task)
        .map_err(|e| e.to_string())
}
fn failed(e: &str) {
    AppLogger::e(TRACE, &format!("observer.gap stage=schedule error={e}"));
}
pub(super) fn enqueue(
    instance: usize,
    owner: String,
    id: u64,
    bytes: usize,
    job: impl FnOnce() -> operit_plugin_sdk::javascript::JsExecutionFuture<()> + Send + 'static,
) {
    static POOL: OnceLock<Pool> = OnceLock::new();
    let pool = POOL.get_or_init(|| Pool::new(4, 64, 2 << 20, schedule, failed));
    let key = format!("{instance}:{owner}");
    let begin = Instant::now();
    let depth = pool.submit(key, bytes, Box::new(move || Box::pin(async move {
        let wait_ms = begin.elapsed().as_millis();
        let start = Instant::now();
        job().await;
        let elapsed_ms = start.elapsed().as_millis();
        if wait_ms >= 250 || elapsed_ms >= 250 {
            AppLogger::trace(TRACE, &format!("observer.slow notificationId={id} waitMs={wait_ms} workMs={elapsed_ms}"));
        }
    })));
    match depth {
        None => {
            AppLogger::e(
                TRACE,
                &format!(
                    "observer.gap stage=capacity package={owner} notificationId={id} bytes={bytes}"
                ),
            );
        }
        Some(n) if n >= 8 && n.is_power_of_two() => {
            AppLogger::trace(TRACE, &format!("observer.depth package={owner} depth={n}"));
        }
        _ => (),
    }
}

/// Account for JSON payloads without allocating another serialized buffer.
pub(super) fn payload_bytes(value: &serde_json::Value) -> usize {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(data.len());
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Counter(0);
    match serde_json::to_writer(&mut count, value) {
        Ok(()) => count.0,
        Err(_) => usize::MAX,
    }
}
