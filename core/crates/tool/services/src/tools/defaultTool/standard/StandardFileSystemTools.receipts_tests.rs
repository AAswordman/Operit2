use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;

struct Fixture(std::path::PathBuf);

impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("operit-receipts-{}", uuid::Uuid::new_v4())))
    }

    fn storage(&self) -> Arc<dyn RuntimeStorageHost> {
        Arc::new(NativeRuntimeStorageHost::new(self.0.join("runtime"), self.0.join("workspaces")))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        if self.0.exists() { std::fs::remove_dir_all(&self.0).unwrap(); }
    }
}

fn append(path: &str, text: &str) -> AITool {
    AITool { name: "write_file".into(), parameters: [
        ("content", text), ("path", path), ("append", "true"), ("result_format", "page"),
    ].map(|(key, value)| ToolParameter { name: key.into(), value: value.into() }).to_vec() }
}

#[test]
fn duplicate_append_after_reopening_storage_returns_only_a_receipt() {
    let fixture = Fixture::new();
    let path = "/operitapp/workspaces/demo/retry.txt";
    let text = "独立的一次追加\r\n";
    let tool = append(path, text);
    let storage = fixture.storage();
    let vfs = VisualFileSystem::fromStorage(
        Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()), storage.clone(),
    ).unwrap();
    let Decision::Start(claim) = Claim::begin(storage.clone(), "intent-1", &tool, 1).unwrap() else { panic!() };
    vfs.writeFile(path, text, true).unwrap();
    let mut result = successData(&tool, pages::mutation(FileApplyResultData {
        operation: fileOperationData("append", path, true, "appended".into()),
        aiDiffInstructions: String::new(), diffContent: None,
    }, text.len(), Some(true), vfs.fileInfo(path)));
    claim.finish(&mut result);
    assert!(result.success);
    drop(storage);
    let mut reordered = tool.clone();
    reordered.parameters.reverse();
    reordered.parameters.retain(|p| p.name != "result_format");
    let Decision::Replay(receipt) = Claim::begin(fixture.storage(), "intent-1", &reordered, 2).unwrap()
        else { panic!("the replay must not obtain permission to append again") };
    let replayed = replay(&tool, path, receipt);
    assert!(operit_plugin_sdk::js_sdk::tool_types::BuiltinToolName::WriteFile
        .accepts_runtime_result(&replayed.result));
    let model = replayed.result.modelData().toBusinessValue();
    assert_eq!(model["replayed"], true);
    assert_eq!(model["writtenBytes"], 0);
    assert_eq!(model["original"]["writtenBytes"], text.len());
    assert_eq!(model["original"]["changed"], true);
    assert!(model["original"]["version"].as_str().is_some());
    assert!(model.get("version").is_none());
    assert_eq!(vfs.readFile(path).unwrap(), text);
    assert!(matches!(Claim::begin(fixture.storage(), "intent-2", &tool, 3), Ok(Decision::Start(_))));
}

#[test]
fn pending_and_conflicting_intents_are_not_dispatched_after_restart() {
    let fixture = Fixture::new();
    let tool = append("/before", "a");
    let Decision::Start(claim) = Claim::begin(fixture.storage(), "single", &tool, 11).unwrap() else { panic!() };
    drop(claim);
    let error = |tool: &AITool| Claim::begin(fixture.storage(), "single", tool, 12).err().unwrap();
    assert!(error(&tool).contains("outcome_unknown"));
    assert!(error(&append("/other", "a")).contains("idempotency_conflict"));
    assert!(error(&append("/before", "b")).contains("idempotency_conflict"));
    let mut overwrite = tool.clone();
    overwrite.parameters[2].value = "false".into();
    assert!(error(&overwrite).contains("idempotency_conflict"));
    assert!(matches!(Claim::begin(fixture.storage(), "single", &tool, 11 + WINDOW_MS), Ok(Decision::Start(_))));
}

#[test]
fn only_one_concurrent_claim_reaches_the_host() {
    let fixture = Fixture::new();
    let storage = fixture.storage();
    let tool = append("/x", "a");
    let barrier = std::sync::Barrier::new(4);
    let admitted = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4).map(|_| scope.spawn(|| {
            barrier.wait();
            match Claim::begin(storage.clone(), "parallel", &tool, 123) {
                Ok(Decision::Start(_)) => 1,
                Err(error) if error.contains("outcome_unknown") => 0,
                _ => panic!("unexpected admission outcome"),
            }
        })).collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).sum::<i32>()
    });
    assert_eq!(admitted, 1);
}

#[tokio::test]
async fn rejected_preconditions_release_the_key_but_uncertain_writes_do_not() {
    let fixture = Fixture::new();
    let storage = fixture.storage();
    let request = append("/x", "one");
    let Decision::Start(claim) = Claim::begin(storage.clone(), "x", &request, 1).unwrap() else { panic!() };
    let refused = claim.run(async { toolError(&request, String::new(), "file is a directory".into()) }).await;
    assert!(!refused.error.unwrap().contains("outcome_unknown"));
    let Decision::Start(claim) = Claim::begin(storage.clone(), "x", &request, 2).unwrap() else { panic!() };
    let partial = claim.run(async {
        starting_effect();
        toolError(&request, String::new(), "Host lost the acknowledgement".into())
    }).await;
    assert!(partial.error.unwrap().contains("outcome_unknown"));
    assert!(Claim::begin(storage, "x", &request, 3).err().unwrap().contains("outcome_unknown"));
}

#[test]
fn a_false_or_misdirected_success_does_not_become_a_completed_receipt() {
    let fixture = Fixture::new();
    let storage = fixture.storage();
    let request = append("/x", "one");
    for (key, op, path, success) in [
        ("wrong-path", "append", "/other", true),
        ("wrong-action", "write", "/x", true),
        ("wrong-status", "append", "/x", false),
    ] {
        let Decision::Start(claim) = Claim::begin(storage.clone(), key, &request, 1).unwrap() else { panic!() };
        let mut result = successData(&request, ToolResultData::FileApplyResultData(FileApplyResultData {
            operation: fileOperationData(op, path, success, String::new()),
            aiDiffInstructions: String::new(), diffContent: None,
        }));
        claim.finish(&mut result);
        assert!(!result.success);
        assert!(result.error.unwrap().contains("receipt_mismatch"));
        assert!(Claim::begin(storage.clone(), key, &request, 2).err().unwrap().contains("outcome_unknown"));
    }
}

#[test]
fn source_deletion_failure_is_a_partial_move_not_a_successful_move() {
    let copy = ToolResult {
        toolName: "move_file".into(), success: true, error: None,
        result: fileOperationResult("move", "/from", true, "destination copied".into()),
    };
    let result = move_after_copy(copy, Err("access denied".into()));
    assert!(!result.success);
    assert!(result.error.unwrap().contains("move_partial"));
    let ToolResultData::FileOperationData(data) = result.result else { panic!() };
    assert!(!data.successful);
    assert!(data.details.contains("destination copied"));
}

#[test]
fn unkeyed_calls_do_not_deduplicate_intentionally_identical_text() {
    let mut request = append("/x", "a");
    assert!(key(&request).unwrap().is_none());
    assert!(validate(&request, &FileSystemToolOperation::WriteFile).is_ok());
    request.parameters.push(ToolParameter { name: KEY.into(), value: " ".into() });
    assert!(validate(&request, &FileSystemToolOperation::WriteFile).is_err());
    request.parameters.last_mut().unwrap().value = "test-key".into();
    assert!(validate(&request, &FileSystemToolOperation::ReadFile).is_err());
    assert!(validate(&request, &FileSystemToolOperation::ShareFile).is_ok());
}
