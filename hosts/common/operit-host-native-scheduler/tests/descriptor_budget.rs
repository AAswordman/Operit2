#![cfg(unix)]

use operit_host_api::{HostJavaScriptRuntimeStateKind, HostRuntimeTaskSchedulerHost};
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use std::{fs::File, process::Command, rc::Rc, sync::mpsc, time::Duration};

const CHILD_ENV: &str = "OPERIT_SCHEDULER_DESCRIPTOR_BUDGET_CHILD";

/// Exhausts descriptors only in a child so other tests retain their process resource limits.
#[test]
fn execution_pools_start_without_spare_file_descriptors() {
    if std::env::var_os(CHILD_ENV).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "execution_pools_start_without_spare_file_descriptors",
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
    let (sent, received) = mpsc::channel();
    for kind in [
        HostJavaScriptRuntimeStateKind::Execution,
        HostJavaScriptRuntimeStateKind::Compilation,
    ] {
        // The first submission eagerly starts every worker in each pool.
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
    for _ in 0..10 {
        received.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    // Retain EMFILE pressure through startup, timer suspension and completion.
    assert_eq!(
        File::open("/dev/null").unwrap_err().raw_os_error(),
        Some(libc::EMFILE)
    );
    drop(occupied);
}
