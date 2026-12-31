use crate::BridgeExports::*;
use crate::BridgeExports::panic_payload_message;
use crate::OperitFlutterBridge;
use jni::objects::{JClass, JObject, JString};
use jni::sys::{jlong, jstring};
use jni::JNIEnv;
use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[path = "AndroidJniTaskScheduler.rs"]
mod task_scheduler;
#[cfg(feature = "android-module-app")]
pub(crate) use task_scheduler::scheduleJavaCompletion;

/// Preserves provider flags on the borrowed descriptor without requiring Android 11's Os.fcntlInt.
#[no_mangle]
pub extern "system" fn Java_app_operit_AndroidDocumentFileSystem_addStatusFlags(
    _env: JNIEnv, _class: JClass, fd: i32, flags: i32,
) -> i32 {
    let current = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if current < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, current | flags) } < 0 {
        return unsafe { *libc::__errno() };
    }
    0
}

/// Reads a directory or file from the exact capability held by the terminal session.
#[no_mangle]
pub extern "system" fn Java_app_operit_PeerDocuments_fetch(
    mut env: JNIEnv, _class: JClass, root: JString, path: JString, list: jni::sys::jboolean,
) -> jni::sys::jbyteArray {
    use operit_host_android_native::TerminalDirectory::{directory, fileOperation};
    let result = (|| -> Result<_, Box<dyn std::error::Error>> {
        let mount = directory(&String::from(env.get_string(&root)?))?;
        let path = String::from(env.get_string(&path)?);
        let bytes = if list != 0 { serde_json::to_vec(&fileOperation(mount.list(&path))?)? }
            else { fileOperation(mount.read(&path))? };
        Ok(env.byte_array_from_slice(&bytes)?.into_raw())
    })();
    result.unwrap_or_else(|error| {
        let _ = env.throw_new("java/io/IOException", error.to_string());
        std::ptr::null_mut()
    })
}

#[path = "AndroidChrootMount.rs"]
mod chroot_mount;

/// Enters the mounted guest and replaces the bootstrap with an app-owned shell.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_AndroidChrootProcess_enter(
    mut env: JNIEnv,
    _class: JClass,
    rootfs: JString,
    request: JString,
) {
    let result = (|| -> Result<(), String> {
        let rootfs = String::from(env.get_string(&rootfs).map_err(|error| error.to_string())?);
        let request = String::from(env.get_string(&request).map_err(|error| error.to_string())?);
        operit_host_android_native::androidEnterChroot(&rootfs, &request).map_err(|error| error.to_string())
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/SecurityException", error);
    }
}

/// Executes the fixed terminal storage protocol in the Root helper without starting Core.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_AndroidTerminalStorage_operation(
    mut env: JNIEnv,
    _class: JClass,
    internal_root: JString,
    request: JString,
) -> jstring {
    let response = (|| -> Result<String, String> {
        let internal_root = String::from(
            env.get_string(&internal_root).map_err(|error| error.to_string())?,
        );
        let request = String::from(env.get_string(&request).map_err(|error| error.to_string())?);
        let result = operit_host_android_native::androidTerminalStorageOperation(&internal_root, &request)
            .map_err(|error| error.to_string())?;
        Ok(serde_json::json!({"result": result}).to_string())
    })();
    let text = match response {
        Ok(text) => text,
        Err(error) => serde_json::json!({"error": error}).to_string(),
    };
    match env.new_string(text) {
        Ok(value) => value.into_raw(),
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error.to_string());
            std::ptr::null_mut()
        }
    }
}

/// Runs process primitives in the directly launched terminal process without creating a Core runtime.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_privilegedPtyOperation(
    mut env: JNIEnv,
    _class: JClass,
    request: JString,
) -> jstring {
    let response = match env.get_string(&request) {
        Ok(request) => {
            operit_host_android_native::androidPrivilegedPtyOperation(&String::from(request))
        }
        Err(error) => Err(operit_host_api::HostError::new(error.to_string())),
    };
    let text = match response {
        Ok(text) => text,
        Err(error) => serde_json::json!({"error": error.to_string()}).to_string(),
    };
    match env.new_string(text) {
        Ok(value) => value.into_raw(),
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error.to_string());
            std::ptr::null_mut()
        }
    }
}

/// Accepts the borrowed pipe descriptors delivered by the Android Binder endpoint.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_acceptPluginSdkPipes(
    mut env: JNIEnv,
    _class: JClass,
    reader: jni::sys::jint,
    writer: jni::sys::jint,
) {
    if let Err(error) = operit_host_android_native::acceptAndroidPluginSdkPipes(reader, writer) {
        let _ = env.throw_new("java/lang/IllegalStateException", error.to_string());
    }
}

/// Decodes an exact JNI boolean literal and rejects invalid owner input.
fn jni_bool_arg(env: &mut JNIEnv, value: &JString, name: &str) -> Result<bool, String> {
    let value = env
        .get_string(value)
        .map_err(|error| format!("invalid JNI {name}: {error}"))?;
    let value = value
        .to_str()
        .map_err(|error| format!("invalid JNI {name}: {error}"))?;
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!(
            "invalid JNI {name}: expected true or false, got {other}"
        )),
    }
}

/// Schedules startup and transfers one runtime reference on successful completion.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_create(
    mut env: JNIEnv,
    _class: JClass,
    runtime_root: JString,
    workspace_root: JString,
    archive_runtime_root: JString,
    device_model: JString,
    host: JObject,
    completion: JObject,
) {
    let result = (|| -> Result<(), String> {
        let runtime_root = PathBuf::from(read_string(&mut env, &runtime_root)?);
        let workspace_root = PathBuf::from(read_string(&mut env, &workspace_root)?);
        let archive_runtime_root = PathBuf::from(read_string(&mut env, &archive_runtime_root)?);
        if !archive_runtime_root.is_absolute() {
            return Err("Private archive storage root must be absolute".into());
        }
        let device_model = read_string(&mut env, &device_model)?;
        if device_model.trim().is_empty() {
            return Err("Android startup device model must not be empty".into());
        }
        let secret_vm = env.get_java_vm().map_err(|error| error.to_string())?;
        let work_vm = env.get_java_vm().map_err(|error| error.to_string())?;
        let host = env.new_global_ref(host).map_err(|error| error.to_string())?;
        task_scheduler::scheduleJavaCompletion(&mut env, completion, "android-core-startup", move || async move {
            use futures_util::FutureExt as _;
            operit_host_android_native::setAndroidHostSecretStoreBridge(secret_vm, host.clone())
                .map_err(|error| error.to_string())?;
            let startup = std::panic::AssertUnwindSafe(OperitFlutterBridge::new_with_storage_roots(
                runtime_root, workspace_root, archive_runtime_root, device_model,
            )).catch_unwind().await;
            match startup {
                Ok(Ok(bridge)) => {
                    install_work_presentation(work_vm, host)?;
                    Ok((Arc::into_raw(Arc::new(bridge)) as jlong, None))
                }
                Ok(Err(error)) => {
                    operit_host_android_native::clearAndroidHostSecretStoreBridge();
                    Err(error)
                }
                Err(payload) => {
                    operit_host_android_native::clearAndroidHostSecretStoreBridge();
                    std::panic::resume_unwind(payload)
                }
            }
        })
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}

/// Copies a Java string before handing owned data to the scheduler.
fn read_string(env: &mut JNIEnv, value: &JString) -> Result<String, String> {
    env.get_string(value).map(String::from).map_err(|error| error.to_string())
}

/// Clones the Java owner's reference before an operation can outlive the JNI call.
unsafe fn retain_bridge(handle: jlong) -> Result<Arc<OperitFlutterBridge>, String> {
    let handle = handle as *const OperitFlutterBridge;
    if handle.is_null() {
        return Err("Runtime bridge is not initialized".into());
    }
    Arc::increment_strong_count(handle);
    Ok(Arc::from_raw(handle))
}

/// Reads the client bootstrap record before the Android Runtime is created.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_runtimeBootstrapRead(
    mut env: JNIEnv,
    _class: JClass,
    default_runtime_root: JString,
) -> jstring {
    let default_runtime_root = match env.get_string(&default_runtime_root) {
        Ok(value) => PathBuf::from(String::from(value)),
        Err(error) => {
            return new_java_string(
                env,
                &serde_json::json!({
                    "ok": false,
                    "value": null,
                    "error": format!("default Runtime root is invalid: {error}"),
                })
                .to_string(),
            );
        }
    };
    new_java_string(
        env,
        &crate::PlatformRuntimeAbi::RuntimeBootstrapStore::readNativeRuntimeBootstrapConfig(
            default_runtime_root,
        ),
    )
}

/// Writes the client bootstrap record before the Android Runtime is created.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_runtimeBootstrapWrite(
    mut env: JNIEnv,
    _class: JClass,
    default_runtime_root: JString,
    content: JString,
) -> jstring {
    let default_runtime_root = match env.get_string(&default_runtime_root) {
        Ok(value) => PathBuf::from(String::from(value)),
        Err(error) => {
            return new_java_string(
                env,
                &serde_json::json!({
                    "ok": false,
                    "error": format!("default Runtime root is invalid: {error}"),
                })
                .to_string(),
            );
        }
    };
    let content = match env.get_string(&content) {
        Ok(value) => String::from(value),
        Err(error) => {
            return new_java_string(
                env,
                &serde_json::json!({
                    "ok": false,
                    "error": format!("runtime bootstrap config is invalid: {error}"),
                })
                .to_string(),
            );
        }
    };
    new_java_string(
        env,
        &crate::PlatformRuntimeAbi::RuntimeBootstrapStore::writeNativeRuntimeBootstrapConfig(
            default_runtime_root,
            &content,
        ),
    )
}

/// Releases the Android owner's reference while active Dart connections retain the runtime.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_destroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    operit_flutter_bridge_destroy(handle as *mut OperitFlutterBridge);
}

/// Admits an embedded identity asynchronously while retaining the existing bridge.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_switchRuntimeIdentity(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    runtime: JString,
    workspace: JString,
    completion: JObject,
) {
    let result = (|| -> Result<(), String> {
        let runtime = PathBuf::from(read_string(&mut env, &runtime)?);
        let workspace = PathBuf::from(read_string(&mut env, &workspace)?);
        let bridge = retain_bridge(handle)?;
        task_scheduler::scheduleJavaCompletion(&mut env, completion, "android-identity-switch", move || async move {
            let outcome = crate::PlatformRuntimeFactory::switch_embedded_identity(&bridge, &runtime, &workspace).await;
            let response = match outcome {
                Ok(identity_id) => serde_json::json!({"ok": true, "identityId": identity_id}),
                Err(error) => serde_json::json!({"ok": false, "error": error}),
            };
            Ok((0, Some(response.to_string())))
        })
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}

/// Creates one direct Dart connection while preserving Android's runtime ownership.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_connectCoreFfi(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let descriptor = crate::PlatformRuntimeAbi::FfiTransport::operit_flutter_bridge_ffi_connect(
        handle as *const OperitFlutterBridge,
    );
    let result = new_java_string(env, CStr::from_ptr(descriptor).to_str().expect("FFI JSON"));
    operit_flutter_bridge_free_string(descriptor);
    result
}

/// Creates an App-local FFI client for the independently running module Core.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_connectModuleCoreFfi(
    mut env: JNIEnv,
    _class: JClass,
    endpoint: JString,
) -> jstring {
    let result = env
        .get_string(&endpoint)
        .map(String::from)
        .map_err(|e| e.to_string())
        .and_then(|endpoint| crate::LocalRuntimeTransport::connect_ffi(&endpoint));
    match result {
        Ok(descriptor) => {
            let text = CStr::from_ptr(descriptor)
                .to_str()
                .expect("Module FFI JSON");
            let result = env.new_string(text).expect("Module FFI string").into_raw();
            operit_flutter_bridge_free_string(descriptor);
            result
        }
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error);
            std::ptr::null_mut()
        }
    }
}

/// Writes client bootstrap metadata through the authenticated module connection.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_writeModuleBootstrap(
    mut env: JNIEnv,
    _class: JClass,
    endpoint: JString,
    content: JString,
) {
    let result = (|| -> Result<(), String> {
        let endpoint: String = env.get_string(&endpoint).map_err(|e| e.to_string())?.into();
        let content: String = env.get_string(&content).map_err(|e| e.to_string())?.into();
        crate::LocalRuntimeTransport::write_bootstrap(&endpoint, &content)
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}

/// Delivers one owner event without blocking a Java worker on Core acknowledgement.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_emitRuntimeEvent(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    event_json: JString,
    completion: JObject,
) {
    let result = (|| -> Result<(), String> {
        let event_json = read_string(&mut env, &event_json)?;
        let bridge = retain_bridge(handle)?;
        task_scheduler::scheduleJavaCompletion(&mut env, completion, "android-runtime-event", move || async move {
            use crate::PlatformRuntimeFactory::{runtimeEventRequest, runtimeEventResponse};
            let result = match runtimeEventRequest(&event_json) {
                Ok(request) => bridge.prepareCall(request).execute().await.result,
                Err(error) => Err(error),
            };
            Ok((0, Some(runtimeEventResponse(result))))
        })
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}

/// Sends a scheduled firing after the Android Core owner reaches readiness.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_emitHostRuntimeEventSchedule(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    scheduleId: JString,
    scheduledAtMillis: jlong,
    firedAtMillis: jlong,
) -> jstring {
    let mut env = env;
    let scheduleId = match env.get_string(&scheduleId) {
        Ok(value) => String::from(value),
        Err(error) => {
            return new_java_string(
                env,
                &serde_json::json!({
                    "ok": false,
                    "error": format!("invalid JNI scheduleId: {error}"),
                })
                .to_string(),
            );
        }
    };
    let fire = operit_host_api::HostRuntimeEventScheduleFire {
        scheduleId,
        scheduledAtMillis: scheduledAtMillis as u64,
        firedAtMillis: firedAtMillis as u64,
    };
    match operit_host_android_native::emitAndroidHostRuntimeEventSchedule(fire) {
        Ok(()) => new_java_string(env, &serde_json::json!({"ok": true}).to_string()),
        Err(error) => new_java_string(
            env,
            &serde_json::json!({"ok": false, "error": error.to_string()}).to_string(),
        ),
    }
}

fn new_java_string(mut env: JNIEnv, value: &str) -> jstring {
    env.new_string(value)
        .expect("JNI string allocation must succeed")
        .into_raw()
}

/// Runs offline maintenance with only the Android secret-store bridge installed.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_dataRescue(
    mut env: JNIEnv,
    _class: JClass,
    default_runtime_root: JString,
    request: JString,
    host: JObject,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        (|| -> Result<String, String> {
            let root = PathBuf::from(String::from(
                env.get_string(&default_runtime_root)
                    .map_err(|error| error.to_string())?,
            ));
            let request = String::from(
                env.get_string(&request)
                    .map_err(|error| error.to_string())?,
            );
            let vm = env.get_java_vm().map_err(|error| error.to_string())?;
            let host = env
                .new_global_ref(host)
                .map_err(|error| error.to_string())?;
            operit_host_android_native::setAndroidHostSecretStoreBridge(vm, host)
                .map_err(|error| error.to_string())?;
            Ok(crate::PlatformRuntimeAbi::NativeDataRescue::execute(
                root, &request,
            ))
        })()
    }));
    let response = match result {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => serde_json::json!({"ok": false, "error": error}).to_string(),
        Err(payload) => {
            serde_json::json!({"ok": false, "error": panic_payload_message(payload.as_ref())})
                .to_string()
        }
    };
    new_java_string(env, &response)
}

/// Stops a notification's exact execution through the native async scheduler.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_stopBackgroundWork(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    work_id: JString,
    completion: JObject,
) {
    let result = (|| -> Result<(), String> {
        let work_id = read_string(&mut env, &work_id)?;
        let bridge = retain_bridge(handle)?;
        task_scheduler::scheduleJavaCompletion(&mut env, completion, "android-stop-background-work", move || async move {
            let context = bridge.localCore.application()
                .ok_or_else(|| "Background work requires the in-process Core owner".to_string())?
                .localClient().hostManager().clone();
            let outcome = operit_runtime::services::WorkActivityService::WorkActivityService::getInstance(&context)
                .stopWork(work_id).await;
            let response = match outcome {
                Ok(()) => serde_json::json!({"ok": true}),
                Err(error) => serde_json::json!({"ok": false, "error": error}),
            };
            Ok((0, Some(response.to_string())))
        })
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}

/// Owns the process notification observer independently of any Flutter engine.
static WORK_PRESENTATION_SUBSCRIPTION: AtomicUsize = AtomicUsize::new(0);

/// Delivers complete Core revisions to the Java service owner on every work transition.
pub(crate) fn install_work_presentation(
    vm: jni::JavaVM,
    owner: jni::objects::GlobalRef,
) -> Result<(), String> {
    let id = operit_runtime::services::WorkActivityService::subscribeWorkUpdates(move |encoded| {
        let delivery = (|| -> Result<(), String> {
            let mut env = operit_host_android_native::attachCurrentThread(&vm)
                .map_err(|error| error.to_string())?;
            let encoded = env.new_string(encoded).map_err(|error| error.to_string())?;
            let result = env.call_method(
                owner.as_obj(),
                "publishBackgroundWork",
                "(Ljava/lang/String;)V",
                &[jni::objects::JValue::Object(&jni::objects::JObject::from(
                    encoded,
                ))],
            );
            if let Err(error) = result {
                if env.exception_check().map_err(|error| error.to_string())? {
                    env.exception_describe()
                        .map_err(|error| error.to_string())?;
                    env.exception_clear().map_err(|error| error.to_string())?;
                }
                return Err(error.to_string());
            }
            Ok(())
        })();
        if let Err(error) = delivery {
            operit_util::AppLogger::AppLogger::e(
                "WorkPresentation",
                &format!("Android work delivery failed: {error}"),
            );
        }
    });
    if WORK_PRESENTATION_SUBSCRIPTION
        .compare_exchange(0, id + 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        operit_runtime::services::WorkActivityService::unsubscribeWorkUpdates(id);
        return Err("Android work presentation is already installed".into());
    }
    Ok(())
}

/// Releases only the observer installed by this Android Core bridge.
pub(crate) fn release_work_presentation() {
    let subscription = WORK_PRESENTATION_SUBSCRIPTION.swap(0, Ordering::AcqRel);
    if subscription != 0 {
        operit_runtime::services::WorkActivityService::unsubscribeWorkUpdates(subscription - 1);
    }
}
