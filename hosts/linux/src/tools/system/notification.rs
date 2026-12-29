//! Linux desktop delivery stays independent of the in-app notification receipt.
use operit_host_api::{HostError, HostErrorKind, HostResult, SystemNotificationRequest};
use std::{env, ffi::OsStr, fs, io, os::unix::fs::PermissionsExt, process::Command};

const PROGRAM: &str = "notify-send";

fn launch_error(error: io::Error) -> HostError {
    let mut error = HostError::from(error);
    error.message = match error.kind {
        HostErrorKind::NotFound => "Linux desktop notifications unavailable: notify-send is missing from the service PATH.".into(),
        HostErrorKind::PermissionDenied => "Linux desktop notifications unavailable: the service cannot execute notify-send.".into(),
        _ => format!("Could not start notify-send: {error}"),
    };
    error
}

/// Do not spawn a child on a headless node with no notification command.
/// Check the live service environment so installing the command restores delivery.
fn require_command(path: Option<&OsStr>) -> HostResult<()> {
    let mut unavailable = io::ErrorKind::NotFound;
    for directory in path.into_iter().flat_map(env::split_paths) {
        match fs::metadata(directory.join(PROGRAM)) {
            Ok(entry) if entry.is_file() && entry.permissions().mode() & 0o111 != 0 => return Ok(()),
            Ok(_) => unavailable = io::ErrorKind::PermissionDenied,
            Err(error) => match error.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {}
                io::ErrorKind::PermissionDenied => unavailable = error.kind(),
                _ => return Err(launch_error(error)),
            },
        }
    }
    Err(launch_error(unavailable.into()))
}

pub(super) fn send(request: SystemNotificationRequest) -> HostResult<()> {
    require_command(env::var_os("PATH").as_deref())?;
    let title = if request.title.trim().is_empty() { "Notification" } else { &request.title };
    let output = Command::new(PROGRAM)
        .arg("--")
        .arg(title)
        .arg(&request.message)
        .output()
        .map_err(launch_error)?;
    if output.status.success() { return Ok(()); }
    // A running notification server may go away temporarily. Keep command exit
    // failures distinct from a missing executable or a denied launch.
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(HostError::new(format!("notify-send exited with {}: {}", output.status, stderr.trim())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_service_command_is_not_a_success_or_a_transient_failure() {
        for _ in 0..2 {
            let error = require_command(None).unwrap_err();
            assert_eq!(error.kind, HostErrorKind::NotFound);
            assert!(error.message.contains(PROGRAM));
        }
        assert_eq!(launch_error(io::ErrorKind::PermissionDenied.into()).kind, HostErrorKind::PermissionDenied);
        assert_eq!(launch_error(io::ErrorKind::WouldBlock.into()).kind, HostErrorKind::General);
    }

    #[test]
    fn installation_and_permission_changes_are_seen_without_a_process_restart() {
        let dir = env::temp_dir().join(format!("operit-notify-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = Some(dir.as_os_str());
        let program = dir.join(PROGRAM);
        assert_eq!(require_command(path).unwrap_err().kind, HostErrorKind::NotFound);
        fs::write(&program, b"").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(require_command(path).unwrap_err().kind, HostErrorKind::PermissionDenied);
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        require_command(path).unwrap();
        fs::remove_file(program).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
