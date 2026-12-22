//! QuickJS for Linux ARM hard-float builds without a rusty_v8 distribution.
use crate::JavaScriptInterrupt;
use operit_host_api::{
    HostError, HostJavaScriptAsyncJsonCallback, HostJavaScriptBinaryCallback,
    HostJavaScriptBootstrap, HostJavaScriptCallback, HostJavaScriptCodeCache,
    HostJavaScriptInterruptController, HostJavaScriptRuntime, HostJavaScriptValue, HostResult,
};
use rquickjs::{
    context::EvalOptions,
    function::{Args, Rest},
    object::Property,
    Array, CatchResultExt, Context, Ctx, Exception, Function, IntoJs, Object, Persistent, Result,
    Runtime, TypedArray, Value,
};
use serde_json::Value as Json;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub(super) const MAX_PENDING_PROMISES: usize = 4096;
pub(super) struct Pending {
    scope: String,
    resolve: Persistent<Function<'static>>,
    reject: Persistent<Function<'static>>,
}

pub(super) struct NativeHostJavaScriptRuntime {
    // Persistent handles must be released before the context. Callbacks capture only Weak.
    pub(super) promises: Rc<RefCell<BTreeMap<u64, Pending>>>,
    next: Rc<Cell<u64>>,
    context: Context,
    runtime: Runtime,
    bootstrap: Arc<HostJavaScriptBootstrap>,
    interrupt: Arc<JavaScriptInterrupt>,
    stopped: Arc<AtomicBool>,
}

fn error(e: impl std::fmt::Display) -> HostError {
    HostError::new(e.to_string())
}

impl NativeHostJavaScriptRuntime {
    pub(super) fn new(
        bootstrap: Arc<HostJavaScriptBootstrap>,
        _: Arc<HostJavaScriptCodeCache>,
    ) -> HostResult<Self> {
        let runtime = Runtime::new().map_err(error)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let (stop, resume, poll) = (stopped.clone(), stopped.clone(), stopped.clone());
        let interrupt = JavaScriptInterrupt::new(
            Arc::new(move || stop.store(true, Ordering::Release)),
            Arc::new(move || resume.store(false, Ordering::Release)),
            Arc::default(),
        )?;
        runtime.set_interrupt_handler(Some(Box::new(move || poll.load(Ordering::Acquire))));
        let context = Context::full(&runtime).map_err(error)?;
        Ok(Self {
            runtime,
            context,
            bootstrap,
            stopped,
            interrupt,
            promises: Default::default(),
            next: Default::default(),
        })
    }

    fn run<T>(&self, f: impl for<'js> FnOnce(Ctx<'js>) -> Result<T>) -> HostResult<T> {
        let _guard = self.interrupt.enter();
        let result = self
            .context
            .with(|ctx| f(ctx.clone()).catch(&ctx).map_err(error));
        if self.stopped.load(Ordering::Acquire) {
            return Err(HostError::new("JavaScript execution was interrupted"));
        }
        result
    }
}

// Bound both directions, including cycles, sparse arrays and reentrant getters.
struct Budget(usize);
impl Budget {
    fn check(&mut self, ctx: &Ctx, depth: usize) -> Result<()> {
        self.0 += 1;
        if depth > 128 || self.0 > 1_000_000 {
            return Err(Exception::throw_range(
                ctx,
                "Structured value exceeds conversion limit",
            ));
        }
        Ok(())
    }
    fn read(&mut self, v: Value, depth: usize) -> Result<Json> {
        self.check(v.ctx(), depth)?;
        if v.is_null() {
            return Ok(Json::Null);
        }
        if let Some(x) = v.as_bool() {
            return Ok(x.into());
        }
        if let Some(x) = v.as_int() {
            return Ok(x.into());
        }
        if let Some(x) = v.as_number() {
            return Ok(x.into());
        }
        if let Some(x) = v.as_string() {
            return Ok(x.to_string()?.into());
        }
        if v.is_function() || v.is_symbol() || v.is_undefined() {
            if depth > 0 {
                return Ok(Json::Null);
            }
            return Err(Exception::throw_type(
                v.ctx(),
                "Expected a JSON-compatible value",
            ));
        }
        if let Some(a) = v.as_array() {
            let len = a.len();
            if len > 1_000_000 - self.0 {
                return Err(Exception::throw_range(
                    v.ctx(),
                    "Array exceeds conversion limit",
                ));
            }
            return (0..len)
                .map(|i| self.read(a.get(i)?, depth + 1))
                .collect::<Result<Vec<_>>>()
                .map(Json::Array);
        }
        let o = v
            .as_object()
            .ok_or_else(|| Exception::throw_type(v.ctx(), "Expected structured data"))?;
        let mut out = serde_json::Map::new();
        for pair in o.props::<String, Value>() {
            let (k, x) = pair?;
            if !(x.is_undefined() || x.is_function() || x.is_symbol()) {
                out.insert(k, self.read(x, depth + 1)?);
            }
        }
        Ok(Json::Object(out))
    }
    fn write<'js>(&mut self, c: &Ctx<'js>, v: &Json, depth: usize) -> Result<Value<'js>> {
        self.check(c, depth)?;
        match v {
            Json::Null => Ok(Value::new_null(c.clone())),
            Json::Bool(x) => x.into_js(c),
            Json::Number(x) => x.as_f64().into_js(c),
            Json::String(x) => x.as_str().into_js(c),
            Json::Array(xs) => {
                let a = Array::new(c.clone())?;
                for (i, x) in xs.iter().enumerate() {
                    a.set(i, self.write(c, x, depth + 1)?)?;
                }
                Ok(a.into_value())
            }
            Json::Object(xs) => {
                let o = Object::new(c.clone())?;
                for (k, x) in xs {
                    o.prop(
                        k.as_str(),
                        Property::from(self.write(c, x, depth + 1)?)
                            .writable()
                            .configurable()
                            .enumerable(),
                    )?;
                }
                Ok(o.into_value())
            }
        }
    }
}

fn arguments(args: Rest<Value>) -> Result<Vec<Json>> {
    let mut budget = Budget(0);
    args.0.into_iter().map(|v| budget.read(v, 0)).collect()
}
fn options(name: &str) -> EvalOptions {
    let mut opts = EvalOptions::default();
    opts.filename = Some(name.into());
    opts
}

impl HostJavaScriptRuntime for NativeHostJavaScriptRuntime {
    fn interruptController(&self) -> Arc<dyn HostJavaScriptInterruptController> {
        self.interrupt.clone()
    }
    fn evaluateHostJavaScriptBootstrap(&mut self, source: &'static str) -> HostResult<()> {
        // Keep the shared source identity check, but never load portable/untrusted bytecode.
        self.bootstrap.bytecode(source, || Ok(Vec::new()))?;
        self.evaluateHostJavaScriptVoid("bootstrap.js", source)
    }
    fn evaluateHostJavaScriptVoid(&mut self, name: &str, script: &str) -> HostResult<()> {
        self.run(|c| c.eval_with_options(script, options(name)))
    }
    fn evaluateHostJavaScriptString(&mut self, name: &str, script: &str) -> HostResult<String> {
        self.run(|c| c.eval_with_options(script, options(name)))
    }
    fn registerHostJavaScriptFunctionConstructor(
        &mut self,
        name: &str,
        parameters: &[&str],
    ) -> HostResult<()> {
        self.run(|c| {
            let bind: Function = c.eval(
                r#"(params => {
                    // QuickJS gives Function bodies an extra lexical 'anonymous' binding.
                    // An indirect eval creates an anonymous function in the global realm.
                    const evaluate = eval, define = Object.defineProperty;
                    const prefix = "(function(" + params.join(",") + "){\n";
                    return body => define(evaluate(prefix + body + "\n})"), "name",
                        {value:"anonymous", configurable:true});
                })"#,
            )?;
            let factory: Function = bind.call((parameters.to_vec(),))?;
            c.globals().set(name, factory)
        })
    }
    fn executePendingHostJavaScriptJobs(&mut self) -> HostResult<()> {
        let _guard = self.interrupt.enter();
        while self.runtime.execute_pending_job().map_err(error)? {
            if self.stopped.load(Ordering::Acquire) {
                return Err(HostError::new("JavaScript execution was interrupted"));
            }
        }
        Ok(())
    }
    fn callHostJavaScriptFunction(&mut self, name: &str, args: &[Json]) -> HostResult<Json> {
        self.run(|c| {
            let f: Function = c.globals().get(name)?;
            let mut input = Args::new(c.clone(), args.len());
            let mut budget = Budget(0);
            for x in args {
                input.push_arg(budget.write(&c, x, 0)?)?
            }
            let v: Value = f.call_arg(input)?;
            if v.is_undefined() {
                Ok(Json::Null)
            } else {
                Budget(0).read(v, 0)
            }
        })
    }
    fn registerHostJavaScriptFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptCallback,
    ) -> HostResult<()> {
        self.run(|ctx| {
            let f = binding(ctx.clone(), move |c: Ctx, args: Rest<Value>| {
                let mut budget = Budget(0);
                let args = args
                    .0
                    .into_iter()
                    .map(|v| {
                        if let Some(a) = v.as_object().and_then(|o| o.as_typed_array::<u8>()) {
                            let data = a
                                .as_bytes()
                                .ok_or_else(|| Exception::throw_type(&c, "Detached buffer"))?;
                            return Ok(HostJavaScriptValue::Buffer(bytes::Bytes::copy_from_slice(
                                data,
                            )));
                        }
                        budget.read(v, 0).map(HostJavaScriptValue::Json)
                    })
                    .collect::<Result<_>>()?;
                let result =
                    callback(args).map_err(|e| Exception::throw_message(&c, &e.message))?;
                Budget(0).write(&c, &result, 0)
            })?;
            ctx.globals().set(name, f)
        })
    }
    fn registerHostJavaScriptBinaryFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptBinaryCallback,
    ) -> HostResult<()> {
        self.run(|ctx| {
            let f = binding(ctx.clone(), move |c: Ctx, args: Rest<Value>| {
                let (meta, bytes) = callback(arguments(args)?)
                    .map_err(|e| Exception::throw_message(&c, &e.message))?;
                let o = Object::new(c.clone())?;
                o.set("metadata", Budget(0).write(&c, &meta, 0)?)?;
                o.set("bytes", TypedArray::<u8>::new(c, bytes)?)?;
                Ok::<_, rquickjs::Error>(o)
            })?;
            ctx.globals().set(name, f)
        })
    }
    fn registerHostJavaScriptAsyncJsonFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptAsyncJsonCallback,
    ) -> HostResult<()> {
        let weak = Rc::downgrade(&self.promises);
        let next = self.next.clone();
        self.run(|ctx| {
            let f = async_binding(
                ctx.clone(),
                move |c: Ctx, scope: String, args: Rest<Value>| {
                    let values = arguments(args)?;
                    let pending = weak
                        .upgrade()
                        .ok_or_else(|| Exception::throw_message(&c, "Runtime closed"))?;
                    if pending.borrow().len() >= MAX_PENDING_PROMISES {
                        return Err(Exception::throw_range(
                            &c,
                            "Too many pending structured tool calls",
                        ));
                    }
                    let id = next
                        .get()
                        .checked_add(1)
                        .ok_or_else(|| Exception::throw_range(&c, "Request id exhausted"))?;
                    next.set(id);
                    let (promise, resolve, reject) = c.promise()?;
                    match callback(id, scope.clone(), values) {
                        Err(e) => reject.call::<_, ()>((e.message,))?,
                        Ok(()) => {
                            pending.borrow_mut().insert(
                                id,
                                Pending {
                                    scope,
                                    resolve: Persistent::save(&c, resolve),
                                    reject: Persistent::save(&c, reject),
                                },
                            );
                        }
                    }
                    Ok(promise)
                },
            )?;
            ctx.globals().set(name, f)
        })
    }
    fn settleHostJavaScriptPromise(
        &mut self,
        id: u64,
        value: Json,
        reject: bool,
    ) -> HostResult<()> {
        let Some(p) = self.promises.borrow_mut().remove(&id) else {
            return Ok(());
        };
        self.run(|c| match Budget(0).write(&c, &value, 0).catch(&c) {
            Ok(v) => if reject { p.reject } else { p.resolve }
                .restore(&c)?
                .call((v,)),
            Err(e) => p.reject.restore(&c)?.call((e.to_string(),)),
        })
    }
    fn cancelHostJavaScriptPromises(&mut self, scope: &str) -> HostResult<()> {
        let ids = self
            .promises
            .borrow()
            .iter()
            .filter_map(|(&id, p)| (p.scope == scope).then_some(id))
            .collect::<Vec<_>>();
        for id in ids {
            self.settleHostJavaScriptPromise(
                id,
                "JavaScript execution was cancelled".into(),
                true,
            )?;
        }
        Ok(())
    }
}
fn binding<'js, T: IntoJs<'js> + 'js>(
    ctx: Ctx<'js>,
    f: impl Fn(Ctx<'js>, Rest<Value<'js>>) -> Result<T> + 'js,
) -> Result<Function<'js>> {
    Function::new(ctx, f)
}
fn async_binding<'js>(
    ctx: Ctx<'js>,
    f: impl Fn(Ctx<'js>, String, Rest<Value<'js>>) -> Result<rquickjs::Promise<'js>> + 'js,
) -> Result<Function<'js>> {
    Function::new(ctx, f)
}
