#![allow(non_snake_case)]
use operit_local_models::LocalInference::LocalChatResponse;
use serde_json::Value;

/// Validates bounded inference input before entering a native engine.
pub(crate) fn validateChatRequest(body: &Value, settings: &Value) -> Result<(), String> {
    let messages = body
        .get("messages")
        .and_then(Value::as_array)
        .filter(|messages| !messages.is_empty())
        .ok_or("Local chat requires a non-empty messages array")?;
    for message in messages {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .ok_or("Local chat message has no role")?;
        if !["system", "user", "assistant", "tool"].contains(&role) {
            return Err(format!("Unsupported local chat role: {role}"));
        }
        if !message
            .get("content")
            .is_some_and(|value| value.is_string() || value.is_array() || value.is_null())
        {
            return Err("Local chat message has invalid content".into());
        }
    }
    let maximum = body
        .get("max_tokens")
        .and_then(Value::as_i64)
        .unwrap_or(512);
    if !(1..=131_072).contains(&maximum) {
        return Err("max_tokens must be between 1 and 131072".into());
    }
    for (name, minimum, maximum) in [
        ("llamaThreadCount", 1, 256),
        ("mnnThreadCount", 1, 256),
        ("llamaContextSize", 128, 1_048_576),
        ("llamaBatchSize", 1, 65_536),
        ("llamaUBatchSize", 1, 65_536),
    ] {
        if let Some(value) = settings.get(name) {
            if !value
                .as_i64()
                .is_some_and(|value| value >= minimum && value <= maximum)
            {
                return Err(format!("Invalid local inference setting: {name}"));
            }
        }
    }
    if settings
        .get("llamaGpuLayers")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        != 0
        || settings
            .get("mnnForwardType")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            != 0
    {
        return Err("This embedded local inference build supports the CPU backend".into());
    }
    Ok(())
}

#[cfg(all(feature = "native-llm", not(target_arch = "wasm32")))]
/// Runs the configured native inference engine and takes ownership of its response.
pub(crate) fn nativeGenerate(
    engine: &str,
    path: &str,
    body: &Value,
    settings: &Value,
    onToken: Option<Box<dyn Fn(bool, &str) + Send>>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<LocalChatResponse, String> {
    use std::ffi::{c_char, c_void, CStr, CString};
    type Callback = unsafe extern "C" fn(*mut c_void, bool, *const u8, usize) -> bool;

    /// Polls a thread-safe predicate borrowed only for this native call, including prefill.
    unsafe extern "C" fn shouldAbort(ctx: *mut c_void) -> bool {
        let check = unsafe { *ctx.cast::<&(dyn Fn() -> bool + Sync)>() };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)).unwrap_or(true)
    }

    /// Borrows the callback only during synchronous generation and contains Rust panics.
    unsafe extern "C" fn emit(ctx: *mut c_void, thinking: bool, data: *const u8, len: usize) -> bool {
        let callback = unsafe { &*ctx.cast::<Box<dyn Fn(bool, &str) + Send>>() };
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        let Ok(text) = std::str::from_utf8(bytes) else { return false };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(thinking, text))).is_ok()
    }
    let (callback, context): (Option<Callback>, _) = match onToken.as_ref() {
        Some(handler) => (Some(emit), std::ptr::from_ref(handler).cast_mut().cast::<c_void>()),
        None => (None, std::ptr::null_mut()),
    };
    extern "C" {
        fn operit_local_llm_generate(
            engine: *const c_char,
            path: *const c_char,
            request: *const c_char,
            settings: *const c_char,
            callback: Option<Callback>,
            context: *mut c_void,
            abort: unsafe extern "C" fn(*mut c_void) -> bool,
            abortContext: *mut c_void,
        ) -> *mut c_char;
        fn operit_local_llm_free(text: *mut c_char);
    }
    let engine = CString::new(engine).map_err(|error| error.to_string())?;
    let path = CString::new(path).map_err(|error| error.to_string())?;
    let body = CString::new(body.to_string()).map_err(|error| error.to_string())?;
    let settings = CString::new(settings.to_string()).map_err(|error| error.to_string())?;
    // Native adapter owns the allocation. Copy it before freeing with the same allocator.
    let bytes = unsafe {
        let output = operit_local_llm_generate(
            engine.as_ptr(),
            path.as_ptr(),
            body.as_ptr(),
            settings.as_ptr(),
            callback,
            context,
            shouldAbort,
            std::ptr::from_ref(&cancelled).cast_mut().cast(),
        );
        if output.is_null() {
            return Err("Native local inference ran out of memory".into());
        }
        let bytes = CStr::from_ptr(output).to_bytes().to_vec();
        operit_local_llm_free(output);
        bytes
    };
    let result: Value = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    if let Some(error) = result.get("error").and_then(Value::as_str) {
        return Err(error.to_string());
    }
    serde_json::from_value(result).map_err(|error| error.to_string())
}

#[cfg(not(all(feature = "native-llm", not(target_arch = "wasm32"))))]
/// Runs the configured native inference engine and takes ownership of its response.
pub(crate) fn nativeGenerate(
    _: &str,
    _: &str,
    _: &Value,
    _: &Value,
    _: Option<Box<dyn Fn(bool, &str) + Send>>,
    _: &(dyn Fn() -> bool + Sync),
) -> Result<LocalChatResponse, String> {
    Err("Native local LLM inference is unavailable in this build".into())
}

/// Releases the currently cached model weights on this device.
pub fn unloadLocalChat() -> Result<(), String> {
    #[cfg(all(feature = "native-llm", not(target_arch = "wasm32")))]
    unsafe {
        extern "C" {
            fn operit_local_llm_unload() -> bool;
        }
        if !operit_local_llm_unload() {
            return Err("Local inference engine is busy".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    /// Checks prefix reuse across a growing conversation, an edit, and explicit release.
    #[cfg(all(feature = "native-llm", not(target_arch = "wasm32")))]
    #[test]
    #[ignore = "requires OPERIT_LLAMA_TEST_MODEL pointing to GGUF weights"]
    fn nativeLlamaCppReusesConversationPrefix() {
        let path = std::env::var("OPERIT_LLAMA_TEST_MODEL").unwrap();
        let settings = json!({"llamaContextSize":4096,"llamaBatchSize":512,"llamaThreadCount":2});
        let run = |messages: &Value| {
            let request = json!({"messages":messages,"max_tokens":8,"temperature":0.0,"seed":1});
            nativeGenerate("llama-cpp", &path, &request, &settings, None, &|| false).unwrap()
        };
        unloadLocalChat().unwrap();
        let first = run(&json!([{"role":"user","content":"Name a color."}]));
        assert_eq!(first.metadata["cachedInputTokens"], 0);
        let mut chat = json!([
            {"role":"user","content":"Name a color."},
            {"role":"assistant","content":first.text},
            {"role":"user","content":"Count these words. ".repeat(64)}
        ]);
        let next = run(&chat);
        let hits = next.metadata["cachedInputTokens"].as_u64().unwrap();
        assert!(hits > 0 && hits < next.metadata["inputTokens"].as_u64().unwrap());
        assert!(hits <= first.metadata["inputTokens"].as_u64().unwrap() + first.metadata["outputTokens"].as_u64().unwrap());
        let repeat = run(&chat);
        assert_eq!(repeat.metadata["cachedInputTokens"].as_u64().unwrap() + 1,
                   next.metadata["inputTokens"].as_u64().unwrap());
        chat[0]["content"] = json!("Choose a number.");
        let edit = run(&chat);
        assert!(edit.metadata["cachedInputTokens"].as_u64().unwrap() < hits);
        unloadLocalChat().unwrap();
        let cold = run(&chat);
        assert_eq!(cold.metadata["cachedInputTokens"], 0);
        assert_eq!(cold.text, edit.text);
        unloadLocalChat().unwrap();
    }

    /// Stops the CPU decoder after its first token, then releases the cache for the next request.
    #[cfg(all(feature = "native-llm", not(target_arch = "wasm32")))]
    #[test]
    #[ignore = "requires OPERIT_LLAMA_TEST_MODEL pointing to GGUF weights"]
    fn nativeLlamaCppStopsAndUnloads() {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        let path = std::env::var("OPERIT_LLAMA_TEST_MODEL").unwrap();
        let request = json!({"messages":[{"role":"user","content":"Say hello."}],"max_tokens":16});
        let settings = json!({"llamaContextSize":16384,"llamaBatchSize":512,"llamaThreadCount":6});
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let callback = Box::new(move |_: bool, _: &str| signal.store(true, Ordering::Release));
        let error = nativeGenerate("llama-cpp", &path, &request, &settings, Some(callback), &|| {
            stop.load(Ordering::Acquire)
        }).unwrap_err();
        assert_eq!(error, "Local inference cancelled");
        unloadLocalChat().unwrap();
        let response = nativeGenerate("llama-cpp", &path, &request, &settings, None, &|| false).unwrap();
        assert!(!response.text.is_empty());
        unloadLocalChat().unwrap();
    }

    #[cfg(all(feature = "native-llm", not(target_arch = "wasm32")))]
    #[test]
    #[ignore = "requires OPERIT_LLAMA_TEST_MODEL pointing to downloaded GGUF weights"]
    fn nativeLlamaCppGeneratesText() {
        let path = std::env::var("OPERIT_LLAMA_TEST_MODEL").expect("Set OPERIT_LLAMA_TEST_MODEL");
        let (tx, rx) = std::sync::mpsc::channel();
        let callback = Box::new(move |thinking: bool, text: &str| {
            assert!(!thinking);
            tx.send(text.to_owned()).unwrap();
        });
        let response = nativeGenerate("llama-cpp", &path,
            &json!({"messages":[{"role":"user","content":"Say hello in one short sentence."}],"max_tokens":16,"temperature":0.0}),
            &json!({"llamaUseMmap":true,"llamaContextSize":512,"llamaBatchSize":128,"llamaUBatchSize":128}), Some(callback), &|| false).unwrap();
        assert_eq!(rx.try_iter().collect::<String>(), response.text);
        assert!(!response.text.trim().is_empty());
        assert!(response.metadata["inputTokens"].as_i64().unwrap() > 0);
        assert!(response.metadata["outputTokens"].as_i64().unwrap() > 0);
        println!("llama.cpp: {}", response.text);
        unloadLocalChat().unwrap();
    }

    #[cfg(all(feature = "native-llm", not(target_arch = "wasm32")))]
    #[test]
    #[ignore = "requires OPERIT_MNN_TEST_CONFIG pointing to a downloaded MNN model bundle"]
    fn nativeMnnGeneratesText() {
        let path = std::env::var("OPERIT_MNN_TEST_CONFIG").expect("Set OPERIT_MNN_TEST_CONFIG");
        let (tx, rx) = std::sync::mpsc::channel();
        let callback = Box::new(move |thinking: bool, text: &str| {
            assert!(!thinking);
            tx.send(text.to_owned()).unwrap();
        });
        let response = nativeGenerate("mnn", &path,
            &json!({"messages":[{"role":"user","content":"Say hello in one short sentence."}],"max_tokens":16,"temperature":0.0}), &json!({}), Some(callback), &|| false).unwrap();
        assert_eq!(rx.try_iter().collect::<String>(), response.text);
        assert!(!response.text.trim().is_empty());
        assert!(response.metadata["inputTokens"].as_i64().unwrap() > 0);
        assert!(response.metadata["outputTokens"].as_i64().unwrap() > 0);
        println!("MNN: {}", response.text);
        unloadLocalChat().unwrap();
    }

    #[cfg(all(feature = "native-llm", not(target_arch = "wasm32")))]
    #[test]
    fn nativeMnnRejectsIncompleteBundlesBeforeLoading() {
        let directory = std::env::temp_dir().join(format!(
            "operit-mnn-validation-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        for file in ["config.json", "llm_config.json"] {
            std::fs::write(directory.join(file), "{}").unwrap();
        }
        for file in ["llm.mnn", "llm.mnn.weight", "tokenizer.txt"] {
            std::fs::write(directory.join(file), "placeholder").unwrap();
        }
        let request = json!({"messages":[{"role":"user","content":"Hello"}]});
        let path = directory.join("config.json");
        let error =
            nativeGenerate("mnn", &path.to_string_lossy(), &request, &json!({}), None, &|| false).unwrap_err();
        assert!(error.contains("embeddings_bf16.bin"), "{error}");
        std::fs::write(&path, r#"{"base_dir":"../"}"#).unwrap();
        let error =
            nativeGenerate("mnn", &path.to_string_lossy(), &request, &json!({}), None, &|| false).unwrap_err();
        assert!(error.contains("base_dir"), "{error}");
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rejectsUnboundedOrInvalidInferenceRequests() {
        assert!(validateChatRequest(&json!({"messages": []}), &json!({})).is_err());
        assert!(validateChatRequest(
            &json!({"messages": [{"role":"user","content":"Hi"}],"max_tokens":-1}),
            &json!({})
        )
        .is_err());
        assert!(validateChatRequest(
            &json!({"messages": [{"role":"user","content":"Hi"}]}),
            &json!({"llamaBatchSize":0})
        )
        .is_err());
        assert!(validateChatRequest(
            &json!({"messages": [{"role":"user","content":"Hi"}]}),
            &json!({})
        )
        .is_ok());
    }
}
