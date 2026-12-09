//! Private C ABI for the OHOS-owned Chromium V8 engine.
use operit_host_api::{HostError, HostJavaScriptValue, HostResult};
use serde_json::Value as Json;
use std::ffi::c_void;

pub type Engine = c_void;
pub type Value = c_void;
pub type Dispatch = unsafe extern "C" fn(
    *mut c_void,
    usize,
    u64,
    *const u8,
    usize,
    *const Value,
    *mut *mut Value,
) -> i32;

extern "C" {
    pub fn ohjs_create(owner: *mut c_void, dispatch: Dispatch) -> *mut Engine;
    pub fn ohjs_destroy(engine: *mut Engine);
    pub fn ohjs_terminate(engine: *mut Engine);
    pub fn ohjs_resume(engine: *mut Engine);
    pub fn ohjs_error(engine: *mut Engine, length: *mut usize) -> *const u8;
    pub fn ohjs_register(
        engine: *mut Engine,
        name: *const u8,
        length: usize,
        id: usize,
        kind: i32,
        prefix: *const u8,
        prefix_length: usize,
    ) -> i32;
    pub fn ohjs_evaluate(
        engine: *mut Engine,
        name: *const u8,
        name_length: usize,
        source: *const u8,
        length: usize,
        mode: i32,
        cache: *const u8,
        cache_length: usize,
        output: *mut *mut Value,
    ) -> i32;
    pub fn ohjs_call(
        engine: *mut Engine,
        name: *const u8,
        length: usize,
        arguments: *const Value,
        output: *mut *mut Value,
    ) -> i32;
    pub fn ohjs_jobs(engine: *mut Engine) -> i32;
    pub fn ohjs_settle(engine: *mut Engine, id: u64, value: *const Value, reject: bool) -> i32;
    pub fn ohjs_cancel(engine: *mut Engine, scope: *const u8, length: usize) -> i32;
    fn ohjs_value_new(kind: i32, number: f64, data: *const u8, length: usize) -> *mut Value;
    fn ohjs_value_add(parent: *mut Value, key: *const u8, length: usize, child: *mut Value);
    fn ohjs_value_drop(value: *mut Value);
    fn ohjs_value_kind(value: *const Value) -> i32;
    fn ohjs_value_number(value: *const Value) -> f64;
    fn ohjs_value_data(value: *const Value, length: *mut usize) -> *const u8;
    pub fn ohjs_value_count(value: *const Value) -> usize;
    pub fn ohjs_value_at(value: *const Value, index: usize) -> *const Value;
    fn ohjs_value_key(value: *const Value, index: usize, length: *mut usize) -> *const u8;
}

/// Releases native trees on every Rust success, error, and unwind path.
pub struct Owned(pub *mut Value);

impl Drop for Owned {
    /// Releases the tree allocated by this exact bridge.
    fn drop(&mut self) {
        unsafe { ohjs_value_drop(self.0) }
    }
}

impl Owned {
    /// Allocates a leaf or an empty container without JSON text transport.
    pub fn new(kind: i32, number: f64, data: &[u8]) -> Self {
        Self(unsafe { ohjs_value_new(kind, number, data.as_ptr(), data.len()) })
    }

    /// Transfers a child to its native parent exactly once.
    pub fn add(&mut self, key: &str, child: Self) {
        unsafe { ohjs_value_add(self.0, key.as_ptr(), key.len(), child.into_raw()) }
    }

    /// Transfers ownership to the bridge callback recipient.
    pub fn into_raw(self) -> *mut Value {
        let pointer = self.0;
        std::mem::forget(self);
        pointer
    }

    /// Copies structured Host data directly into a native tree.
    pub fn json(value: &Json) -> HostResult<Self> {
        Self::json_tree(value, &mut 0, 0)
    }

    /// Enforces output limits before recursively allocating or crossing the C ABI.
    fn json_tree(value: &Json, nodes: &mut usize, depth: usize) -> HostResult<Self> {
        *nodes += 1;
        if *nodes > 1_000_000 || depth > 128 {
            return Err(HostError::new(
                "Tool request exceeds structured depth/node limit",
            ));
        }
        Ok(match value {
            Json::Null => Self::new(0, 0.0, &[]),
            Json::Bool(value) => Self::new(1, u8::from(*value).into(), &[]),
            Json::Number(value) => Self::new(2, value.as_f64().expect("finite JSON number"), &[]),
            Json::String(value) => Self::new(3, 0.0, value.as_bytes()),
            Json::Array(values) => {
                let mut tree = Self::new(4, 0.0, &[]);
                for value in values {
                    tree.add("", Self::json_tree(value, nodes, depth + 1)?);
                }
                tree
            }
            Json::Object(values) => {
                let mut tree = Self::new(5, 0.0, &[]);
                for (key, value) in values {
                    tree.add(key, Self::json_tree(value, nodes, depth + 1)?);
                }
                tree
            }
        })
    }
}

/// Borrows an explicit range supplied by the bridge under its owner's lifetime.
pub unsafe fn bytes<'a>(pointer: *const u8, length: usize) -> &'a [u8] {
    if length == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(pointer, length)
    }
}

/// Copies one scalar payload while the native tree remains alive.
unsafe fn payload(value: *const Value) -> Vec<u8> {
    let mut length = 0;
    let pointer = ohjs_value_data(value, &mut length);
    bytes(pointer, length).to_vec()
}

/// Converts structured nodes while allowing transferred binary only at the argument root.
pub unsafe fn read(value: *const Value) -> HostResult<HostJavaScriptValue> {
    let json = match ohjs_value_kind(value) {
        0 | 7 => Json::Null,
        1 => Json::Bool(ohjs_value_number(value) != 0.0),
        2 => {
            let spelling = payload(value);
            Json::Number(if spelling.is_empty() {
                serde_json::Number::from_f64(ohjs_value_number(value))
                    .ok_or_else(|| HostError::new("Host data contains a non-finite number"))?
            } else {
                String::from_utf8_lossy(&spelling)
                    .parse::<serde_json::Number>()
                    .map_err(|error| HostError::new(error.to_string()))?
            })
        }
        3 => Json::String(String::from_utf8_lossy(&payload(value)).into_owned()),
        4 => {
            let mut array = Vec::with_capacity(ohjs_value_count(value));
            for index in 0..ohjs_value_count(value) {
                array.push(read(ohjs_value_at(value, index))?.into_json()?);
            }
            Json::Array(array)
        }
        5 => {
            let mut object = serde_json::Map::new();
            for index in 0..ohjs_value_count(value) {
                let mut length = 0;
                let pointer = ohjs_value_key(value, index, &mut length);
                let key = String::from_utf8_lossy(bytes(pointer, length)).into_owned();
                object.insert(key, read(ohjs_value_at(value, index))?.into_json()?);
            }
            Json::Object(object)
        }
        6 => return Ok(HostJavaScriptValue::Buffer(payload(value).into())),
        _ => return Err(HostError::new("Invalid OHOS JavaScript ABI value")),
    };
    Ok(HostJavaScriptValue::Json(json))
}

/// Preserves the engine's exact error before another ABI operation can replace it.
pub unsafe fn status(engine: *mut Engine, status: i32) -> HostResult<()> {
    if status != 0 {
        return Ok(());
    }
    let mut length = 0;
    let pointer = ohjs_error(engine, &mut length);
    Err(HostError::new(
        String::from_utf8_lossy(bytes(pointer, length)).into_owned(),
    ))
}

/// Compiles or evaluates named code and owns its resulting native tree.
pub unsafe fn evaluate(
    engine: *mut Engine,
    name: &str,
    source: &str,
    mode: i32,
    cache: &[u8],
) -> HostResult<Owned> {
    let mut output = std::ptr::null_mut();
    let result = ohjs_evaluate(
        engine,
        name.as_ptr(),
        name.len(),
        source.as_ptr(),
        source.len(),
        mode,
        cache.as_ptr(),
        cache.len(),
        &mut output,
    );
    let owned = Owned(output);
    status(engine, result)?;
    Ok(owned)
}

/// Requires the binary code cache generated by this exact engine build.
pub unsafe fn compile(engine: *mut Engine, source: &str) -> HostResult<Vec<u8>> {
    let value = evaluate(engine, "operit-host-cache.js", source, 2, &[])?;
    Ok(payload(value.0))
}
