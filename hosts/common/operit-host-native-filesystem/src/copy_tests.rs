use super::*;

/// Creates the same copy policy selected by the OpenHarmony file host.
fn content_host() -> PosixFileSystemHost {
    PosixFileSystemHost::new().withCopyPermissions(FileCopyPermissions::OnCreate)
}

/// Copies nested binary files and empty directories without loading the tree into memory.
#[test]
fn recursive_content_copy_preserves_bytes_and_truncates_existing_files() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    fs::create_dir_all(source.join("nested/empty")).unwrap();
    fs::create_dir_all(destination.join("nested")).unwrap();
    let bytes: Vec<_> = (0..1_048_777).map(|index| (index % 251) as u8).collect();
    fs::write(source.join("nested/数据库.sqlite"), &bytes).unwrap();
    fs::write(source.join("small.txt"), b"short").unwrap();
    fs::write(destination.join("small.txt"), b"longer previous contents").unwrap();

    content_host()
        .copyFile(
            source.to_str().unwrap(),
            destination.to_str().unwrap(),
            true,
        )
        .unwrap();

    assert_eq!(
        fs::read(destination.join("nested/数据库.sqlite")).unwrap(),
        bytes
    );
    assert_eq!(
        fs::read(source.join("nested/数据库.sqlite")).unwrap(),
        bytes
    );
    assert_eq!(fs::read(destination.join("small.txt")).unwrap(), b"short");
    assert!(destination.join("nested/empty").is_dir());
}

/// Retains existing destination permissions while creating executable files with their source mode.
#[cfg(unix)]
#[test]
fn creation_policy_keeps_existing_permissions_and_new_executable_modes() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    let executable = directory.path().join("new-executable");
    fs::write(&source, b"executable bytes").unwrap();
    fs::write(&destination, b"previous").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o600)).unwrap();

    content_host()
        .copyFile(
            source.to_str().unwrap(),
            destination.to_str().unwrap(),
            false,
        )
        .unwrap();
    assert_eq!(
        fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
        0o600
    );
    content_host()
        .copyFile(
            source.to_str().unwrap(),
            executable.to_str().unwrap(),
            false,
        )
        .unwrap();
    assert_eq!(
        fs::metadata(&executable).unwrap().permissions().mode() & 0o777,
        0o700
    );

    PosixFileSystemHost::new()
        .copyFile(
            source.to_str().unwrap(),
            destination.to_str().unwrap(),
            false,
        )
        .unwrap();
    assert_eq!(
        fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

/// Rejects invalid copy requests and preserves permission-denied errors with transfer context.
#[test]
fn content_copy_propagates_errors_without_deleting_source_files() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    fs::create_dir(&source).unwrap();
    let host = content_host();
    assert!(host
        .copyFile(
            source.to_str().unwrap(),
            destination.to_str().unwrap(),
            false
        )
        .is_err());
    assert!(!destination.exists());
    fs::write(source.join("file"), b"original").unwrap();
    fs::create_dir_all(destination.join("file")).unwrap();
    let error = host
        .copyFile(
            source.to_str().unwrap(),
            destination.to_str().unwrap(),
            true,
        )
        .unwrap_err();
    assert!(error.message.starts_with("Copy file "));
    assert!(error.message.contains("source"));
    assert!(error.message.contains("destination"));
    assert_eq!(fs::read(source.join("file")).unwrap(), b"original");
}

/// Reproduces EPERM at fchmod while leaving ordinary directory and file writes available.
#[cfg(target_os = "linux")]
#[test]
fn authorized_content_copy_works_when_chmod_is_denied() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    fs::create_dir_all(source.join("nested")).unwrap();
    fs::write(source.join("database.sqlite"), b"SQLite format 3\0backup").unwrap();
    fs::write(source.join("nested/file"), b"workspace contents").unwrap();

    deny_fchmod();

    let direct = fs::copy(
        source.join("database.sqlite"),
        directory.path().join("old-copy"),
    )
    .unwrap_err();
    assert_eq!(direct.raw_os_error(), Some(libc::EPERM));
    let error = PosixFileSystemHost::new()
        .copyFile(
            source.join("database.sqlite").to_str().unwrap(),
            directory.path().join("default-copy").to_str().unwrap(),
            false,
        )
        .unwrap_err();
    assert_eq!(
        error.kind,
        operit_host_contract::HostErrorKind::PermissionDenied
    );

    let host = content_host();
    host.copyFile(
        source.to_str().unwrap(),
        destination.to_str().unwrap(),
        true,
    )
    .unwrap();
    assert_eq!(
        fs::read(destination.join("database.sqlite")).unwrap(),
        b"SQLite format 3\0backup"
    );
    assert_eq!(
        fs::read(destination.join("nested/file")).unwrap(),
        b"workspace contents"
    );
    host.moveFile(
        destination.join("database.sqlite").to_str().unwrap(),
        destination.join("restored.sqlite").to_str().unwrap(),
    )
    .unwrap();
    assert_eq!(
        fs::read(destination.join("restored.sqlite")).unwrap(),
        b"SQLite format 3\0backup"
    );
    host.deleteFile(destination.to_str().unwrap(), true)
        .unwrap();
    assert!(!destination.exists());
    assert!(source.join("database.sqlite").is_file());
}

/// Installs a thread-local kernel filter so the production copy path receives a real EPERM.
#[cfg(target_os = "linux")]
fn deny_fchmod() {
    let mut instructions = [
        libc::sock_filter {
            code: (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16,
            jt: 0,
            jf: 0,
            k: 0,
        },
        libc::sock_filter {
            code: (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16,
            jt: 0,
            jf: 1,
            k: libc::SYS_fchmod as u32,
        },
        libc::sock_filter {
            code: (libc::BPF_RET | libc::BPF_K) as u16,
            jt: 0,
            jf: 0,
            k: libc::SECCOMP_RET_ERRNO | libc::EPERM as u32,
        },
        libc::sock_filter {
            code: (libc::BPF_RET | libc::BPF_K) as u16,
            jt: 0,
            jf: 0,
            k: libc::SECCOMP_RET_ALLOW,
        },
    ];
    let filter = libc::sock_fprog {
        len: instructions.len() as u16,
        filter: instructions.as_mut_ptr(),
    };
    // The kernel copies this program before returning; the filter applies only to this test thread.
    unsafe {
        assert_eq!(
            libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0),
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        assert_eq!(
            libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &filter),
            0,
            "{}",
            std::io::Error::last_os_error()
        );
    }
}
