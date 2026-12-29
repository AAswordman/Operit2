//! Node-local at-most-once admission for explicitly keyed file mutations.
//! Persist a pending intent before touching the Host. A lost acknowledgement,
//! cancellation or crash cannot turn an uncertain operation into a fresh append.
use super::*;
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, CoreNodeStateStore, PreferencesDataStoreError,
};
use operit_util::RuntimeStorageLayout::RUNTIME_STATE_DIR_PATH;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_PER_BUCKET: usize = 256;
const KEY: &str = "idempotency_key";
const RECORDS: &str = "receipts";

#[derive(Serialize, Deserialize)]
struct Entry {
    key: String,
    fingerprint: String,
    created: i64,
    // Only a successful, acknowledged operation has a result. Keep no file
    // contents, path, command line, authentication headers or diff in the ledger.
    completed: Option<Completed>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Completed {
    operation: String,
    apply: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observed: Option<Observation>,
}

/// Keep only evidence about the original effect. Never journal the submitted
/// data, a generated diff, a command, or a reusable path.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Observation {
    written_bytes: Option<u64>,
    changed: Option<bool>,
    size: Option<i64>,
    version: Option<String>,
    verified_by: Option<String>,
}

impl Observation {
    fn capture(result: &ToolResultData) -> Option<Self> {
        let ToolResultData::PresentedResultData(view) = result else { return None; };
        let ToolResultData::JsonResultData(model) = view.model.as_ref() else { return None; };
        let value = &model.value;
        Some(Self {
            written_bytes: value["writtenBytes"].as_u64(),
            changed: value["changed"].as_bool(),
            size: value["size"].as_i64(),
            version: value["version"].as_str().filter(|s| s.len() <= 128).map(str::to_owned),
            verified_by: value["verifiedBy"].as_str().filter(|s| matches!(*s, "content" | "size" | "existence")).map(str::to_owned),
        })
    }
}

tokio::task_local! {
    static EFFECT_STARTED: std::cell::Cell<bool>;
}

/// Scoped to one admitted request, including any async Host calls it makes.
pub(super) fn starting_effect() {
    let _ = EFFECT_STARTED.try_with(|flag| flag.set(true));
}

pub(super) struct Claim {
    store: CoreNodeStateStore,
    key: String,
    fingerprint: String,
    created: i64,
    target: String,
    expected: &'static str,
}

pub(super) enum Admission {
    Execute(AITool, Option<Claim>),
    Return(ToolResult),
}

fn key(tool: &AITool) -> Result<Option<&str>, String> {
    let Some(parameter) = tool.parameters.iter().find(|p| p.name == KEY) else { return Ok(None); };
    let value = parameter.value.as_str();
    if value.is_empty() || value.len() > 128 || value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("[invalid_key] idempotency_key requires 1–128 bytes without whitespace or control characters".into());
    }
    Ok(Some(value))
}

pub(super) fn validate(tool: &AITool, operation: &FileSystemToolOperation) -> Result<(), String> {
    if key(tool)?.is_some() && paths(operation).is_none() {
        return Err("[invalid_key] idempotency_key applies only to file mutations".into());
    }
    Ok(())
}

fn paths(operation: &FileSystemToolOperation) -> Option<&'static [&'static str]> {
    use FileSystemToolOperation::*;
    match operation {
        WriteFile | WriteFileBinary | DeleteFile | MakeDirectory | ApplyFile | CreateFile
        | EditFile | OpenFile | ShareFile => Some(&["path"]),
        MoveFile | CopyFile | ZipFiles | UnzipFiles => Some(&["source", "destination"]),
        DownloadFile => Some(&["destination"]),
        _ => None,
    }
}

/// Digest the exact normalized invocation, independently of argument order and UI projection.
fn fingerprint(tool: &AITool) -> String {
    let mut hash = Sha256::new();
    let mut fields = tool.parameters.iter()
        .filter(|p| !matches!(p.name.as_str(), KEY | "result_format"))
        .collect::<Vec<_>>();
    fields.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    let mut field = |value: &str| {
        hash.update((value.len() as u64).to_be_bytes());
        hash.update(value.as_bytes());
    };
    field(&tool.name);
    for parameter in fields {
        field(&parameter.name);
        field(&parameter.value);
    }
    format!("{:x}", hash.finalize())
}

enum Decision {
    Start(Claim),
    Replay(Completed),
}

use crate::files::FileToolRouting::expected_operation;

impl Claim {
    fn begin(storage: Arc<dyn RuntimeStorageHost>, key: &str, tool: &AITool, now: i64) -> Result<Decision, String> {
        let (expected, target_field) = expected_operation(tool)?;
        let target = parameterValue(tool, target_field);
        if target.trim().is_empty() { return Err("[invalid_path] Missing mutation target".into()); }
        let key = format!("{:x}", Sha256::digest(key.as_bytes()));
        let fingerprint = fingerprint(tool);
        // Each node-local transaction rewrites only one bounded shard.
        let store = CoreNodeStateStore::newWithStorage(storage, format!(
            "{RUNTIME_STATE_DIR_PATH}/file-receipts/{}.preferences.json", &key[..1]
        ));
        let existing = store.try_edit_result(|preferences| -> Result<_, PreferencesDataStoreError> {
            let slot = stringPreferencesKey(RECORDS);
            let mut entries = preferences.getTyped::<Vec<Entry>>(&slot)?.unwrap_or_default();
            entries.retain(|entry| now.saturating_sub(entry.created) < WINDOW_MS);
            if let Some(entry) = entries.iter().find(|entry| entry.key == key) {
                if entry.fingerprint != fingerprint {
                    return Err(PreferencesDataStoreError::Message(
                        "[idempotency_conflict] This key already identifies a different file operation".into()));
                }
                return entry.completed.clone().map(Some).ok_or_else(|| PreferencesDataStoreError::Message(
                    "[outcome_unknown] The operation is pending or its outcome is unknown. Check the target before taking further action. Do not resubmit with a new key.".into()));
            }
            if entries.len() >= MAX_PER_BUCKET {
                return Err(PreferencesDataStoreError::Message(
                    "[receipt_capacity] File receipt capacity reached. No operation was started.".into()));
            }
            entries.push(Entry { key: key.clone(), fingerprint: fingerprint.clone(), created: now, completed: None });
            preferences.set(&slot, serde_json::to_value(entries)?);
            Ok(None)
        }).map_err(|error| error.to_string())?;
        Ok(match existing {
            Some(receipt) if receipt.operation != expected => return Err("[receipt_mismatch] Stored operation differs from request".into()),
            Some(receipt) => Decision::Replay(receipt),
            None => Decision::Start(Self { store, key, fingerprint, created: now, target, expected }),
        })
    }

    fn settle(self, completed: Option<Completed>) -> Result<(), String> {
        self.store.try_edit_result(|preferences| -> Result<(), PreferencesDataStoreError> {
            let slot = stringPreferencesKey(RECORDS);
            let mut entries = preferences.getTyped::<Vec<Entry>>(&slot)?.ok_or_else(||
                PreferencesDataStoreError::Message("Pending file receipt is missing".into()))?;
            let index = entries.iter().position(|entry| entry.key == self.key
                && entry.fingerprint == self.fingerprint && entry.created == self.created
                && entry.completed.is_none()).ok_or_else(||
                    PreferencesDataStoreError::Message("Pending file receipt changed".into()))?;
            if let Some(receipt) = completed {
                entries[index].completed = Some(receipt);
            } else {
                entries.swap_remove(index);
            }
            preferences.set(&slot, serde_json::to_value(entries)?);
            Ok(())
        }).map_err(|error| error.to_string())
    }

    pub(super) async fn run(self, action: impl std::future::Future<Output = ToolResult>) -> ToolResult {
        EFFECT_STARTED.scope(std::cell::Cell::new(false), async move {
            let mut result = action.await;
            if !result.success && !EFFECT_STARTED.with(std::cell::Cell::get) {
                // A rejected precondition did not touch the file. A cancellation
                // or loss of the Host acknowledgement leaves the reservation intact.
                if let Err(error) = self.settle(None) {
                    result.error = Some(format!("[receipt_failed] No mutation started. Cannot release the key: {error}"));
                }
            } else {
                self.finish(&mut result);
            }
            result
        }).await
    }

    pub(super) fn finish(self, result: &mut ToolResult) {
        if !result.success {
            if let Some(error) = result.error.as_mut() {
                error.push_str(" [outcome_unknown] The key remains reserved. Verify the target before retrying.");
            }
            return;
        }
        let (operation, apply) = match result.result.displayData() {
            ToolResultData::FileApplyResultData(data) => (&data.operation, true),
            ToolResultData::FileOperationData(data) => (data, false),
            _ => {
                result.success = false;
                result.error = Some("[outcome_unknown] Unexpected mutation reply. Verify the target and do not repeat.".into());
                return;
            }
        };
        if result.error.is_some() || !operation.successful || operation.operation != self.expected
            || operation.path != self.target
        {
            result.success = false;
            result.error = Some("[receipt_mismatch] The operation did not confirm the intended target. Check it before repeating.".into());
            return;
        }
        let completed = Completed {
            operation: operation.operation.clone(), apply, observed: Observation::capture(&result.result),
        };
        if let Err(error) = self.settle(Some(completed)) {
            result.success = false;
            result.error = Some(format!("[receipt_failed] Host operation succeeded but its receipt could not be saved. Do not replay. {error}"));
        } else if let ToolResultData::PresentedResultData(data) = &mut result.result {
            if let ToolResultData::JsonResultData(model) = data.model.as_mut() {
                model.value["replayed"] = serde_json::json!(false);
            }
        }
    }
}

fn replay(tool: &AITool, path: &str, completed: Completed) -> ToolResult {
    let operation = fileOperationData(&completed.operation, path, true,
        "This operation already completed. No second mutation was performed.".into());
    let display = if completed.apply {
        ToolResultData::FileApplyResultData(FileApplyResultData {
            operation, aiDiffInstructions: String::new(), diffContent: None,
        })
    } else { ToolResultData::FileOperationData(operation) };
    let data = if pages::requested(tool) {
        let mut value = serde_json::json!({
            "state":"already_applied", "operation":completed.operation, "path":path,
            "replayed":true, "writtenBytes":0,
        });
        if let Some(observed) = completed.observed {
            // The file may have changed since the operation. Do not label
            // historical metadata as a fresh readback.
            value["original"] = serde_json::json!(observed);
        }
        ToolResultData::presented(display, ToolResultData::JsonResultData(
            crate::tools::ToolResultDataClasses::JsonResultData { value }
        ))
    } else { display };
    successData(tool, data)
}

fn address(endpoint: TransferEndpoint) -> String {
    match endpoint.nodeId {
        Some(owner) => format!("{owner}:{}", endpoint.innerPath),
        None => endpoint.innerPath,
    }
}

/// Route before claiming. A single-device mutation is recorded by the actual
/// executor. An explicit cross-node transfer is recorded by its coordinator.
pub(super) async fn admit(
    tools: &StandardFileSystemTools, operation: &FileSystemToolOperation, mut request: AITool,
) -> Result<Admission, String> {
    if key(&request)?.is_none() { return Ok(Admission::Execute(request, None)); }
    let names = paths(operation).ok_or("[invalid_key] Expected a file mutation")?;
    let transfer = if matches!(operation, FileSystemToolOperation::MoveFile | FileSystemToolOperation::CopyFile) {
        tools.transfer_plan(&request)?
    } else { None };
    if let Some((source, destination)) = transfer {
        for (name, endpoint) in [("source", source), ("destination", destination)] {
            let field = request.parameters.iter_mut().find(|p| p.name == name).ok_or("Transfer path is missing")?;
            field.value = address(endpoint);
        }
    } else {
        match tools.fileRouting.prepare(&request, names)? {
            PreparedFileToolCall::Local(local) => request = local,
            PreparedFileToolCall::Remote { call, nodeId, typedPath, nodePrefix } => {
                let result = tools.fileRouting.dispatchRemote(call, nodeId, &typedPath, &nodePrefix).await;
                return Ok(Admission::Return(result));
            }
        }
    }
    let id = key(&request)?.ok_or("Missing file receipt key")?;
    let decision = Claim::begin(tools.runtimeStorageHost.clone(), id, &request,
        operit_host_api::TimeUtils::currentTimeMillis())?;
    Ok(match decision {
        Decision::Start(claim) => Admission::Execute(request, Some(claim)),
        Decision::Replay(receipt) => Admission::Return(replay(&request, &parameterValue(&request, names[0]), receipt)),
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "StandardFileSystemTools.receipts_tests.rs"]
mod tests;
