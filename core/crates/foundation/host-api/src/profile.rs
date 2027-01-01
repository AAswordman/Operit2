//! Opt-in timing hooks shared by the Host scheduler and Core. The recorder owns retention.
use std::{
    future::{poll_fn, Future},
    panic::Location,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, OnceLock,
    },
};

/// A live operation can move between workers, but is only entered while being polled.
pub trait Observation: Send + Sync {
    /// Saves the previous logical parent on the executing worker.
    fn enter(&self) -> usize;
    /// Restores that parent before yielding the worker.
    fn leave(&self, previous: usize);
    /// Publishes the terminal outcome, including cancellation by dropping the future.
    fn close(&self, outcome: &'static str);
}

type Begin = fn(
    usize,
    &'static str,
    &str,
    Option<&str>,
    &'static Location<'static>,
) -> Option<Arc<dyn Observation>>;
static BEGIN: OnceLock<Begin> = OnceLock::new();
static GENERATION: AtomicUsize = AtomicUsize::new(0);

/// Installs the Core callback once and enables a new recording generation.
pub fn enable(generation: usize, begin: Begin) {
    let _ = BEGIN.set(begin);
    GENERATION.store(generation, Ordering::Release);
}

/// Stops creating probes immediately, including on busy executor workers.
pub fn disable() {
    GENERATION.store(0, Ordering::Release);
}

/// An idle profiler requires only a generation read, with no allocations or clock reads.
#[derive(Default)]
pub struct Span {
    generation: usize,
    observation: Option<Arc<dyn Observation>>,
}

impl Span {
    /// Starts a finite operation with metadata only. Never pass arguments or result data.
    #[track_caller]
    pub fn new(kind: &'static str, name: &str, package: Option<&str>) -> Self {
        let generation = GENERATION.load(Ordering::Acquire);
        let observation = if generation == 0 {
            None
        } else {
            BEGIN
                .get()
                .and_then(|begin| begin(generation, kind, name, package, Location::caller()))
        };
        Self {
            generation,
            observation,
        }
    }

    /// Attaches pre-existing scheduler tasks when they next run, preserving submission sites.
    pub fn refresh_task(&mut self, name: &str, submitted: &'static Location<'static>) {
        let generation = GENERATION.load(Ordering::Acquire);
        if self.generation == generation {
            return;
        }
        self.generation = generation;
        self.observation = if generation == 0 {
            None
        } else {
            BEGIN
                .get()
                .and_then(|begin| begin(generation, "task", name, None, submitted))
        };
    }

    /// Sets the current call while executing synchronous work or polling a future.
    pub fn enter(&self) -> Option<Entered<'_>> {
        let call = self.observation.as_deref()?;
        Some(Entered(call, call.enter()))
    }

    /// Ends the observation before returning control to its caller.
    pub fn finish(&mut self, success: bool) {
        if let Some(call) = self.observation.take() {
            call.close(if success { "ok" } else { "error" });
        }
    }

    /// Measures queue, poll and suspended time separately on any executor.
    pub async fn track<T>(
        mut self,
        future: impl Future<Output = T>,
        success: impl FnOnce(&T) -> bool,
    ) -> T {
        if self.observation.is_none() {
            return future.await;
        }
        let mut future = std::pin::pin!(future);
        let value = poll_fn(|cx| {
            let _entered = self.enter();
            future.as_mut().poll(cx)
        })
        .await;
        self.finish(success(&value));
        value
    }
}

impl Drop for Span {
    /// A dropped future has no successful terminal result.
    fn drop(&mut self) {
        if let Some(call) = self.observation.take() {
            call.close("cancelled");
        }
    }
}

pub struct Entered<'a>(&'a dyn Observation, usize);
impl Drop for Entered<'_> {
    /// Leaves the logical call even when the worker unwinds.
    fn drop(&mut self) {
        self.0.leave(self.1);
    }
}
