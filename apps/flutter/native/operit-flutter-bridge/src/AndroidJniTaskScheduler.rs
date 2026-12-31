//! Android JNI dispatch into the native Host scheduler.
#![allow(non_snake_case)]
use jni::objects::{JClass, JObject, JObjectArray};
use jni::JNIEnv;

/// Retains one Java task and invokes it only while a shared Host worker is attached to the VM.
fn retainedJavaTask(
    env: &mut JNIEnv,
    task: JObject,
) -> Result<operit_host_api::HostRuntimeTask, String> {
    if task.is_null() {
        return Err("Host Runnable must not be null".into());
    }
    let task = env
        .new_global_ref(task)
        .map_err(|error| error.to_string())?;
    let vm = env.get_java_vm().map_err(|error| error.to_string())?;
    Ok(Box::new(move || {
        let result = (|| -> jni::errors::Result<()> {
            let mut env = operit_host_android_native::attachCurrentThread(&vm)?;
            let result = env.with_local_frame(16, |env| -> jni::errors::Result<()> {
                env.call_static_method("java/lang/Thread", "interrupted", "()Z", &[])?;
                let result = env.call_method(task.as_obj(), "run", "()V", &[]);
                if env.exception_check()? {
                    env.exception_describe()?;
                    env.exception_clear()?;
                }
                env.call_static_method("java/lang/Thread", "interrupted", "()Z", &[])?;
                result.map(|_| ())
            });
            result
        })();
        if let Err(error) = result {
            eprintln!("Host Java task failed: {error}");
        }
    }))
}

/// Allocates Java callbacks from Host-owned capacity independent of waiting Rust callers.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_scheduleRuntimeTask(
    mut env: JNIEnv,
    _class: JClass,
    task: JObject,
) {
    let result = retainedJavaTask(&mut env, task).and_then(|task| {
        operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
            .scheduleOwnerTask("android-java-task", task)
            .map_err(|error| error.to_string())
    });
    if let Err(error) = result {
        let _ = env.throw_new("java/util/concurrent/RejectedExecutionException", error);
    }
}

/// Atomically reserves blocking service capacity for all components of a Java pipeline.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_OperitRuntimeNative_scheduleRuntimeServices(
    mut env: JNIEnv,
    _class: JClass,
    tasks: JObjectArray,
) {
    let result = (|| -> Result<(), String> {
        let count = env
            .get_array_length(&tasks)
            .map_err(|error| error.to_string())?;
        let mut retained = Vec::with_capacity(count as usize);
        for index in 0..count {
            let task = env
                .get_object_array_element(&tasks, index)
                .map_err(|error| error.to_string())?;
            retained.push(retainedJavaTask(&mut env, task)?);
        }
        operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
            .scheduleServiceTasks("android-java-services", retained)
            .map_err(|error| error.to_string())
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/util/concurrent/RejectedExecutionException", error);
    }
}

/// Schedules a mobile future and completes its Java callback with the exact result.
pub(crate) fn scheduleJavaCompletion<F>(
    env: &mut JNIEnv,
    callback: JObject,
    name: &'static str,
    task: impl FnOnce() -> F + Send + 'static,
) -> Result<(), String>
where
    F: std::future::Future<Output = Result<(jni::sys::jlong, Option<String>), String>> + 'static,
{
    use futures_util::FutureExt as _;
    use jni::objects::JValue;

    if callback.is_null() {
        return Err("Android completion callback is missing".into());
    }
    let callback = env.new_global_ref(callback).map_err(|error| error.to_string())?;
    let vm = env.get_java_vm().map_err(|error| error.to_string())?;
    crate::PlatformRuntimeFactory::scheduleEmbeddedOperation(name, move || async move {
        let (handle, value, error) = match std::panic::AssertUnwindSafe(async move { task().await })
            .catch_unwind().await
        {
            Ok(Ok((handle, value))) => (handle, value, None),
            Ok(Err(error)) => (0, None, Some(error)),
            Err(payload) => (0, None, Some(format!(
                "FATAL_CORE_PANIC: {}",
                crate::BridgeExports::panic_payload_message(payload.as_ref()),
            ))),
        };
        let delivery = (|| -> jni::errors::Result<()> {
            let mut env = operit_host_android_native::attachCurrentThread(&vm)?;
            env.with_local_frame(8, |env| {
                let value = match value {
                    Some(value) => JObject::from(env.new_string(value)?),
                    None => JObject::null(),
                };
                let error = match error {
                    Some(error) => JObject::from(env.new_string(error)?),
                    None => JObject::null(),
                };
                let result = env.call_method(
                    callback.as_obj(), "complete", "(JLjava/lang/String;Ljava/lang/String;)V",
                    &[JValue::Long(handle), JValue::Object(&value), JValue::Object(&error)],
                );
                if env.exception_check()? {
                    env.exception_describe()?;
                    env.exception_clear()?;
                }
                result.map(|_| ())
            })
        })();
        if let Err(error) = delivery {
            if handle != 0 {
                // The Java owner did not receive the reference created for it.
                unsafe { drop(std::sync::Arc::from_raw(handle as *const crate::OperitFlutterBridge)); }
            }
            eprintln!("Android {name} completion failed: {error}");
        }
    })
}
