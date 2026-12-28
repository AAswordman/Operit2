use operit_host_api::{
    HostError, HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture, HostRuntimePooledTask,
};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use super::runtime_event_scheduler::browserTimerFunction;

/// Schedules one-shot runtime tasks through the browser event queue.
#[derive(Clone, Copy, Debug, Default)]
pub struct WebHostRuntimeTaskSchedulerHost;

impl WebHostRuntimeTaskSchedulerHost {
    /// Creates the browser runtime task scheduler host.
    pub fn new() -> Self {
        Self
    }
}

/// Waits for a browser-owned timer while exposing a scheduler-safe completion future.
fn waitForBrowserRuntimeDelay(delayMs: u64) -> HostRuntimeTurnFuture {
    let (mut sender, receiver) = tokio::sync::oneshot::channel();
    wasm_bindgen_futures::spawn_local(async move {
        let (fire, fired) = tokio::sync::oneshot::channel();
        let callback = Closure::once(move || { let _ = fire.send(()); });
        let timer = (|| {
            let delay = i32::try_from(delayMs).map_err(|_| HostError::new("browser runtime delay exceeds i32 milliseconds"))?;
            let clear = browserTimerFunction("clearTimeout")?;
            let id = browserTimerFunction("setTimeout")?
                .call2(&js_sys::global(), callback.as_ref().unchecked_ref(), &JsValue::from_f64(f64::from(delay)))
                .map_err(crate::common::js_error)?;
            Ok((clear, id))
        })();
        let result = match timer {
            Ok((clear, id)) => tokio::select! {
                _ = sender.closed() => {
                    let _ = clear.call1(&js_sys::global(), &id);
                    return;
                }
                result = fired => result.map_err(|_| HostError::new("browser runtime timer was cancelled")),
            },
            Err(error) => Err(error),
        };
        let _ = sender.send(result);
    });
    Box::pin(async move {
        receiver.await.map_err(|_| HostError::new("browser runtime timer was cancelled"))?
    })
}

/// Monitors cooperative tasks across turns, including those started before recording.
#[track_caller]
fn spawn_profiled(name: &str, task: impl std::future::Future<Output = ()> + 'static) {
    let mut span = operit_host_api::profile::Span::new("task", name, None);
    let name = name.to_owned();
    let location = std::panic::Location::caller();
    wasm_bindgen_futures::spawn_local(async move {
        let mut task = std::pin::pin!(task);
        std::future::poll_fn(|cx| {
            span.refresh_task(&name, location);
            let _entered = span.enter();
            task.as_mut().poll(cx)
        }).await;
        span.finish(true);
    });
}

impl HostRuntimeTaskSchedulerHost for WebHostRuntimeTaskSchedulerHost {
    /// Samples only this worker's Wasm linear memory, never browser-wide counters.
    fn performanceSample(&self, threads: bool) -> HostResult<operit_host_api::HostProcessSample> {
        let memory = wasm_bindgen::memory().unchecked_into::<js_sys::WebAssembly::Memory>();
        let bytes = js_sys::Reflect::get(&memory.buffer(), &JsValue::from_str("byteLength"))
            .map_err(crate::common::js_error)?.as_f64()
            .ok_or_else(|| HostError::new("Wasm memory length unavailable"))?;
        let mut sample = operit_host_api::HostProcessSample {
            wasmBytes: Some(bytes as u64), ..Default::default()
        };
        if threads {
            sample.threads.push(operit_host_api::HostThreadSample {
                tid: 1, name: Some("Wasm Core".into()), state: "event loop".into(), cpuUs: None,
            });
        }
        Ok(sample)
    }

    /// Identifies the cooperative Core event loop in this Wasm instance.
    fn performanceThreadId(&self) -> Option<u64> { Some(1) }

    /// Shares the browser performance clock with short operation timings.
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        self.performanceMicros().map(|us| us / 1000)
    }

    /// Reads the browser's monotonic performance clock on the active worker.
    fn performanceMicros(&self) -> HostResult<u64> {
        let global = js_sys::global();
        let performance = js_sys::Reflect::get(&global, &JsValue::from_str("performance"))
            .map_err(|error| HostError::new(format!("read browser performance clock failed: {error:?}")))?;
        let now = js_sys::Reflect::get(&performance, &JsValue::from_str("now"))
            .map_err(|error| HostError::new(format!("read browser monotonic clock method failed: {error:?}")))?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| HostError::new("browser monotonic clock is unavailable"))?;
        let value = now.call0(&performance)
            .map_err(|error| HostError::new(format!("read browser monotonic clock failed: {error:?}")))?
            .as_f64().ok_or_else(|| HostError::new("browser monotonic clock returned a nonnumeric value"))?;
        if !value.is_finite() || value < 0.0 || value >= u64::MAX as f64 {
            return Err(HostError::new("browser monotonic clock returned an invalid value"));
        }
        Ok((value * 1000.0) as u64)
    }

    /// Enqueues the task after the current browser event completes.
    fn scheduleHostRuntimeTask(&self, _taskName: &str, task: HostRuntimeTask) -> HostResult<()> {
        self.scheduleDelayedHostRuntimeTask(_taskName, 0, task)
    }

    /// Starts an asynchronous task on the browser's wasm future executor.
    fn scheduleHostRuntimeAsyncTask(
        &self,
        _taskName: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        spawn_profiled(_taskName, task());
        Ok(())
    }

    /// Executes cooperative work on the host-owned asynchronous executor.
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        _taskName: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        spawn_profiled(_taskName, task());
        Ok(())
    }

    /// Admits both stream stages together on the browser's cooperative event executor.
    fn scheduleHostRuntimePooledTask(&self, _name: &str, opening: Option<HostRuntimeAsyncTask>, task: HostRuntimePooledTask) -> HostResult<()> {
        if let Some(opening) = opening { spawn_profiled(_name, async move { opening().await }); }
        spawn_profiled(_name, task);
        Ok(())
    }

    /// Enqueues the task through the browser timer queue after the requested delay.
    fn scheduleDelayedHostRuntimeTask(
        &self,
        _taskName: &str,
        delayMs: u64,
        task: HostRuntimeTask,
    ) -> HostResult<()> {
        let delayMs: i32 = delayMs
            .try_into()
            .map_err(|_| HostError::new("browser runtime task delay exceeds i32 milliseconds"))?;
        let name = _taskName.to_owned();
        let callback = Closure::once_into_js(move || operit_host_api::anr::run(&name, task));
        let function: &js_sys::Function = callback.unchecked_ref();
        let global = js_sys::global();
        let setTimeout = js_sys::Reflect::get(&global, &JsValue::from_str("setTimeout"))
            .map_err(|error| {
                HostError::new(format!("read browser runtime timer failed: {error:?}"))
            })?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| HostError::new("browser runtime timer is unavailable"))?;
        setTimeout
            .call2(&global, function, &JsValue::from_f64(f64::from(delayMs)))
            .map(|_| ())
            .map_err(|error| {
                HostError::new(format!(
                    "schedule delayed browser runtime task failed: {error:?}"
                ))
            })
    }

    /// Waits through the browser timer queue for one platform-owned delay.
    fn waitForHostRuntimeDelay(&self, delayMs: u64) -> HostRuntimeTurnFuture {
        waitForBrowserRuntimeDelay(delayMs)
    }
}
