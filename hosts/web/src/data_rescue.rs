//! Browser-only Host distribution for the shared offline rescue engine.
use std::collections::BTreeMap;
use std::cell::Cell;
use std::sync::Arc;
use operit_data_rescue::{secrets, snapshot, DataRescue, RescueFile, RescueHost, RescueManifest};
use operit_host_api::RuntimeStorageHost;
use serde_json::{json, Value};
use wasm_bindgen::JsValue;
use js_sys::Uint8Array;
use crate::common::{bytes_to_js, call_data_rescue, js_string};

struct WebRescueHost;
thread_local! {
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

/// Applies the app Host exclusions and the shared transient-path rules to a logical file.
fn excluded(path: &str) -> bool {
    let storage = crate::WebRuntimeStorageHost::new();
    storage.isSnapshotExcludedPath(path)
        || snapshot::excluded(path)
        || path.match_indices('/').any(|(end, _)| snapshot::excluded(&path[..end]))
}

/// Invokes a structured browser storage operation without requiring Core or SQLite.
fn json_call(method: &str, args: &[JsValue]) -> Result<Value, String> {
    let value = call_data_rescue(method, args).map_err(|error| error.to_string())?;
    let text = js_string(value, method).map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// Dispatches only offline operations on the maintenance worker's Host-owned stores.
pub fn executeDataRescue(encoded: &str) -> String {
    let result = (|| -> Result<Value, String> {
        let request: Value = serde_json::from_str(encoded).map_err(|error| error.to_string())?;
        let operation = request["operation"].as_str().ok_or("Missing rescue operation")?;
        match operation {
            "snapshotContract" => return Ok(json!({
                "layout": snapshot::LAYOUT,
                "secretPath": secrets::SYSTEM_SECRETS,
                "secretKeys": secrets::SECRET_KEYS,
            })),
            "snapshotExclusions" => {
                let paths: Vec<String> = serde_json::from_value(request["paths"].clone())
                    .map_err(|error| error.to_string())?;
                return Ok(json!(paths.into_iter().filter(|path| excluded(path)).collect::<Vec<_>>()));
            }
            "validateSnapshotSecrets" => {
                let values: secrets::PortableSecrets = serde_json::from_value(request["secrets"].clone())
                    .map_err(|error| error.to_string())?;
                secrets::validate_secrets(&values)?;
                return Ok(Value::Null);
            }
            "open" => {
                let startup = json_call("startup", &[])?;
                OPEN.set(true);
                return Ok(startup);
            }
            "close" => {
                OPEN.set(false);
                return Ok(Value::Null);
            }
            _ => {}
        }
        if !OPEN.get() {
            return Err("Open browser data rescue first".into());
        }
        match operation {
            "configureAutomatic" | "configure" => {
                if request["scope"] != "identity" {
                    return Err("Web data rescue requires scope: identity".into());
                }
                json_call("describe", &[])
            }
            "listRescuePlugins" | "setRescuePlugin" => {
                let records: BTreeMap<String, Vec<u8>> = serde_json::from_value(request["records"].clone())
                    .map_err(|error| error.to_string())?;
                let (value, update) = operit_data_rescue::plugins::process(records, &request)?;
                Ok(json!({"result": value, "update": update}))
            }
            _ => DataRescue {
                host: Arc::new(WebRescueHost),
                archives: Arc::new(crate::WebArchiveStagingHost::new()),
            }.execute(request),
        }
    })();
    match result {
        Ok(value) => json!({"ok": true, "value": value}).to_string(),
        Err(error) => json!({"ok": false, "error": error}).to_string(),
    }
}

impl RescueHost for WebRescueHost {
    /// Sends measured synchronous WASM progress through the worker Host.
    fn report_progress(&self, progress: operit_data_rescue::RescueProgress) {
        json_call("reportProgress", &[JsValue::from_str(&serde_json::to_string(&progress).expect("Serializable rescue progress"))]).expect("Rescue progress Host is available");
    }

    /// Uses the same logical runtime archive layout as the app.
    fn layout(&self) -> &str { snapshot::LAYOUT }
    /// Describes all origin-owned identities without reading their application configuration.
    fn describe(&self) -> Result<Value, String> { json_call("describe", &[]) }
    /// Enumerates raw OPFS files and serialized browser metadata independently of SQLite.
    fn list_files(&self) -> Result<Vec<RescueFile>, String> {
        serde_json::from_value(json_call("listFiles", &[])?).map_err(|error| error.to_string())
    }
    /// Reads a bounded raw browser storage range through the maintenance Host.
    fn read_file(&self, path: &str, offset: u64, length: usize) -> Result<Vec<u8>, String> {
        let value = call_data_rescue("readFile", &[JsValue::from_str(path), JsValue::from_f64(offset as f64), JsValue::from_f64(length as f64)]).map_err(|error| error.to_string())?;
        Ok(Uint8Array::new(&value).to_vec())
    }
    /// Keeps browser Host failures explicit without interpreting exception messages as native errno.
    fn read_export_file(&self, path: &str, offset: u64, length: usize) -> Result<Vec<u8>, operit_data_rescue::archive::ArchiveReadError> {
        self.read_file(path, offset, length).map_err(operit_data_rescue::archive::ArchiveReadError::Fatal)
    }
    /// Emits the metadata required by the app snapshot reader.
    fn export_metadata(&self, _files: &[RescueFile]) -> Result<Value, String> {
        Ok(json!({"createdAt": js_sys::Date::now() as i64, "skippedFiles": []}))
    }
    /// Preserves opaque runtime bytes together with their registered Host secrets.
    fn export_preferences(&self, _path: &str) -> Result<Option<Vec<u8>>, String> { Ok(None) }
    /// Enforces the app runtime namespace after verifying the complete archive.
    fn filter_import_manifest(&self, manifest: &mut RescueManifest) -> Result<(), String> {
        snapshot::validate(manifest, &crate::WebRuntimeStorageHost::new())?;
        manifest.files.retain(|file| !excluded(&file.path));
        Ok(())
    }
    /// Creates a private import staging tree after the shared engine verifies the entire archive.
    fn begin_restore(&self, id: &str, manifest: &RescueManifest) -> Result<(), String> {
        json_call("beginRestore", &[JsValue::from_str(id), JsValue::from_str(&serde_json::to_string(manifest).map_err(|error| error.to_string())?)])?;
        Ok(())
    }
    /// Appends a bounded verified payload chunk to worker-owned staging.
    fn write_restore(&self, id: &str, path: &str, chunk: &[u8]) -> Result<(), String> {
        call_data_rescue("writeRestore", &[JsValue::from_str(id), JsValue::from_str(path), bytes_to_js(chunk)]).map_err(|error| error.to_string())?;
        Ok(())
    }
    /// Flushes one staged file before publication can start.
    fn finish_restore_file(&self, id: &str, path: &str) -> Result<(), String> {
        json_call("finishRestoreFile", &[JsValue::from_str(id), JsValue::from_str(path)])?;
        Ok(())
    }
    /// Records a prepared publication for the asynchronous browser Host to complete durably.
    fn commit_restore(&self, id: &str, manifest: &RescueManifest) -> Result<Value, String> {
        json_call("commitRestore", &[JsValue::from_str(id), JsValue::from_str(&serde_json::to_string(manifest).map_err(|error| error.to_string())?)])
    }
    /// Requests completion of the persisted browser publication journal.
    fn resume_restore(&self) -> Result<Value, String> { json_call("resumeRestore", &[]) }
    /// Removes uncommitted staging without touching live origin data.
    fn discard_restore(&self, id: &str) -> Result<(), String> {
        json_call("discardRestore", &[JsValue::from_str(id)])?;
        Ok(())
    }
}
