//! HarmonyOS JavaScript implementation behind the existing Host contract.
#![allow(non_snake_case)]
mod ffi;

use operit_host_api::{
    HostError, HostJavaScriptAsyncJsonCallback, HostJavaScriptBinaryCallback,
    HostJavaScriptBootstrap, HostJavaScriptCallback, HostJavaScriptCodeCache,
    HostJavaScriptInterruptController, HostJavaScriptRuntime, HostJavaScriptValue, HostResult,
};
use operit_host_native_scheduler::{JavaScriptInterrupt, JavaScriptRuntimeHost};
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
enum Binding {
    Sync(HostJavaScriptCallback),
    Async(HostJavaScriptAsyncJsonCallback),
    Binary(HostJavaScriptBinaryCallback),
    Constructor(Arc<HostJavaScriptCodeCache>),
}

struct Callbacks {
    bindings: RefCell<Vec<Binding>>,
    engine: Cell<*mut ffi::Engine>,
    interrupt: Arc<JavaScriptInterrupt>,
}

/// Keeps the isolate affine; only its interrupt controller crosses thread boundaries.
struct OhosJavaScriptRuntime {
    callbacks: Box<Callbacks>,
    engine: *mut ffi::Engine,
    lifetime: Arc<Mutex<Option<usize>>>,
    bootstrap: Arc<HostJavaScriptBootstrap>,
    cache: Arc<HostJavaScriptCodeCache>,
}

/// Selects Chromium V8 in the OHOS assembly and reuses shared affine state ownership.
pub fn createJavaScriptRuntimeHost() -> JavaScriptRuntimeHost {
    JavaScriptRuntimeHost::withRuntimeFactory(Arc::new(|bootstrap, cache| {
        Ok(Box::new(OhosJavaScriptRuntime::new(bootstrap, cache)?))
    }))
}

impl OhosJavaScriptRuntime {
    /// Creates an independent realm and makes late cancellation safe after destruction.
    fn new(
        bootstrap: Arc<HostJavaScriptBootstrap>,
        cache: Arc<HostJavaScriptCodeCache>,
    ) -> HostResult<Self> {
        let lifetime = Arc::new(Mutex::new(None::<usize>));
        let terminate = lifetime.clone();
        let resume = lifetime.clone();
        let interrupt = JavaScriptInterrupt::new(
            Arc::new(move || {
                if let Some(engine) = *terminate.lock().expect("OHOS V8 lifetime poisoned") {
                    unsafe { ffi::ohjs_terminate(engine as *mut ffi::Engine) }
                }
            }),
            Arc::new(move || {
                if let Some(engine) = *resume.lock().expect("OHOS V8 lifetime poisoned") {
                    unsafe { ffi::ohjs_resume(engine as *mut ffi::Engine) }
                }
            }),
            Arc::default(),
        )?;
        let mut callbacks = Box::new(Callbacks {
            bindings: RefCell::default(),
            engine: Cell::new(std::ptr::null_mut()),
            interrupt,
        });
        let engine =
            unsafe { ffi::ohjs_create((&mut *callbacks as *mut Callbacks).cast(), dispatch) };
        if engine.is_null() {
            return Err(HostError::new("Cannot create OHOS Chromium V8 isolate"));
        }
        callbacks.engine.set(engine);
        *lifetime.lock().expect("OHOS V8 lifetime poisoned") = Some(engine as usize);
        let mut runtime = Self {
            callbacks,
            engine,
            lifetime,
            bootstrap,
            cache,
        };
        runtime.register("__operitHostSnapshotJsonObject", 3, None, "")?;
        Ok(runtime)
    }

    /// Runs one native operation and resumes Rust panics only after C++ scopes have exited.
    fn run<T>(
        &mut self,
        operation: impl FnOnce(*mut ffi::Engine) -> HostResult<T>,
    ) -> HostResult<T> {
        let _entry = self.callbacks.interrupt.enter();
        let result = operation(self.engine);
        if let Some(panic) = self.callbacks.interrupt.take_panic() {
            std::panic::resume_unwind(panic);
        }
        result
    }

    /// Retains cloned callbacks without borrowing the registry during user execution.
    fn register(
        &mut self,
        name: &str,
        kind: i32,
        binding: Option<Binding>,
        prefix: &str,
    ) -> HostResult<()> {
        let id = self.callbacks.bindings.borrow().len();
        self.run(|engine| unsafe {
            ffi::status(
                engine,
                ffi::ohjs_register(
                    engine,
                    name.as_ptr(),
                    name.len(),
                    id,
                    kind,
                    prefix.as_ptr(),
                    prefix.len(),
                ),
            )
        })?;
        if let Some(binding) = binding {
            self.callbacks.bindings.borrow_mut().push(binding);
        }
        Ok(())
    }
}

impl Drop for OhosJavaScriptRuntime {
    /// Retires interrupts before disposing the realm on its owning executor.
    fn drop(&mut self) {
        self.callbacks.interrupt.replace(Vec::new());
        *self.lifetime.lock().expect("OHOS V8 lifetime poisoned") = None;
        unsafe { ffi::ohjs_destroy(self.engine) }
    }
}

impl HostJavaScriptRuntime for OhosJavaScriptRuntime {
    /// Installs a resource reader returning metadata and a Uint8Array.
    fn registerHostJavaScriptBinaryFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptBinaryCallback,
    ) -> HostResult<()> {
        self.register(name, 2, Some(Binding::Binary(callback)), "")
    }

    /// Shares trusted bootstrap bytes while executing them in this realm only.
    fn evaluateHostJavaScriptBootstrap(&mut self, source: &'static str) -> HostResult<()> {
        let bootstrap = self.bootstrap.clone();
        self.run(|engine| unsafe {
            let strict = format!("\"use strict\";\n{source}");
            let bytes = bootstrap.bytecode(source, || ffi::compile(engine, &strict))?;
            ffi::evaluate(engine, "operit-bootstrap.js", &strict, 0, bytes).map(drop)
        })
    }

    /// Installs a realm-local module factory backed by the Host source cache.
    fn registerHostJavaScriptFunctionConstructor(
        &mut self,
        name: &str,
        parameters: &[&str],
    ) -> HostResult<()> {
        self.register(
            name,
            4,
            Some(Binding::Constructor(self.cache.clone())),
            &format!("(function({}){{\n", parameters.join(",")),
        )
    }

    /// Evaluates a named script and discards its result.
    fn evaluateHostJavaScriptVoid(&mut self, name: &str, source: &str) -> HostResult<()> {
        self.run(|engine| unsafe { ffi::evaluate(engine, name, source, 0, &[]).map(drop) })
    }

    /// Requires a string result without invoking user coercion hooks.
    fn evaluateHostJavaScriptString(&mut self, name: &str, source: &str) -> HostResult<String> {
        self.run(|engine| unsafe {
            match ffi::read(ffi::evaluate(engine, name, source, 1, &[])?.0)?.into_json()? {
                Json::String(value) => Ok(value),
                _ => Err(HostError::new("JavaScript result must be a string")),
            }
        })
    }

    /// Drains this realm's explicit Promise queue.
    fn executePendingHostJavaScriptJobs(&mut self) -> HostResult<()> {
        self.run(|engine| unsafe { ffi::status(engine, ffi::ohjs_jobs(engine)) })
    }

    /// Exposes cancellation events without transferring isolate ownership.
    fn interruptController(&self) -> Arc<dyn HostJavaScriptInterruptController> {
        self.callbacks.interrupt.clone()
    }

    /// Calls a lifecycle function with direct structured argument conversion.
    fn callHostJavaScriptFunction(&mut self, name: &str, arguments: &[Json]) -> HostResult<Json> {
        let mut input = ffi::Owned::new(4, 0.0, &[]);
        for value in arguments {
            input.add("", ffi::Owned::json(value)?);
        }
        self.run(|engine| unsafe {
            let mut output = std::ptr::null_mut();
            let status = ffi::ohjs_call(engine, name.as_ptr(), name.len(), input.0, &mut output);
            let output = ffi::Owned(output);
            ffi::status(engine, status)?;
            ffi::read(output.0)?.into_json()
        })
    }

    /// Installs an asynchronous structured Host binding.
    fn registerHostJavaScriptAsyncJsonFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptAsyncJsonCallback,
    ) -> HostResult<()> {
        self.register(name, 1, Some(Binding::Async(callback)), "")
    }

    /// Settles one owned Promise; retired ids are harmless.
    fn settleHostJavaScriptPromise(
        &mut self,
        id: u64,
        value: Json,
        reject: bool,
    ) -> HostResult<()> {
        let (value, reject) = match ffi::Owned::json(&value) {
            Ok(value) => (value, reject),
            Err(error) => (ffi::Owned::new(3, 0.0, error.to_string().as_bytes()), true),
        };
        self.run(|engine| unsafe {
            ffi::status(engine, ffi::ohjs_settle(engine, id, value.0, reject))
        })
    }

    /// Rejects pending calls belonging to the cancelled execution scope.
    fn cancelHostJavaScriptPromises(&mut self, scope: &str) -> HostResult<()> {
        self.run(|engine| unsafe {
            ffi::status(
                engine,
                ffi::ohjs_cancel(engine, scope.as_ptr(), scope.len()),
            )
        })
    }

    /// Installs a synchronous structured and transferred-binary Host binding.
    fn registerHostJavaScriptFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptCallback,
    ) -> HostResult<()> {
        self.register(name, 0, Some(Binding::Sync(callback)), "")
    }
}

/// Catches Rust unwinding at the ABI boundary and returns it to the owning operation.
unsafe extern "C" fn dispatch(
    owner: *mut std::ffi::c_void,
    id: usize,
    promise: u64,
    scope: *const u8,
    length: usize,
    arguments: *const ffi::Value,
    output: *mut *mut ffi::Value,
) -> i32 {
    let callbacks = &*owner.cast::<Callbacks>();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> HostResult<ffi::Owned> {
            let binding = callbacks.bindings.borrow()[id].clone();
            let mut values = Vec::with_capacity(ffi::ohjs_value_count(arguments));
            for index in 0..ffi::ohjs_value_count(arguments) {
                values.push(ffi::read(ffi::ohjs_value_at(arguments, index))?);
            }
            match binding {
                Binding::Sync(callback) => ffi::Owned::json(&callback(values)?),
                Binding::Async(callback) => {
                    let scope = String::from_utf8_lossy(ffi::bytes(scope, length)).into_owned();
                    callback(
                        promise,
                        scope,
                        values
                            .into_iter()
                            .map(HostJavaScriptValue::into_json)
                            .collect::<HostResult<_>>()?,
                    )?;
                    Ok(ffi::Owned::new(0, 0.0, &[]))
                }
                Binding::Binary(callback) => {
                    let (metadata, bytes) = callback(
                        values
                            .into_iter()
                            .map(HostJavaScriptValue::into_json)
                            .collect::<HostResult<_>>()?,
                    )?;
                    let mut result = ffi::Owned::new(5, 0.0, &[]);
                    result.add("metadata", ffi::Owned::json(&metadata)?);
                    result.add("bytes", ffi::Owned::new(6, 0.0, &bytes));
                    Ok(result)
                }
                Binding::Constructor(cache) => {
                    let source = values
                        .pop()
                        .ok_or_else(|| HostError::new("Missing module source"))?
                        .into_json()?;
                    let source = source
                        .as_str()
                        .ok_or_else(|| HostError::new("Module source must be a string"))?;
                    let bytes = cache
                        .getOrCompile(source, || ffi::compile(callbacks.engine.get(), source))?;
                    Ok(ffi::Owned::new(6, 0.0, &bytes))
                }
            }
        },
    ));
    match result {
        Ok(Ok(value)) => {
            *output = value.into_raw();
            1
        }
        Ok(Err(error)) => {
            *output = ffi::Owned::new(3, 0.0, error.to_string().as_bytes()).into_raw();
            0
        }
        Err(panic) => {
            callbacks.interrupt.capture_panic(panic);
            -1
        }
    }
}
