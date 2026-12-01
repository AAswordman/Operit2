//! Runs managed rootfs operations under the identity selected before filesystem access.

use std::path::Path;

use operit_host_api::{HostError, HostResult, TerminalDistributionStorage, TerminalProfile};
use operit_host_native_common::TerminalRootfs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Storage,
    Remove {
        instance_id: String,
    },
    ProfileIds {
        instance_id: String,
        profiles: Vec<TerminalProfile>,
    },
}

/// Measures managed files using the same scanner for app-owned and Root-owned systems.
pub(crate) fn storage() -> HostResult<TerminalDistributionStorage> {
    serde_json::from_value(execute(Operation::Storage)?)
        .map_err(|error| HostError::new(error.to_string()))
}

/// Deletes only the explicitly selected managed instance through its owning privilege boundary.
pub(crate) fn remove(instance_id: &str) -> HostResult<()> {
    execute(Operation::Remove {
        instance_id: instance_id.into(),
    })
    .map(|_| ())
}

/// Resolves references with the same privileges used to inspect or remove their filesystem.
pub(crate) fn profileIds(
    instance_id: &str,
    profiles: &[TerminalProfile],
) -> HostResult<Vec<String>> {
    serde_json::from_value(execute(Operation::ProfileIds {
        instance_id: instance_id.into(),
        profiles: profiles.to_vec(),
    })?)
    .map_err(|error| HostError::new(error.to_string()))
}

/// Selects an approved identity once; failed Root operations never execute again as the app.
fn execute(operation: Operation) -> HostResult<Value> {
    let root = crate::terminal::androidTerminalRootfsDirectory()?;
    #[cfg(target_os = "android")]
    if unsafe { libc::geteuid() } == 0 {
        return nativeOperation(&root, operation);
    }
    executeWithBridge(&root, operation, crate::terminal_privilege::call)
}

/// Keeps authorization selection independent of filesystem execution and never retries a failed operation.
fn executeWithBridge(
    root: &Path,
    operation: Operation,
    call: impl Fn(Value) -> HostResult<Value>,
) -> HostResult<Value> {
    let authorization = call(json!({"operation": "rootfsAuthorization"}))?;
    let authorized = authorization
        .get("authorized")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::new("Android rootfs authorization response is invalid"))?;
    if authorized {
        let response = call(json!({"operation": "rootfs", "request": operation}))?;
        response
            .get("result")
            .cloned()
            .ok_or_else(|| HostError::new("Android rootfs result is missing"))
    } else {
        nativeOperation(root, operation)
    }
}

/// Executes the fixed rootfs protocol without creating a runtime or exposing arbitrary file operations.
pub fn androidTerminalStorageOperation(internal_root: &str, request: &str) -> HostResult<Value> {
    let internal_root = Path::new(internal_root);
    if !internal_root.is_absolute() {
        return Err(HostError::new(
            "Android internal storage root must be absolute",
        ));
    }
    let operation =
        serde_json::from_str(request).map_err(|error| HostError::new(error.to_string()))?;
    nativeOperation(
        &internal_root.join("android-runtime/distributions"),
        operation,
    )
}

/// Reuses the shared rootfs implementation under the process's already selected identity.
fn nativeOperation(root: &Path, operation: Operation) -> HostResult<Value> {
    match operation {
        Operation::Storage => {
            #[cfg(target_os = "android")]
            rejectMounts(root)?;
            Ok(json!(TerminalRootfs::storage(root, true)?))
        }
        Operation::Remove { instance_id } => {
            #[cfg(target_os = "android")]
            rejectMounts(&TerminalRootfs::instanceDirectory(root, &instance_id)?)?;
            TerminalRootfs::remove(root, &instance_id)?;
            Ok(Value::Null)
        }
        Operation::ProfileIds {
            instance_id,
            profiles,
        } => Ok(json!(TerminalRootfs::profileIds(
            root,
            &instance_id,
            &profiles
        )?)),
    }
}

/// Refuses mounted guest trees so Root cannot count or delete bind-mounted host files.
#[cfg(target_os = "android")]
fn rejectMounts(root: &Path) -> HostResult<()> {
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let mounts = std::fs::read_to_string("/proc/self/mountinfo")?;
    rejectMountsIn(&root, &mounts)
}

/// Rejects mounts within the selected tree while preserving unrelated sibling paths.
#[cfg(any(target_os = "android", test))]
fn rejectMountsIn(root: &Path, mounts: &str) -> HostResult<()> {
    for line in mounts.lines() {
        let mount = line
            .split(' ')
            .nth(4)
            .ok_or_else(|| HostError::new("Invalid Android mountinfo record"))?;
        let mount = mount
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\");
        if Path::new(&mount).starts_with(root) {
            return Err(HostError::new(format!(
                "Unmount terminal storage before managing it: {mount}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const INSTANCE: &str = "rootfs_0123456789abcdef0123456789abcdef";

    /// Ensures Root denial is surfaced even when the same tree is readable by the app.
    #[test]
    fn root_failure_never_runs_the_app_scanner() {
        let directory = tempfile::tempdir().unwrap();
        let calls = RefCell::new(Vec::new());
        let result = executeWithBridge(directory.path(), Operation::Storage, |request| {
            calls.borrow_mut().push(request["operation"].clone());
            match request["operation"].as_str().unwrap() {
                "rootfsAuthorization" => Ok(json!({"authorized": true})),
                "rootfs" => Err(HostError::new("Root denied")),
                _ => panic!("unexpected bridge operation"),
            }
        });
        assert_eq!(result.unwrap_err().to_string(), "Root denied");
        assert_eq!(
            *calls.borrow(),
            [json!("rootfsAuthorization"), json!("rootfs")]
        );
    }

    /// Uses the selected backend's complete result, including empty arrays and null removal results.
    #[test]
    fn root_results_and_app_authorization_remain_distinct() {
        let directory = tempfile::tempdir().unwrap();
        for result in [json!([]), Value::Null, json!({"cacheBytes": 42})] {
            let response = executeWithBridge(directory.path(), Operation::Storage, |request| {
                Ok(match request["operation"].as_str().unwrap() {
                    "rootfsAuthorization" => json!({"authorized": true}),
                    "rootfs" => json!({"result": result}),
                    _ => panic!("unexpected bridge operation"),
                })
            })
            .unwrap();
            assert_eq!(response, result);
        }
        let snapshot = executeWithBridge(directory.path(), Operation::Storage, |request| {
            assert_eq!(request["operation"], "rootfsAuthorization");
            Ok(json!({"authorized": false}))
        })
        .unwrap();
        assert_eq!(snapshot["instances"], json!([]));
    }

    /// Exercises the actual helper protocol and prevents arbitrary paths or operations from reaching deletion.
    #[test]
    fn helper_scans_and_removes_only_managed_instances() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("android-runtime/distributions");
        let instance = root.join(INSTANCE);
        std::fs::create_dir_all(&instance).unwrap();
        std::fs::create_dir(root.join("custom")).unwrap();
        std::fs::write(instance.join("data"), b"guest").unwrap();
        let internal = directory.path().to_str().unwrap();
        let snapshot =
            androidTerminalStorageOperation(internal, r#"{"operation":"storage"}"#).unwrap();
        assert_eq!(snapshot["instances"][0]["sizeBytes"], 5);
        let references = json!({
            "operation": "profileIds", "instanceId": INSTANCE,
            "profiles": [{"id": "guest", "name": "Guest", "terminal": "chroot", "terminalType": "bash",
                "options": {"rootfs": instance.to_str().unwrap()}}],
        });
        assert_eq!(
            androidTerminalStorageOperation(internal, &references.to_string()).unwrap(),
            json!(["guest"])
        );
        for request in [
            json!({"operation": "remove", "instanceId": "../custom"}),
            json!({"operation": "remove", "instanceId": "custom"}),
            json!({"operation": "remove", "instanceId": INSTANCE, "root": "/"}),
            json!({"operation": "shell", "command": "id"}),
        ] {
            assert!(androidTerminalStorageOperation(internal, &request.to_string()).is_err());
            assert!(instance.is_dir());
        }
        androidTerminalStorageOperation(
            internal,
            &json!({"operation": "remove", "instanceId": INSTANCE}).to_string(),
        )
        .unwrap();
        assert!(!instance.exists());
        assert!(root.join("custom").is_dir());
    }

    /// Rejects nested and escaped mount paths while allowing sibling names and unrelated instances.
    #[test]
    fn mount_boundaries_use_decoded_path_components() {
        let root = Path::new("/data/guest system");
        for mount in ["/data/guest\\040system", "/data/guest\\040system/workspace"] {
            assert!(
                rejectMountsIn(root, &format!("1 0 0:1 / {mount} rw - ext4 /dev/test rw")).is_err()
            );
        }
        assert!(rejectMountsIn(
            root,
            "1 0 0:1 / /data/guest\\040system-other rw - ext4 /dev/test rw"
        )
        .is_ok());
        assert!(rejectMountsIn(root, "1 0 0:1 / /data/another rw - ext4 /dev/test rw").is_ok());
        assert!(rejectMountsIn(root, "invalid").is_err());
    }
}
