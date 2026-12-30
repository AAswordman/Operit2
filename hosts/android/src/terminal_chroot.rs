//! Enters the guest with the identity selected by the native terminal policy.

use operit_host_api::{HostError, HostResult};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub(crate) struct ChrootLaunch {
    #[serde(default)]
    pub retainRoot: bool,
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
    pub home: String,
    pub directory: String,
    pub prompt: String,
    pub script: Option<String>,
    #[serde(default)]
    pub environment: Vec<(String, String)>,
}

impl ChrootLaunch {
    /// Rejects privileged identities and malformed directories before any namespace changes.
    fn validate(&self) -> HostResult<()> {
        if self.uid % 100_000 < 10_000 || self.gid != self.uid || self.groups.contains(&0) {
            return Err(HostError::new(
                "Chroot requires the original Android app UID/GID and groups",
            ));
        }
        for path in [&self.home, &self.directory] {
            if !path.starts_with('/') || path.as_bytes().contains(&0) {
                return Err(HostError::new(
                    "Chroot home and working directory must be absolute",
                ));
            }
        }
        for (name, value) in &self.environment {
            if name.is_empty()
                || !name
                    .bytes()
                    .enumerate()
                    .all(|(index, byte)| byte == b'_' || byte.is_ascii_alphabetic() || (index > 0 && byte.is_ascii_digit()))
                || value.as_bytes().contains(&0)
            {
                return Err(HostError::new("Chroot environment contains an invalid variable"));
            }
        }
        Ok(())
    }
}

/// Captures the app's real credentials before the root transport is started.
#[cfg(target_os = "android")]
pub(crate) fn launch(
    home: String,
    directory: String,
    prompt: String,
    script: Option<String>,
    environment: Vec<(String, String)>,
) -> HostResult<ChrootLaunch> {
    let mut groups =
        vec![
            0;
            unsafe { libc::getgroups(0, std::ptr::null_mut()) }
                .try_into()
                .map_err(|_| HostError::new("Cannot measure Android app supplementary groups"))?
        ];
    let count = unsafe { libc::getgroups(groups.len() as i32, groups.as_mut_ptr()) };
    if count < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    groups.truncate(count as usize);
    let launch = ChrootLaunch {
        retainRoot: false,
        uid: unsafe { libc::getuid() },
        gid: unsafe { libc::getgid() },
        groups,
        home,
        directory,
        prompt,
        script,
        environment,
    };
    launch.validate()?;
    Ok(launch)
}

/// Refuses chroot launches without Android app credentials.
#[cfg(not(target_os = "android"))]
pub(crate) fn launch(
    _home: String,
    _directory: String,
    _prompt: String,
    _script: Option<String>,
    _environment: Vec<(String, String)>,
) -> HostResult<ChrootLaunch> {
    Err(HostError::new(
        "Android chroot requires Android app credentials",
    ))
}

/// Keeps Android runtime descriptors out of the guest while preserving terminal I/O.
#[cfg(target_os = "android")]
fn sealGuestDescriptors() -> HostResult<()> {
    for entry in std::fs::read_dir("/proc/self/fd")? {
        let name = entry?.file_name();
        let Some(fd) = name.to_str().and_then(|name| name.parse::<i32>().ok()) else {
            continue;
        };
        if fd >= 3 && unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::EBADF) {
                return Err(error.into());
            }
        }
    }
    Ok(())
}

/// Enter the private rootfs before launching the selected guest shell.
#[cfg(target_os = "android")]
pub fn enter(rootfs: &str, request: &str) -> HostResult<()> {
    use std::ffi::CString;
    let launch: ChrootLaunch =
        serde_json::from_str(request).map_err(|error| HostError::new(error.to_string()))?;
    launch.validate()?;
    if !rootfs.starts_with('/') || rootfs == "/" {
        return Err(HostError::new(
            "Chroot requires a dedicated absolute rootfs",
        ));
    }
    let encode = |text: &str| CString::new(text).map_err(|error| HostError::new(error.to_string()));
    let rootfs = encode(rootfs)?;
    let mut arguments = vec![
        "/bin/bash".into(),
        "--noprofile".into(),
        "--norc".into(),
        "-c".into(),
        "cd -- \"$1\" || exit; shift; exec /bin/bash --noprofile --norc \"$@\"".into(),
        "operit-chroot".into(),
        launch.directory,
    ];
    let pager = launch.script.is_some().then(|| String::from("GIT_PAGER=cat"));
    match launch.script {
        Some(script) => arguments.extend(["-c".into(), script]),
        None => arguments.push("-i".into()),
    }
    let arguments = arguments
        .iter()
        .map(|text| encode(text))
        .collect::<HostResult<Vec<_>>>()?;
    let mut environment = vec![
        format!("HOME={}", launch.home),
        "TERM=xterm-256color".into(),
        "LANG=C.UTF-8".into(),
        "PS1=$PWD $ ".into(),
        if launch.retainRoot {
            // Linux tools stay first; Android scripts can resolve getprop/cmd/am as well.
            "PATH=/run/operit/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/system/bin:/system/xbin:/vendor/bin".into()
        } else {
            "PATH=/run/operit/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/system/bin:/system/xbin".into()
        },
        format!("PROMPT_COMMAND={}", launch.prompt),
    ];
    if let Some(pager) = pager {
        environment.push(pager);
    }
    for (name, value) in launch.environment {
        let prefix = format!("{name}=");
        environment.retain(|entry| !entry.starts_with(&prefix));
        environment.push(format!("{prefix}{value}"));
    }
    if launch.retainRoot {
        for name in ["ANDROID_ROOT", "ANDROID_DATA", "ANDROID_ART_ROOT", "ANDROID_I18N_ROOT",
            "ANDROID_TZDATA_ROOT", "BOOTCLASSPATH", "DEX2OATBOOTCLASSPATH"] {
            if let Ok(value) = std::env::var(name) {
                environment.push(format!("{name}={value}"));
            }
        }
    }
    let environment = environment
        .iter()
        .map(|text| encode(text))
        .collect::<HostResult<Vec<_>>>()?;
    let argv = arguments
        .iter()
        .map(|text| text.as_ptr())
        .chain(std::iter::once(std::ptr::null()))
        .collect::<Vec<_>>();
    let envp = environment
        .iter()
        .map(|text| text.as_ptr())
        .chain(std::iter::once(std::ptr::null()))
        .collect::<Vec<_>>();
    // Only a full-access launch may retain the already authorized root transport.
    unsafe {
        if libc::geteuid() != 0 {
            return Err(HostError::new("Chroot bootstrap requires Root"));
        }
        sealGuestDescriptors()?;
        if libc::chroot(rootfs.as_ptr()) != 0
            || libc::chdir(c"/".as_ptr()) != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        if launch.retainRoot {
            libc::execve(arguments[0].as_ptr(), argv.as_ptr(), envp.as_ptr());
            return Err(std::io::Error::last_os_error().into());
        }
        if libc::prctl(libc::PR_SET_KEEPCAPS, 0, 0, 0, 0) != 0
            || libc::setgroups(launch.groups.len(), launch.groups.as_ptr()) != 0
            || libc::setresgid(launch.gid, launch.gid, launch.gid) != 0
            || libc::setresuid(launch.uid, launch.uid, launch.uid) != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        if libc::getuid() != launch.uid
            || libc::geteuid() != launch.uid
            || libc::getgid() != launch.gid
            || libc::getegid() != launch.gid
        {
            return Err(HostError::new("Chroot app identity verification failed"));
        }
        // Clear capabilities explicitly even if the root transport changed securebits.
        #[repr(C)]
        struct CapabilityHeader {
            version: u32,
            pid: i32,
        }
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct CapabilityData {
            effective: u32,
            permitted: u32,
            inheritable: u32,
        }
        let header = CapabilityHeader {
            version: 0x2008_0522,
            pid: 0,
        };
        let capabilities = [CapabilityData {
            effective: 0,
            permitted: 0,
            inheritable: 0,
        }; 2];
        if libc::syscall(
            libc::SYS_capset,
            &header as *const CapabilityHeader,
            capabilities.as_ptr(),
        ) != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        libc::execve(arguments[0].as_ptr(), argv.as_ptr(), envp.as_ptr());
    }
    Err(std::io::Error::last_os_error().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Root, shell and foreign primary groups must never become default guest credentials.
    #[test]
    fn validates_app_identity_and_preserves_supplementary_access() {
        let mut launch = ChrootLaunch {
            retainRoot: false,
            uid: 10347,
            gid: 10347,
            groups: vec![3003, 50347],
            home: "/data/user/0/app.operit/files/home".into(),
            directory: "/workspace".into(),
            prompt: String::new(),
            script: None,
            environment: Vec::new(),
        };
        assert!(launch.validate().is_ok());
        for uid in [0, 2000, 1000, 100_000] {
            launch.uid = uid;
            launch.gid = uid;
            assert!(launch.validate().is_err());
        }
        launch.uid = 110347;
        launch.gid = 110347;
        assert!(launch.validate().is_ok());
        launch.groups.push(0);
        assert!(launch.validate().is_err());
    }
}
