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
        'list_windows' {
            while ($env:OPERIT_TEST_RELEASE_SIGNAL -and !(Test-Path -LiteralPath $env:OPERIT_TEST_RELEASE_SIGNAL)) {
                Start-Sleep -Milliseconds 10
            }
            '{"result":[]}'
        }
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
    // A rejected input must not discard the independent inventory worker.
    assert_eq!(starts.load(Ordering::Relaxed), 2);
    assert!(host.list_windows().await.unwrap().is_empty());
    assert_eq!(starts.load(Ordering::Relaxed), 2);
}

/// A native enumeration that needs the release signal cannot block selection cleanup.
#[tokio::test]
async fn inventory_does_not_hold_selection_while_waiting_for_native_reply() {
    let dir = tempfile::tempdir().unwrap();
    let released = dir.path().join("released");
    let signal = released.clone();
    let host = ScriptUiAutomationHost::from_command(Arc::new(move || {
        let mut command = Command::new("powershell.exe");
        command.env("OPERIT_TEST_RELEASE_SIGNAL", &signal);
        command.args(["-NoProfile", "-NonInteractive", "-Command", PROVIDER]);
        Ok(command)
    }));
    host.get_page_info(Some("42")).await.unwrap();
    // Poll inventory first so it dispatches before the release request.
    let (windows, ()) = tokio::join!(biased; host.list_windows(), async {
        host.perform_action(&UiAction::FocusWindow {
            window_id: None,
            close_windows: Some(true),
        }).await.unwrap();
        std::fs::write(released, []).unwrap();
    });
    assert!(windows.unwrap().is_empty());
    assert_eq!(host.get_page_info(None).await.unwrap().window_id, "");
}

/// Exercises hidden-process startup, error recovery and live page decoding through the real host.
#[tokio::test]
async fn embedded_windows_provider_handles_cold_starts_and_invalid_targets() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_owned();
    let provider = Arc::new(move || {
        let command = super::ui_provider::command(&root)?;
        assert_eq!(
            std::path::Path::new(command.get_program())
                .extension()
                .unwrap(),
            "exe"
        );
        Ok(command)
    });
    let host =
        ScriptUiAutomationHost::from_command(provider.clone()).with_window_previews(provider);
    let (windows, displays) = tokio::join!(host.list_windows(), host.list_displays());
    windows.unwrap();
    assert!(!displays.unwrap().is_empty());
    host.surface_capabilities().await.unwrap();
    let error = host.get_page_info(Some("0")).await.unwrap_err();
    assert!(
        error
            .message
            .contains("get_page_info: InvalidOperationException"),
        "{}",
        error.message
    );
    host.list_windows().await.unwrap();
    if let Ok(id) = std::env::var("OPERIT_UI_STRESS_WINDOW") {
        let (page, frame) = tokio::join!(
            host.get_page_info(Some(&id)),
            host.capture_surface(Some(&id), 640, 80)
        );
        assert_eq!(page.unwrap().window_id, id);
        assert!(frame.unwrap().width > 0);
        assert_eq!(host.get_page_info(None).await.unwrap().window_id, id);
        assert!(host
            .capture_screenshot()
            .await
            .unwrap()
            .starts_with(b"\x89PNG"));
    }
}
