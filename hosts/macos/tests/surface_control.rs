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

/// Run explicitly on a logged-in Mac with Accessibility and Screen Recording:
/// cargo test --manifest-path hosts/macos/Cargo.toml --lib --features daemon hosted_ui -- --ignored --nocapture
#[tokio::test]
#[ignore = "opens two temporary AppKit windows and clicks only the covered test window"]
async fn hosted_ui_round_trip() {
    exercise_covered_window(false).await;
}

#[tokio::test]
#[ignore = "uses real AX windows with deliberately stalled preview and capture workers"]
async fn covered_window_with_stalled_capture() {
    exercise_covered_window(true).await;
}

async fn exercise_covered_window(stalled: bool) {
    operit_host_api::setHostLogSink(Arc::new(|tag, message| eprintln!("{tag}: {message}")));
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let directory = std::env::temp_dir().join(format!("operit-mac-ui-test-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let _scratch = Scratch(directory.clone());
    let fixture = directory.join("fixture");
    assert!(Command::new("xcrun")
        .args(["swiftc", "-parse-as-library", "-swift-version", "5",
               "../../tools/tests/fixtures/macos_ui_window.swift", "-o"])
        .arg(&fixture).status().unwrap().success());

    let launch = |args: &[&str]| {
        let mut child = Command::new(&fixture).args(args)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if tx.send(line).is_err() { break; }
            }
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "ready");
        (child, rx)
    };
    let (mut cover, cover_events) = launch(&[]);
    let (mut source, events) = launch(&["--behind", &cover.id().to_string()]);
    let mut host = super::mac_automation_host(directory.clone());
    if stalled {
        let silent = Arc::new(|| {
            let mut command = Command::new("/usr/bin/python3");
            command.args(["-c", "import sys;sys.stdin.read()"]);
            Ok(command)
        });
        host = host.with_window_previews(silent.clone()).with_surface_capture(silent);
    }
    let host = Arc::new(host);
    let start = Instant::now();
    let windows = host.list_windows().await.unwrap();
    let cold = start.elapsed();
    let prefix = format!("{}:", source.id());
    let selected = windows.iter().find(|w| w.window_id.starts_with(&prefix)).unwrap();
    assert!(!selected.is_active);
    let cover_prefix = format!("{}:", cover.id());
    let covering = windows.iter().find(|w| w.window_id.starts_with(&cover_prefix)).unwrap();
    assert_eq!(covering.bounds, selected.bounds);
    // The covering fixture may own foreground focus. Only the covered source
    // must remain inactive throughout every input and acknowledgement.
    let id = &selected.window_id;
    let start = Instant::now();
    let first = host.get_page_info(Some(id)).await.unwrap();
    let preview = start.elapsed();
    let system_keys = first.ui_elements.properties["systemKeys"].as_array().unwrap();
    assert!(system_keys.iter().any(|key| key == "ENTER"));
    assert!(!system_keys.iter().any(|key| key == "BACK"));
    let mut pending = None;
    let before = if stalled {
        let worker = host.clone();
        let target = id.clone();
        pending = Some(tokio::spawn(async move {
            worker.capture_surface(Some(&target), 256, 80).await
        }));
        None
    } else {
        let before = host.capture_surface(Some(id), 256, 80).await.unwrap();
        assert_eq!((before.width, before.source_width), (256, 420));
        let full = host.capture_surface(Some(id), 896, 80).await.unwrap();
        assert_eq!((full.width, full.source_height), (420, before.source_height));
        Some(before)
    };
    let children = &first.ui_elements.children;
    let button = children.iter().find(|n| n.text.as_deref() == Some("Count 0")).unwrap();
    assert!(button.is_clickable);
    let secure = children.iter().find(|n| n.properties.get("subrole").is_some_and(|r| r == "AXSecureTextField")).unwrap();
    assert!(secure.text.is_none() && !secure.properties.contains_key("value"));
    let rect: Vec<f64> = button.bounds.as_ref().unwrap().split(['[', ']', ','])
        .filter_map(|s| s.parse().ok()).collect();
    let tap = UiAction::Tap { x: (rect[0] + rect[2]) / 2., y: (rect[1] + rect[3]) / 2. };
    let mut preview_seen = false;
    let mut cycles = Vec::new();
    let mut selections = Vec::new();
    let mut lists = Vec::new();
    let mut clicks = Vec::new();
    let mut reads = Vec::new();
    for count in 1..=50 {
        let cycle = Instant::now();
        let start = Instant::now();
        host.perform_action(&UiAction::FocusWindow { window_id: Some(id.clone()), close_windows: None }).await.unwrap();
        selections.push(start.elapsed());
        let start = Instant::now();
        let inventory = host.list_windows().await.unwrap();
        lists.push(start.elapsed());
        let current = inventory.iter().find(|w| &w.window_id == id).unwrap();
        assert!(!current.is_active);
        preview_seen |= current.bounds != selected.bounds;
        assert!(current.input_bounds.is_some());
        assert_eq!(current.input_bounds, first.ui_elements.bounds, "cursor input must stay in source coordinates");
        assert!(!inventory.iter().any(|w| w.title == "Operit Window Preview"));
        let start = Instant::now();
        host.perform_action(&tap).await.unwrap();
        let ack = events.recv_timeout(Duration::from_secs(2)).unwrap();
        clicks.push(start.elapsed());
        assert_eq!(ack, format!("count {count} active false"));
        let start = Instant::now();
        let page = host.get_page_info(None).await.unwrap();
        reads.push(start.elapsed());
        cycles.push(cycle.elapsed());
        assert_eq!(&page.window_id, id);
        let expected = format!("Count {count}");
        assert!(page.ui_elements.children.iter().any(|n| n.text.as_ref() == Some(&expected)));
    }
    assert_eq!(preview_seen, !stalled, "only a live preview supplies displayed bounds");
    eprintln!("{} windows, cold list {cold:?}, first read without waiting for preview {preview:?}", windows.len());
    for (name, mut times) in [("select", selections), ("list", lists), ("click + ack", clicks), ("read", reads), ("cycle", cycles)] {
        let first = times[0];
        times.sort();
        eprintln!("{name} first {first:?}, median {:?}, p95 {:?}, max {:?}", times[times.len() / 2], times[(times.len() * 95).div_ceil(100) - 1], times.last().unwrap());
    }
    host.perform_action(&UiAction::SetInputText {
        resource_id: Some("test.input".into()), text: "Operit 验证".into(),
    }).await.unwrap();
    let page = host.get_page_info(None).await.unwrap();
    assert!(page.ui_elements.children.iter().any(|n| n.text.as_deref() == Some("Operit 验证")));
    if let Some(before) = before {
        let image = host.capture_screenshot().await.unwrap();
        let after = host.capture_surface(Some(id), 256, 80).await.unwrap();
        assert_ne!(before.bytes, after.bytes, "shared capture must refresh after input");
        assert_eq!(&image[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(u32::from_be_bytes(image[16..20].try_into().unwrap()), 420);
    } else {
        let failure = pending.unwrap().await.unwrap().err().expect("silent capture must time out");
        assert!(failure.message.contains("capture_surface"));
    }
    let invalid = UiAction::Tap { x: 421., y: 100. };
    assert!(host.perform_action(&invalid).await.unwrap_err().message.contains("outside"));
    assert_eq!(host.get_page_info(None).await.unwrap().window_id, *id);
    assert!(matches!(events.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert!(matches!(cover_events.try_recv(), Err(mpsc::TryRecvError::Empty)));
    host.perform_action(&UiAction::FocusWindow { window_id: None, close_windows: None }).await.unwrap();
    // An abandoned selection cannot redirect input to the desktop.
    assert!(host.perform_action(&tap).await.unwrap_err().message.contains("Select a window"));
    let lease = host.begin_surface_control().await.unwrap();
    host.interact_surface(&lease, Some(id), &[UiSurfaceInput::Action { action: tap }]).await.unwrap();
    assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), "count 51 active false");
    host.end_surface_control(&lease).await.unwrap();
    assert!(matches!(cover_events.try_recv(), Err(mpsc::TryRecvError::Empty)));
    drop(host);
    drop(source.stdin.take());
    drop(cover.stdin.take());
    assert!(source.wait().unwrap().success() && cover.wait().unwrap().success());

}

/// Concurrent readers share one in-flight scan. Later polls and input invalidate it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_window_scans_remain_fresh_after_input() {
    let provider = r#"
import sys,json,time
assert json.loads(sys.stdin.readline())['operation']=='surface_worker'
n=0
for line in sys.stdin:
 r=json.loads(line)
 if r['operation']=='list_windows':
  n+=1;time.sleep(.08)
  v=[dict(windowId=str(n),title='fixture',packageName='fixture',isActive=False,isFocused=False,isMinimized=False)]
 else:v={}
 print(json.dumps(dict(result=v)),flush=True)
"#;
    let host = Arc::new(ScriptUiAutomationHost::from_command(Arc::new(move || {
        let mut cmd=Command::new("/usr/bin/python3");
        cmd.args(["-u","-c",provider]);Ok(cmd)
    })));
    let mut tasks=Vec::new();
    for _ in 0..16 {
        let host=host.clone();
        tasks.push(tokio::spawn(async move {host.list_windows().await.unwrap()[0].window_id.clone()}));
    }
    let mut scans=std::collections::HashSet::new();
    for task in tasks {scans.insert(task.await.unwrap());}
    assert!(scans.len() <= 2, "queued readers triggered {} native scans", scans.len());
    let fresh=host.list_windows().await.unwrap()[0].window_id.parse::<usize>().unwrap();
    assert!(fresh > scans.iter().map(|v| v.parse::<usize>().unwrap()).max().unwrap());
    host.perform_action(&UiAction::Tap{x:1.,y:2.}).await.unwrap();
    let after=host.list_windows().await.unwrap()[0].window_id.parse::<usize>().unwrap();
    assert!(after > fresh);
}

/// The renderer never sends a first frame. Neither selection nor input may wait for it.
#[tokio::test]
async fn stalled_preview_does_not_block_or_redirect_actions() {
    let provider = r#"
import sys,json
assert json.loads(sys.stdin.readline())['operation']=='surface_worker'
taps=[]
for line in sys.stdin:
    r=json.loads(line)
    op,p=r['operation'],r['parameters']
    if op=='capture_screenshot':
        assert p['window_id'] in ['a','b']
        print(json.dumps(dict(result=dict(pngBase64='iVBORw0KGgo='))),flush=True)
        continue
    assert p['hosted_window']
    source=p['window_id']
    result={}
    if op=='tap': taps.append(source)
    elif op=='get_page_info':
        result=dict(windowId=source,packageName='fixture',activityName=','.join(taps),
                    uiElements=dict(isClickable=False,children=[]),scope='window',truncated=False)
    else: assert op=='focus_window'
    print(json.dumps(dict(result=result)),flush=True)
"#;
    let host = ScriptUiAutomationHost::from_command(Arc::new(move || {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-u", "-c", provider]);
        Ok(command)
    })).with_window_previews(Arc::new(|| {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-c", "import sys;sys.stdin.read()"]);
        Ok(command)
    }));
    let start = std::time::Instant::now();
    for id in ["a", "b"] {
        host.perform_action(&UiAction::FocusWindow {
            window_id: Some(id.into()), close_windows: None,
        }).await.unwrap();
        assert_eq!(host.get_page_info(Some(id)).await.unwrap().window_id, id);
        assert_eq!(host.capture_screenshot().await.unwrap().len(), 8);
        host.perform_action(&UiAction::Tap { x: 1., y: 2. }).await.unwrap();
    }
    assert_eq!(host.get_page_info(None).await.unwrap().activity_name, "a,b");
    host.perform_action(&UiAction::FocusWindow { window_id: None, close_windows: None }).await.unwrap();
    eprintln!("Stalled preview, two targets and release: {:?}", start.elapsed());
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

/// A failed renderer must not poison a valid selection. A clean close after
/// readiness must still block input until the user selects another window.
#[tokio::test]
async fn failed_preview_and_user_close_have_distinct_input_semantics() {
    let provider = r#"
import sys, json
assert json.loads(sys.stdin.readline())['operation']=='surface_worker'
for line in sys.stdin:
    request=json.loads(line)
    if request['operation']=='tap':
        assert request['parameters']['window_id']=='failed'
    print('{"result":{}}',flush=True)
"#;
    let preview = r#"
import sys,json
target=json.loads(sys.stdin.readline())['parameters']['window_id']
print(json.dumps(dict(ready=target=='closed')),flush=True)
sys.exit(0 if target=='closed' else 1)
"#;
    let command = |code: &'static str| {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-u", "-c", code]);
        Ok(command)
    };
    let host = ScriptUiAutomationHost::from_command(Arc::new(move || command(provider)))
        .with_window_previews(Arc::new(move || command(preview)));
    let tap = UiAction::Tap { x: 1., y: 1. };
    for id in ["failed", "closed", "failed"] {
        host.perform_action(&UiAction::FocusWindow {
            window_id: Some(id.into()), close_windows: None,
        }).await.unwrap();
        // Both test renderers exit immediately after their only reply.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let result = host.perform_action(&tap).await;
        if id == "closed" {
            assert!(result.unwrap_err().message.contains("preview was closed"));
        } else {
            result.unwrap();
        }
    }
}

/// A lost read can restart its own worker once. A denied read is definitive.
#[tokio::test]
async fn exact_window_capture_recovers_once_without_replaying_a_denial() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let starts = Arc::new(AtomicUsize::new(0));
    let counter = starts.clone();
    let host = ScriptUiAutomationHost::from_command(Arc::new(move || {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-u", "-c", r#"
import json,sys,time
assert json.loads(sys.stdin.readline())["operation"] == "surface_worker"
for line in sys.stdin:
    request = json.loads(line)
    assert request["operation"] == "capture_surface"
    assert request["parameters"]["target_window_id"] == "test:1"
    if sys.argv[1] == "0":
        time.sleep(10)
    if sys.argv[1] == "1":
        print(json.dumps(dict(result=dict(width=50,height=30,sourceWidth=100,sourceHeight=60,jpegBase64="/9j/"))),flush=True)
        sys.argv[1] = "denied"
    else:
        print(json.dumps(dict(error="permission denied")),flush=True)
"#]).arg(counter.fetch_add(1, Ordering::SeqCst).to_string());
        Ok(command)
    }));
    let image = host.capture_surface(Some("test:1"), 50, 80).await.unwrap();
    assert_eq!((image.width, image.source_width), (50, 100));
    let denied = host.capture_surface(Some("test:1"), 50, 80).await.err().unwrap();
    assert_eq!(denied.message, "permission denied");
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

/// Only the matching renderer may serve a selected-window screenshot.
/// The ordinary worker intentionally cannot capture a screenshot.
#[tokio::test]
async fn selected_preview_reuses_its_frame_pipe_across_reads() {
    let provider = r#"
import sys,json
assert json.loads(sys.stdin.readline())['operation']=='surface_worker'
for line in sys.stdin:
    assert json.loads(line)['operation']=='focus_window'
    print('{"result":{}}',flush=True)
"#;
    let preview = r#"
import sys,json
params=json.loads(sys.stdin.readline())['parameters']
target=params['window_id']
assert params['share_frames']
if target=='b':
    import time
    time.sleep(.85)  # Cold startup before the renderer can write any reply.
print('{"startingStream":true}',flush=True)
print('{"ready":true,"frames":true}',flush=True)
for line in sys.stdin:
    request=json.loads(line)
    assert request['operation']=='capture_screenshot'
    assert request['parameters']['window_id']==target
    print('{"result":{"pngBase64":"iVBORw0KGgo="}}',flush=True)
"#;
    let host = ScriptUiAutomationHost::from_command(Arc::new(move || {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-u", "-c", provider]);
        Ok(command)
    })).with_shared_window_previews(Arc::new(move || {
        let mut command = Command::new("/usr/bin/python3");
        command.args(["-u", "-c", preview]);
        Ok(command)
    }));
    for id in ["a", "b", "a"] {
        host.perform_action(&UiAction::FocusWindow { window_id: Some(id.into()), close_windows: None }).await.unwrap();
        for _ in 0..3 { assert_eq!(host.capture_screenshot().await.unwrap().len(), 8); }
    }
    host.perform_action(&UiAction::FocusWindow { window_id: None, close_windows: None }).await.unwrap();
}

/// Opt in with OPERIT_TEST_WINDOW_ID set to a visible background window.
/// Only reads frames locally. No input, network connection or saved pixels.
#[tokio::test]
#[ignore = "requires an authorized macOS window and hardware H.264 encoder"]
async fn remote_viewers_survive_preview_handoff() {
    operit_host_api::setHostLogSink(Arc::new(|tag, message| eprintln!("{tag}: {message}")));
    use operit_host_api::UiAutomation::{UiVideoConfig, UiVideoFeedback};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    let id = std::env::var("OPERIT_TEST_WINDOW_ID").unwrap();
    let directory = std::env::temp_dir().join(format!("operit-video-test-{}", std::process::id()));
    let host = super::mac_automation_host(directory.clone());
    let windows = host.list_windows().await.unwrap();
    let source = windows.iter().find(|w| w.window_id == id).unwrap();
    assert!(!source.is_active);
    let config = UiVideoConfig { max_width: 640, fps: 30, bitrate_kbps: 2000 };
    let feedback = UiVideoFeedback {
        acknowledged_sequence: 0, request_key_frame: true, discard_pending: false,
        paused: false, fps: config.fps, bitrate_kbps: config.bitrate_kbps,
    };
    let mut viewers = Vec::new();
    for _ in 0..4 {
        let session = host.open_surface_video(Some(&id), &config).await.unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let received = count.clone();
        host.start_surface_video(&session.session_id, Arc::new(move |result| {
            let Ok(batch) = result else { return Box::pin(async { false }) };
            let frames = batch.packets.iter().filter(|p| !p.data.is_empty()).count();
            received.fetch_add(frames, Ordering::Relaxed);
            Box::pin(async { true })
        })).await.unwrap();
        host.update_surface_video(&session.session_id, &feedback).await.unwrap();
        viewers.push((session.session_id, count));
    }
    assert!(host.open_surface_video(Some(&id), &config).await.is_err());
    for round in 0..10 {
        // Live viewers send feedback before the native idle deadline.
        for (session, count) in &viewers {
            host.update_surface_video(session, &UiVideoFeedback {
                acknowledged_sequence: count.load(Ordering::Relaxed) as u64,
                request_key_frame: false, ..feedback
            }).await.unwrap();
        }
        let before: Vec<_> = viewers.iter().map(|(_, n)| n.load(Ordering::Relaxed)).collect();
        let read = Instant::now();
        let still = host.capture_surface(Some(&id), 320, 60).await.unwrap();
        let still_time = read.elapsed();
        let start = Instant::now();
        host.perform_action(&UiAction::FocusWindow { window_id: Some(id.clone()), close_windows: None }).await.unwrap();
        let preview = host.capture_surface(Some(&id), 320, 60).await.unwrap();
        assert_eq!(still.source_width, preview.source_width);
        assert!(!preview.bytes.is_empty());
        let inventory = host.list_windows().await.unwrap();
        let current = inventory.iter().find(|w| w.window_id == id).unwrap();
        assert_ne!(current.bounds, source.bounds, "expected a live preview, not a still fallback");
        assert!(!current.is_active);
        host.perform_action(&UiAction::FocusWindow { window_id: None, close_windows: None }).await.unwrap();
        let counts: Vec<_> = viewers.iter().zip(before).map(|((_, n), old)| n.load(Ordering::Relaxed) - old).collect();
        eprintln!("handoff {round}, still {still_time:?}, preview + verify {:?}, video frames {counts:?}", start.elapsed());
        assert!(counts.iter().all(|&n| n > 0));
        if round == 5 {
            // Later handoffs check that closing every remote viewer leaves
            // both the standalone still worker and the next preview usable.
            let closing = Instant::now();
            for (session, _) in viewers.drain(..) { host.close_surface_video(&session).await.unwrap(); }
            eprintln!("closed remaining three viewers in {:?}", closing.elapsed());
        }
        if round == 1 {
            host.close_surface_video(&viewers.remove(0).0).await.unwrap();
            let replacement = host.open_surface_video(Some(&id), &config).await.unwrap();
            host.close_surface_video(&replacement.session_id).await.unwrap();
        }
    }
    drop(host);
    std::fs::remove_dir_all(directory).unwrap();
}
