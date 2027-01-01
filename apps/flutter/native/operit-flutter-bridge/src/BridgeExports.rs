//! Runtime lifecycle and host exports, plus the browser MessagePack ABI.
//! Native Core calls and streams are owned exclusively by FfiTransport ABI v2.

use crate::BridgeCodec::*;
use crate::OperitFlutterBridge;
#[cfg(target_arch = "wasm32")]
use operit_link::{CoreEvent, CoreLinkError};
use std::any::Any;
use std::ffi::{c_char, CStr, CString};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(target_arch = "wasm32")]
use js_sys::Function;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    /// Reports the original Rust panic before the browser receives the terminal Wasm trap.
    #[wasm_bindgen(js_namespace = globalThis, js_name = __operitReportRuntimePanic)]
    fn report_browser_runtime_panic(message: &str);
}

/// Installs one panic reporter for the browser runtime and its developer console.
#[cfg(target_arch = "wasm32")]
fn install_browser_runtime_panic_hook() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            report_browser_runtime_panic(&info.to_string());
            console_error_panic_hook::hook(info);
        }));
    });
}

#[cfg(not(target_arch = "wasm32"))]
use crate::PlatformRuntimeAbi::RuntimeBootstrapStore::{
    readNativeRuntimeBootstrapConfig, writeNativeRuntimeBootstrapConfig,
};

/// Creates a reference-counted runtime using the platform storage roots.
#[no_mangle]
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub extern "C" fn operit_flutter_bridge_create() -> *mut OperitFlutterBridge {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(OperitFlutterBridge::new)) {
        Ok(Ok(bridge)) => Arc::into_raw(Arc::new(bridge)) as *mut OperitFlutterBridge,
        Ok(Err(error)) => {
            set_last_create_error(error);
            std::ptr::null_mut()
        }
        Err(payload) => {
            set_last_create_error(format!(
                "FATAL_CORE_PANIC: {}",
                panic_payload_message(payload.as_ref())
            ));
            std::ptr::null_mut()
        }
    }
}

/// Creates a C-hosted runtime; Android creation is owned by its JNI host entry point.
#[no_mangle]
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub unsafe extern "C" fn operit_flutter_bridge_create_with_storage_roots(
    runtime_root: *const c_char,
    workspace_root: *const c_char,
) -> *mut OperitFlutterBridge {
    if runtime_root.is_null() {
        set_last_create_error("runtime storage root pointer is null".to_string());
        return std::ptr::null_mut();
    }
    if workspace_root.is_null() {
        set_last_create_error("workspace storage root pointer is null".to_string());
        return std::ptr::null_mut();
    }
    let runtime_root = match CStr::from_ptr(runtime_root).to_str() {
        Ok(value) => PathBuf::from(value),
        Err(error) => {
            set_last_create_error(format!("runtime storage root is not valid UTF-8: {error}"));
            return std::ptr::null_mut();
        }
    };
    let workspace_root = match CStr::from_ptr(workspace_root).to_str() {
        Ok(value) => PathBuf::from(value),
        Err(error) => {
            set_last_create_error(format!(
                "workspace storage root is not valid UTF-8: {error}"
            ));
            return std::ptr::null_mut();
        }
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        OperitFlutterBridge::new_with_storage_roots(runtime_root, workspace_root)
    })) {
        Ok(Ok(bridge)) => Arc::into_raw(Arc::new(bridge)) as *mut OperitFlutterBridge,
        Ok(Err(error)) => {
            set_last_create_error(error);
            std::ptr::null_mut()
        }
        Err(payload) => {
            set_last_create_error(format!(
                "FATAL_CORE_PANIC: {}",
                panic_payload_message(payload.as_ref())
            ));
            std::ptr::null_mut()
        }
    }
}

#[cfg(any(target_os = "ios", target_env = "ohos"))]
type BridgeStartCompletion = unsafe extern "C" fn(
    context: *mut std::ffi::c_void,
    handle: *mut OperitFlutterBridge,
    error: *mut c_char,
);

/// Copies a C startup argument before the caller returns.
#[cfg(any(target_os = "ios", target_env = "ohos"))]
unsafe fn copy_startup_argument(value: *const c_char, label: &str) -> Result<String, String> {
    if value.is_null() {
        return Err(format!("{label} pointer is null"));
    }
    CStr::from_ptr(value)
        .to_str()
        .map(str::to_owned)
        .map_err(|error| format!("{label} is not valid UTF-8: {error}"))
}

/// Resolves a native startup completion on validation, admission, or initialization.
#[cfg(any(target_os = "ios", target_env = "ohos"))]
fn complete_embedded_start<F>(
    context: *mut std::ffi::c_void,
    complete: BridgeStartCompletion,
    prepared: Result<impl FnOnce() -> F + Send + 'static, String>,
) where
    F: std::future::Future<Output = Result<OperitFlutterBridge, String>> + 'static,
{
    let context = context as usize;
    let start = prepared.and_then(|task| {
        crate::PlatformRuntimeFactory::scheduleEmbeddedOperation("operit-flutter-start", move || async move {
            let result = embedded_lifecycle_result(async move { task().await }).await;
            let (handle, error) = match result {
                Ok(bridge) => (Arc::into_raw(Arc::new(bridge)).cast_mut(), std::ptr::null_mut()),
                Err(error) => (std::ptr::null_mut(), string_to_ptr(error)),
            };
            unsafe { complete(context as *mut _, handle, error) };
        })
    });
    if let Err(error) = start {
        unsafe { complete(context as *mut _, std::ptr::null_mut(), string_to_ptr(error)) };
    }
}

/// Converts a panic in an embedded lifecycle task to an owner-facing error.
#[cfg(any(target_os = "ios", target_env = "ohos"))]
async fn embedded_lifecycle_result<T>(
    task: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    use futures_util::FutureExt;
    std::panic::AssertUnwindSafe(task).catch_unwind().await.map_err(|payload| {
        format!("FATAL_CORE_PANIC: {}", panic_payload_message(payload.as_ref()))
    })?
}

/// Creates an iOS runtime and completes after its embedded Core is ready.
#[no_mangle]
#[cfg(target_os = "ios")]
pub unsafe extern "C" fn operit_flutter_bridge_create_with_storage_roots_async(
    runtime_root: *const c_char,
    workspace_root: *const c_char,
    context: *mut std::ffi::c_void,
    complete: BridgeStartCompletion,
) {
    let prepared = (|| {
        let runtime = PathBuf::from(copy_startup_argument(runtime_root, "Runtime storage root")?);
        let workspace = PathBuf::from(copy_startup_argument(workspace_root, "Workspace storage root")?);
        Ok(move || OperitFlutterBridge::new_with_storage_roots(runtime, workspace))
    })();
    complete_embedded_start(context, complete, prepared);
}

/// Creates an OpenHarmony runtime using its owner-provided roots and bundled resources.
#[no_mangle]
#[cfg(target_env = "ohos")]
pub unsafe extern "C" fn operit_flutter_bridge_create_ohos_with_bundle_async(
    runtime_root: *const c_char,
    workspace_root: *const c_char,
    system_language_code: *const c_char,
    device_model: *const c_char,
    bundle_name: *const c_char,
    files_dir: *const c_char,
    resource_manager: *mut std::ffi::c_void,
    context: *mut std::ffi::c_void,
    complete: BridgeStartCompletion,
) {
    let prepared = (|| {
        let resources = operit_host_ohos_native::OhosBundledResourceHost::new(resource_manager)
            .map_err(|error| error.to_string())?;
        let runtime = PathBuf::from(copy_startup_argument(runtime_root, "Runtime storage root")?);
        let workspace = PathBuf::from(copy_startup_argument(workspace_root, "Workspace storage root")?);
        let language = copy_startup_argument(system_language_code, "System language code")?;
        let model = copy_startup_argument(device_model, "Device model")?;
        let bundle = copy_startup_argument(bundle_name, "OpenHarmony bundle name")?;
        let files = PathBuf::from(copy_startup_argument(files_dir, "OpenHarmony files directory")?);
        if language.trim().is_empty() || model.trim().is_empty() || files.as_os_str().is_empty() {
            return Err("OpenHarmony startup requires a language code, device model and files directory".to_string());
        }
        Ok(move || async move {
            operit_host_api::HostManager::setDefaultBundledResourceHost(Arc::new(resources));
            OperitFlutterBridge::new_with_storage_roots(runtime, workspace, language, model, bundle, files).await
        })
    })();
    complete_embedded_start(context, complete, prepared);
}

#[no_mangle]
pub extern "C" fn operit_flutter_bridge_create_error() -> *mut c_char {
    string_to_ptr(
        last_create_error()
            .lock()
            .expect("create error lock must not be poisoned")
            .clone(),
    )
}

/// Reads the client bootstrap record before a native Runtime is created.
#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub unsafe extern "C" fn operit_flutter_bridge_runtime_bootstrap_read(
    default_runtime_root: *const c_char,
) -> *mut c_char {
    if default_runtime_root.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "value": null,
                "error": "default Runtime root pointer is null",
            })
            .to_string(),
        );
    }
    let default_runtime_root = match CStr::from_ptr(default_runtime_root).to_str() {
        Ok(value) => PathBuf::from(value),
        Err(error) => {
            return string_to_ptr(
                serde_json::json!({
                    "ok": false,
                    "value": null,
                    "error": format!("default Runtime root is not valid UTF-8: {error}"),
                })
                .to_string(),
            );
        }
    };
    string_to_ptr(readNativeRuntimeBootstrapConfig(default_runtime_root))
}

/// Writes the client bootstrap record before a native Runtime is created.
#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub unsafe extern "C" fn operit_flutter_bridge_runtime_bootstrap_write(
    default_runtime_root: *const c_char,
    content: *const c_char,
) -> *mut c_char {
    if default_runtime_root.is_null() || content.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "error": "runtime bootstrap write pointers must not be null",
            })
            .to_string(),
        );
    }
    let default_runtime_root = match CStr::from_ptr(default_runtime_root).to_str() {
        Ok(value) => PathBuf::from(value),
        Err(error) => {
            return string_to_ptr(
                serde_json::json!({
                    "ok": false,
                    "error": format!("default Runtime root is not valid UTF-8: {error}"),
                })
                .to_string(),
            );
        }
    };
    let content = match CStr::from_ptr(content).to_str() {
        Ok(value) => value,
        Err(error) => {
            return string_to_ptr(
                serde_json::json!({
                    "ok": false,
                    "error": format!("runtime bootstrap config is not valid UTF-8: {error}"),
                })
                .to_string(),
            );
        }
    };
    string_to_ptr(writeNativeRuntimeBootstrapConfig(
        default_runtime_root,
        content,
    ))
}

/// Releases one host reference without invalidating retained FFI connections.
#[no_mangle]
pub unsafe extern "C" fn operit_flutter_bridge_destroy(handle: *mut OperitFlutterBridge) {
    if !handle.is_null() {
        drop(Arc::from_raw(handle));
    }
}

/// Converts a Rust panic payload into the stable text carried by crash reports.
pub(crate) fn panic_payload_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "non-string panic payload".to_string()
}

#[cfg(target_arch = "wasm32")]
/// Decodes and dispatches one compact wasm CoreProxy call.
async fn bridge_native_call_async(handle: &OperitFlutterBridge, request_bytes: &[u8]) -> Vec<u8> {
    let request = match decode_native_request::<operit_link::CoreCallRequest>(request_bytes) {
        Ok(request) => request,
        Err(error) => return native_result_vec(Err::<operit_link::CoreValue, _>(error)),
    };
    native_result_vec(handle.call(request).await.result)
}

/// Decodes and opens one compact wasm CoreProxy push stream.
#[cfg(target_arch = "wasm32")]
async fn bridge_push_open_async(handle: &OperitFlutterBridge, request_bytes: &[u8]) -> Vec<u8> {
    let request = match decode_native_request::<operit_link::CorePushRequest>(request_bytes) {
        Ok(request) => request,
        Err(error) => return native_result_vec(Err::<String, _>(error)),
    };
    native_result_vec(handle.pushOpen(request).await)
}

/// Decodes and dispatches one compact wasm CoreProxy push item.
#[cfg(target_arch = "wasm32")]
async fn bridge_push_item_async(handle: &OperitFlutterBridge, item_bytes: &[u8]) -> Vec<u8> {
    let item = match decode_native_request::<operit_link::CorePushItem>(item_bytes) {
        Ok(item) => item,
        Err(error) => return native_result_vec(Err::<(), _>(error)),
    };
    native_result_vec(handle.pushItem(item).await)
}

#[cfg(target_arch = "wasm32")]
/// Decodes and opens one compact wasm CoreProxy watch stream.
async fn bridge_watch_stream_wasm(
    handle: &OperitFlutterBridge,
    request_bytes: &[u8],
    onEvent: Function,
) -> Vec<u8> {
    let (subscription_id, request) = match decode_native_watch_stream_request(request_bytes) {
        Ok(request) => request,
        Err(error) => return native_result_vec(Err::<String, _>(error)),
    };
    native_result_vec(handle.watchStream(subscription_id, request, onEvent).await)
}

/// Decodes and reads one compact wasm CoreProxy watch snapshot.
#[cfg(target_arch = "wasm32")]
async fn bridge_watch_snapshot_async(
    handle: &OperitFlutterBridge,
    request_bytes: &[u8],
) -> Vec<u8> {
    let request = match decode_native_request::<operit_link::CoreWatchRequest>(request_bytes) {
        Ok(request) => request,
        Err(error) => return native_result_vec(Err::<CoreEvent, _>(error)),
    };
    native_result_vec(
        handle
            .watchSnapshot(request)
            .await
            .map(operit_link::CoreLinkWatchResponse::Snapshot),
    )
}

#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub unsafe extern "C" fn operit_flutter_bridge_emit_runtime_event(
    handle: *mut OperitFlutterBridge,
    event_json: *const c_char,
) -> *mut c_char {
    if handle.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "error": "runtime bridge is not initialized",
            })
            .to_string(),
        );
    }
    if event_json.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "error": "runtime event pointer is null",
            })
            .to_string(),
        );
    }
    let eventJson = match CStr::from_ptr(event_json).to_str() {
        Ok(value) => value,
        Err(error) => {
            return string_to_ptr(
                serde_json::json!({
                    "ok": false,
                    "error": format!("runtime event is not valid UTF-8: {error}"),
                })
                .to_string(),
            );
        }
    };
    #[cfg(target_os = "ios")]
    operit_host_ios_native::IosSystemOperationHost::observeBatteryEventJson(eventJson);
    string_to_ptr((*handle).emitRuntimeEvent(eventJson))
}

/// Admits the selected identity without replacing the frontend's native handle.
#[no_mangle]
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub unsafe extern "C" fn operit_flutter_bridge_switch_identity(
    handle: *mut OperitFlutterBridge,
    runtime_root: *const c_char,
    workspace_root: *const c_char,
) -> *mut c_char {
    if handle.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "error": "runtime bridge is not initialized",
            })
            .to_string(),
        );
    }
    let runtime_root = if runtime_root.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "error": "runtime storage root pointer is null",
            })
            .to_string(),
        );
    } else {
        match CStr::from_ptr(runtime_root).to_str() {
            Ok(value) => std::path::PathBuf::from(value),
            Err(error) => {
                return string_to_ptr(
                    serde_json::json!({
                        "ok": false,
                        "error": format!("runtime storage root is not valid UTF-8: {error}"),
                    })
                    .to_string(),
                );
            }
        }
    };
    if workspace_root.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "error": "workspace storage root pointer is null",
            })
            .to_string(),
        );
    }
    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let workspace = CStr::from_ptr(workspace_root).to_str().map_err(|error| error.to_string())?;
        crate::PlatformRuntimeFactory::switch_identity(&*handle, &runtime_root, std::path::Path::new(workspace))
    })) {
        Ok(Ok(identity_id)) => serde_json::json!({
            "ok": true,
            "identityId": identity_id,
        }),
        Ok(Err(error)) => serde_json::json!({
            "ok": false,
            "error": error,
        }),
        Err(payload) => serde_json::json!({
            "ok": false,
            "error": format!("FATAL_CORE_PANIC: {}", panic_payload_message(payload.as_ref())),
        }),
    };
    string_to_ptr(result.to_string())
}

/// Completes an iOS or OpenHarmony identity change after the new Core is ready.
#[no_mangle]
#[cfg(any(target_os = "ios", target_env = "ohos"))]
pub unsafe extern "C" fn operit_flutter_bridge_switch_identity_async(
    handle: *mut OperitFlutterBridge,
    runtime_root: *const c_char,
    workspace_root: *const c_char,
    context: *mut std::ffi::c_void,
    complete: unsafe extern "C" fn(*mut std::ffi::c_void, *mut c_char),
) {
    let context = context as usize;
    let report = move |result: Result<String, String>| {
        let response = match result {
            Ok(identity_id) => serde_json::json!({"ok": true, "identityId": identity_id}),
            Err(error) => serde_json::json!({"ok": false, "error": error}),
        };
        unsafe { complete(context as *mut _, string_to_ptr(response.to_string())) };
    };
    let scheduled = (|| {
        if handle.is_null() {
            return Err("runtime bridge is not initialized".to_string());
        }
        let runtime = PathBuf::from(copy_startup_argument(runtime_root, "Runtime storage root")?);
        let workspace = PathBuf::from(copy_startup_argument(workspace_root, "Workspace storage root")?);
        Arc::increment_strong_count(handle);
        let bridge = Arc::from_raw(handle);
        crate::PlatformRuntimeFactory::scheduleEmbeddedOperation("operit-flutter-switch-identity", move || async move {
            let result = embedded_lifecycle_result(crate::PlatformRuntimeFactory::switch_embedded_identity(
                &bridge, &runtime, &workspace,
            )).await;
            report(result);
        })
    })();
    if let Err(error) = scheduled {
        report(Err(error));
    }
}

/// Asks the attached desktop identity gateway to shut down. Plain frontend
/// exits never stop the gateway; this export backs the explicit full-stop
/// exit (the app tray's stop-core action).
#[no_mangle]
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub unsafe extern "C" fn operit_flutter_bridge_gateway_stop(
    handle: *mut OperitFlutterBridge,
) -> *mut c_char {
    if handle.is_null() {
        return string_to_ptr(
            serde_json::json!({
                "ok": false,
                "error": "runtime bridge is not initialized",
            })
            .to_string(),
        );
    }
    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::PlatformRuntimeFactory::stop_gateway(&*handle)
    })) {
        Ok(Ok(())) => serde_json::json!({ "ok": true }),
        Ok(Err(error)) => serde_json::json!({
            "ok": false,
            "error": error,
        }),
        Err(payload) => serde_json::json!({
            "ok": false,
            "error": format!("FATAL_CORE_PANIC: {}", panic_payload_message(payload.as_ref())),
        }),
    };
    string_to_ptr(result.to_string())
}

#[no_mangle]
pub unsafe extern "C" fn operit_flutter_bridge_free_string(value: *mut c_char) {
    if !value.is_null() {
        drop(CString::from_raw(value));
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub struct OperitFlutterBridgeWasm {
    inner: OperitFlutterBridge,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl OperitFlutterBridgeWasm {
    /// Creates the browser bridge after its embedded Core has initialized.
    pub async fn create() -> Result<OperitFlutterBridgeWasm, JsValue> {
        install_browser_runtime_panic_hook();
        OperitFlutterBridge::new()
            .await
            .map(|inner| OperitFlutterBridgeWasm { inner })
            .map_err(|error| JsValue::from_str(&error))
    }

    /// Delivers owner events through the same application ingress as native hosts.
    #[allow(non_snake_case)]
    pub async fn emitRuntimeEvent(&self, eventJson: &str) -> String {
        self.inner.emitRuntimeEvent(eventJson).await
    }

    pub async fn call(&self, request: &[u8]) -> Vec<u8> {
        bridge_native_call_async(&self.inner, request).await
    }

    /// Opens one wasm Link push stream.
    #[allow(non_snake_case)]
    pub async fn pushOpen(&self, request: &[u8]) -> Vec<u8> {
        bridge_push_open_async(&self.inner, request).await
    }

    /// Dispatches one wasm Link push item.
    #[allow(non_snake_case)]
    pub async fn pushItem(&self, item: &[u8]) -> Vec<u8> {
        bridge_push_item_async(&self.inner, item).await
    }

    /// Closes one wasm Link push stream.
    #[allow(non_snake_case)]
    pub async fn pushClose(&self, pushId: &str) -> Vec<u8> {
        native_result_vec(self.inner.pushClose(pushId).await)
    }

    /// Reads one wasm Link watch snapshot.
    #[allow(non_snake_case)]
    pub async fn watchSnapshot(&self, request: &[u8]) -> Vec<u8> {
        bridge_watch_snapshot_async(&self.inner, request).await
    }

    /// Opens one wasm Link watch stream.
    #[allow(non_snake_case)]
    pub async fn watchStream(&self, request: &[u8], onEvent: Function) -> Vec<u8> {
        bridge_watch_stream_wasm(&self.inner, request, onEvent).await
    }

    #[allow(non_snake_case)]
    pub fn closeWatchStream(&self, subscriptionId: &str) -> Vec<u8> {
        native_result_vec(self.inner.closeWatchStream(subscriptionId))
    }
}

fn string_to_ptr(value: impl Into<String>) -> *mut c_char {
    let sanitized = value.into().replace('\0', "");
    CString::new(sanitized)
        .expect("sanitized bridge string must not contain nul")
        .into_raw()
}

/// Returns the most recent explicit creation failure reported by the ABI boundary.
pub(crate) fn last_create_error() -> &'static Mutex<String> {
    static LAST_CREATE_ERROR: OnceLock<Mutex<String>> = OnceLock::new();
    LAST_CREATE_ERROR.get_or_init(|| Mutex::new(String::new()))
}

/// Records a creation failure without attempting another startup configuration.
pub(crate) fn set_last_create_error(value: String) {
    *last_create_error()
        .lock()
        .expect("Create error lock must not be poisoned") = value;
}

/// Runs offline data rescue without allocating or starting an OperitFlutterBridge.
#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub unsafe extern "C" fn operit_flutter_bridge_data_rescue(
    default_runtime_root: *const c_char,
    request: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if default_runtime_root.is_null() || request.is_null() {
            return serde_json::json!({"ok": false, "error": "Data rescue arguments must not be null"}).to_string();
        }
        let root = match CStr::from_ptr(default_runtime_root).to_str() {
            Ok(value) => PathBuf::from(value),
            Err(error) => return serde_json::json!({"ok": false, "error": error.to_string()}).to_string(),
        };
        let request = match CStr::from_ptr(request).to_str() {
            Ok(value) => value,
            Err(error) => return serde_json::json!({"ok": false, "error": error.to_string()}).to_string(),
        };
        crate::PlatformRuntimeAbi::NativeDataRescue::execute(root, request)
    }));
    let encoded = match result {
        Ok(value) => value,
        Err(payload) => serde_json::json!({"ok": false, "error": format!("Data rescue panic: {}", panic_payload_message(payload.as_ref()))}).to_string(),
    };
    CString::new(encoded).expect("JSON must not contain raw NUL").into_raw()
}

/// Exposes the independent browser storage engine without creating a Core tree.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(js_name = operitDataRescue)]
pub fn operit_data_rescue(request: &str) -> String {
    operit_host_web::executeDataRescue(request)
}
