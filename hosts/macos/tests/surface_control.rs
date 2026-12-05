//! Verifies the production Host's input routing, permission failure and owner-pipe lifetime.
use super::ui_automation::ScriptUiAutomationHost;
use operit_host_api::{HostError, UiAutomation::{UiAction, UiAutomationHost, UiSurfaceInput}};
use std::{path::PathBuf, process::Command, sync::Arc};

const PROVIDER: &str = r#"
import json, pathlib, sys
assert json.loads(sys.stdin.readline())['operation'] == 'surface_worker'
try:
    for line in sys.stdin:
        request = json.loads(line)
        assert request['operation'] == 'interact_surface'
        if request['parameters'].get('check_permissions') and sys.argv[2] == 'deny':
            print(json.dumps({'error': 'Grant Accessibility permission'}), flush=True)
        else:
            print(json.dumps({'result': {}}), flush=True)
finally:
    pathlib.Path(sys.argv[1]).write_text('owner pipe closed')
"#;

fn host(denied: bool) -> (ScriptUiAutomationHost, PathBuf) {
    let marker = std::env::temp_dir().join(format!("operit-input-eof-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let path = marker.clone();
    let host = ScriptUiAutomationHost::from_command(Arc::new(|| {
        Err(HostError::new("Legacy accessibility scripting must not receive remote input"))
    })).with_surface_input(Arc::new(move || {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-u", "-c", PROVIDER]).arg(&path).arg(if denied { "deny" } else { "allow" });
        Ok(command)
    }));
    (host, marker)
}

#[tokio::test]
async fn native_input_has_its_own_channel_and_excludes_ai_until_release() {
    let (host, marker) = host(false);
    let lease = host.begin_surface_control().await.unwrap();
    assert!(host.begin_surface_control().await.unwrap_err().message.contains("already controls"));
    host.interact_surface(&lease, Some("display:42"), &[UiSurfaceInput::Release]).await.unwrap();
    assert!(host.perform_action(&UiAction::Tap { x: 1.0, y: 2.0 }).await.unwrap_err().message.contains("user is controlling"));
    host.end_surface_control(&lease).await.unwrap();
    assert!(host.interact_surface(&lease, None, &[UiSurfaceInput::Release]).await.unwrap_err().message.contains("lease has ended"));
    let next = host.begin_surface_control().await.unwrap();
    assert_ne!(lease, next);
    host.end_surface_control(&lease).await.unwrap();
    host.interact_surface(&next, None, &[UiSurfaceInput::Release]).await.unwrap();
    // Dropping a Host must allow the worker to observe EOF rather than killing it first.
    drop(host);
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "owner pipe closed");
    std::fs::remove_file(marker).unwrap();
}

#[tokio::test]
async fn permission_failure_does_not_grant_a_lease_and_closes_the_worker_cleanly() {
    let (host, marker) = host(true);
    for _ in 0..2 {
        let error = host.begin_surface_control().await.unwrap_err();
        assert!(error.message.contains("Accessibility"), "{}", error.message);
        assert_eq!(std::fs::read_to_string(&marker).expect(&format!("worker did not clean up after: {}", error.message)), "owner pipe closed");
    }
    drop(host);
    std::fs::remove_file(marker).unwrap();
}
