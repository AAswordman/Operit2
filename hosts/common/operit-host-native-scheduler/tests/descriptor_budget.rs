#![cfg(unix)]

use operit_host_api::{HostJavaScriptRuntimeStateKind, HostRuntimeTaskSchedulerHost};
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use std::{fs::File, process::Command, rc::Rc, sync::mpsc, time::Duration};

const CHILD_ENV: &str = "OPERIT_SCHEDULER_DESCRIPTOR_BUDGET_CHILD";

/// Exhausts descriptors only in a child so other tests retain their process resource limits.
#[test]
fn shared_executor_recovers_initialization_and_reuses_drivers_at_emfile() {
    if std::env::var_os(CHILD_ENV).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "shared_executor_recovers_initialization_and_reuses_drivers_at_emfile",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let mut limit = std::mem::MaybeUninit::<libc::rlimit>::uninit();
    assert_eq!(
        unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, limit.as_mut_ptr()) },
        0
    );
    let mut limit = unsafe { limit.assume_init() };
    limit.rlim_cur = limit.rlim_cur.min(128);
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);
    let mut occupied = Vec::new();
    loop {
        match File::open("/dev/null") {
            Ok(file) => occupied.push(file),
            Err(error) => {
                assert_eq!(error.raw_os_error(), Some(libc::EMFILE));
                break;
            }
        }
    }

    // Reproduce the old pool's failure at the same resource boundary.
    let error = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::EMFILE));

    let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
    assert!(scheduler
        .scheduleNetworkAsyncTask("initial-pressure", Box::new(|| Box::pin(async {})))
        .is_err());
    drop(occupied);
    // A failed first construction must not poison the shared Host executor.
    let (initialized, ready) = mpsc::channel();
    scheduler
        .scheduleNetworkAsyncTask(
            "recovered-driver",
            Box::new(move || {
                Box::pin(async move {
                    initialized.send(()).unwrap();
                })
            }),
        )
        .unwrap();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut occupied = Vec::new();
    while let Ok(file) = File::open("/dev/null") {
        occupied.push(file);
    }
    assert_eq!(
        File::open("/dev/null").unwrap_err().raw_os_error(),
        Some(libc::EMFILE)
    );
    let (sent, received) = mpsc::channel();
    for kind in [
        HostJavaScriptRuntimeStateKind::Execution,
        HostJavaScriptRuntimeStateKind::Compilation,
    ] {
        // New execution constraints must reuse the initialized driver, even at EMFILE.
        for _ in 0..4 {
            let sent = sent.clone();
            scheduler
                .scheduleJavaScriptStateTask(
                    "descriptor-budget",
                    kind,
                    Box::new(move || {
                        Box::pin(async move {
                            let local = Rc::new(std::thread::current().id());
                            scheduler.waitForHostRuntimeDelay(1).await.unwrap();
                            assert_eq!(*local, std::thread::current().id());
                            sent.send(()).unwrap();
                        })
                    }),
                )
                .unwrap();
        }
    }
    let owner = sent.clone();
    scheduler
        .scheduleOwnerTask(
            "descriptor-budget-owner",
            Box::new(move || owner.send(()).unwrap()),
        )
        .unwrap();
    let network = sent.clone();
    scheduler
        .scheduleNetworkAsyncTask(
            "existing-network-driver",
            Box::new(move || {
                Box::pin(async move {
                    scheduler.waitForHostRuntimeDelay(1).await.unwrap();
                    network.send(()).unwrap();
                })
            }),
        )
        .unwrap();
    scheduler
        .scheduleServiceTask(
            "descriptor-budget-service",
            Box::new(move || sent.send(()).unwrap()),
        )
        .unwrap();
    assert_eq!(
        scheduler
            .runPlatformTask("descriptor-budget-platform", || Ok(42))
            .unwrap(),
        42
    );
    for _ in 0..11 {
        received.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    // Retain EMFILE pressure through startup, timer suspension and completion.
    assert_eq!(
        File::open("/dev/null").unwrap_err().raw_os_error(),
        Some(libc::EMFILE)
    );
    drop(occupied);
}
