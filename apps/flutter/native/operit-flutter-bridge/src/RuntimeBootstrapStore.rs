use operit_host_data_rescue::bootstrap;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeBootstrapReadResponse {
    ok: bool,
    value: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeBootstrapWriteResponse {
    ok: bool,
    error: Option<String>,
}

/// Reads the native bootstrap record without creating the Runtime.
#[allow(non_snake_case)]
pub fn readNativeRuntimeBootstrapConfig(defaultRuntimeRoot: PathBuf) -> String {
    let result = bootstrap::read(&defaultRuntimeRoot);
    let response = match result {
        Ok(value) => RuntimeBootstrapReadResponse {
            ok: true,
            value,
            error: None,
        },
        Err(error) => RuntimeBootstrapReadResponse {
            ok: false,
            value: None,
            error: Some(error),
        },
    };
    serde_json::to_string(&response).expect("runtime bootstrap read response must serialize")
}

/// Writes the native bootstrap record without creating the Runtime.
#[allow(non_snake_case)]
pub fn writeNativeRuntimeBootstrapConfig(defaultRuntimeRoot: PathBuf, content: &str) -> String {
    let result = bootstrap::write(&defaultRuntimeRoot, content);
    let response = match result {
        Ok(()) => RuntimeBootstrapWriteResponse {
            ok: true,
            error: None,
        },
        Err(error) => RuntimeBootstrapWriteResponse {
            ok: false,
            error: Some(error),
        },
    };
    serde_json::to_string(&response).expect("runtime bootstrap write response must serialize")
}
