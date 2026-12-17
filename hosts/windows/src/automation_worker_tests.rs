//! Exercises host routing with a deterministic provider that cannot send real input.
use super::ui_automation::ScriptUiAutomationHost;
use operit_host_api::UiAutomation::{UiAction, UiAutomationHost};
use std::{
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

const PROVIDER: &str = r#"
$ErrorActionPreference = 'Stop'
if (([Console]::In.ReadLine() | ConvertFrom-Json).operation -ne 'surface_worker') { exit 2 }
$count = 0
while ($null -ne ($line = [Console]::In.ReadLine())) {
    $request = $line | ConvertFrom-Json
    $target = $request.parameters.window_id
    switch ($request.operation) {
        'list_windows' { '{"result":[]}' }
        'focus_window' { '{"result":{}}' }
        'tap' {
            if ($target -ne '42') { '{"error":"wrong target"}'; continue }
            $count++
            '{"result":{}}'
        }
        'get_page_info' {
            $scope = if ($target) { 'window' } else { 'desktop' }
            '{"result":{"windowId":"' + $target + '","packageName":"fixture","activityName":"' + $count +
                '","uiElements":{"isClickable":false,"children":[]},"scope":"' + $scope + '","truncated":false}}'
        }
        default { exit 3 }
    }
    [Console]::Out.Flush()
}
"#;

/// Checks process reuse, fresh per-request targeting and rejection without input replay.
#[tokio::test]
async fn accessibility_worker_keeps_one_channel_and_clears_the_target() {
    let starts = Arc::new(AtomicUsize::new(0));
    let count = starts.clone();
    let host = ScriptUiAutomationHost::from_command(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-NonInteractive", "-Command", PROVIDER]);
        Ok(command)
    }));
    assert!(host.list_windows().await.unwrap().is_empty());
    host.get_page_info(Some("42")).await.unwrap();
    let tap = UiAction::Tap { x: 2.0, y: 3.0 };
    host.perform_action(&tap).await.unwrap();
    let page = host.get_page_info(None).await.unwrap();
    assert_eq!(page.window_id, "42");
    assert_eq!(page.activity_name, "1");
    host.perform_action(&UiAction::FocusWindow {
        window_id: None,
        close_windows: None,
    })
    .await
    .unwrap();
    assert_eq!(host.get_page_info(None).await.unwrap().window_id, "");
    assert_eq!(
        host.perform_action(&tap).await.unwrap_err().message,
        "wrong target"
    );
    assert_eq!(starts.load(Ordering::Relaxed), 1);
    assert!(host.list_windows().await.unwrap().is_empty());
    assert_eq!(starts.load(Ordering::Relaxed), 2);
}
