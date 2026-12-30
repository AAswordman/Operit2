//! Private chroot mounts. Only the bootstrap's SELinux domain touches /dev/fuse.

use jni::objects::{JClass, JString};
use jni::JNIEnv;
use std::ffi::CString;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

/// Pins each component without following links in the guest's writable rootfs.
unsafe fn mount_point(root: &CString, target: &str) -> io::Result<OwnedFd> {
    let flags = libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_RDONLY;
    let raw = libc::open(root.as_ptr(), flags);
    if raw < 0 { return Err(io::Error::last_os_error()); }
    let mut dir = OwnedFd::from_raw_fd(raw);
    for part in target[1..].split('/') {
        if matches!(part, "" | "." | "..") { return Err(io::ErrorKind::InvalidInput.into()); }
        let name = CString::new(part)?;
        if libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o755) != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::EEXIST) { return Err(error); }
        }
        let next = libc::openat(dir.as_raw_fd(), name.as_ptr(), flags);
        if next < 0 { return Err(io::Error::last_os_error()); }
        dir = OwnedFd::from_raw_fd(next);
    }
    Ok(dir)
}

/// Binds host directories directly and uses a private FUSE superblock only for document grants.
#[no_mangle]
pub unsafe extern "system" fn Java_app_operit_AndroidChrootProcess_mountDirectory(
    mut env: JNIEnv, _class: JClass, root: JString, target: JString, uid: i32, source: JString, socket: i32,
) {
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let root = CString::new(String::from(env.get_string(&root)?))?;
        let target = String::from(env.get_string(&target)?);
        if libc::geteuid() != 0 || uid % 100_000 < 10_000 || !target.starts_with('/') {
            return Err("Invalid chroot mount identity or target".into());
        }
        let dir = mount_point(&root, &target)?;
        let path = CString::new(format!("/proc/self/fd/{}", dir.as_raw_fd()))?;
        if !source.is_null() {
            let source = std::fs::canonicalize(String::from(env.get_string(&source)?))?;
            if source.parent().is_none() { return Err("Cannot bind the host root".into()); }
            let source = CString::new(source.as_os_str().as_encoded_bytes())?;
            let raw = libc::open(source.as_ptr(), libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW);
            if raw < 0 { return Err(io::Error::last_os_error().into()); }
            let pinned = OwnedFd::from_raw_fd(raw);
            let from = CString::new(format!("/proc/self/fd/{}", pinned.as_raw_fd()))?;
            if libc::mount(from.as_ptr(), path.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()) != 0 {
                return Err(io::Error::last_os_error().into());
            }
            return Ok(());
        }
        let device = std::fs::OpenOptions::new().read(true).write(true).open("/dev/fuse")
            .map_err(|error| format!("open /dev/fuse: {error}"))?;
        let fd = device.as_raw_fd();
        let options = CString::new(format!("fd={fd},rootmode=40000,user_id={uid},group_id={uid},default_permissions,max_read=65536"))?;
        if libc::mount(c"operit".as_ptr(), path.as_ptr(), c"fuse".as_ptr(),
            libc::MS_NODEV | libc::MS_NOSUID, options.as_ptr().cast()) != 0 {
            return Err(format!("mount /dev/fuse: {}", io::Error::last_os_error()).into());
        }
        start_relay(fd, socket, uid as u32)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/io/IOException", error.to_string());
    }
}

/// Report readiness only after the kernel accepts the INIT reply from the app.
unsafe fn start_relay(device: RawFd, socket: RawFd, uid: u32) -> io::Result<()> {
    let mut pipe = [-1; 2];
    if libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) != 0 { return Err(io::Error::last_os_error()); }
    let mut reader = std::fs::File::from_raw_fd(pipe[0]);
    let writer = OwnedFd::from_raw_fd(pipe[1]);
    let mut close = Vec::new();
    for entry in std::fs::read_dir("/proc/self/fd")? {
        if let Ok(fd) = entry?.file_name().to_string_lossy().parse::<i32>() {
            if ![device, socket, pipe[1]].contains(&fd) { close.push(fd); }
        }
    }
    let parent = libc::getpid();
    let mut buffer = vec![0u8; 131072];
    match libc::fork() {
        -1 => return Err(io::Error::last_os_error()),
        0 => {
            // Never re-enter ART or allocate after fork. Discard the PTY and all runtime descriptors.
            for &fd in &close { libc::syscall(libc::SYS_close, fd); }
            let status = if libc::setgroups(0, std::ptr::null()) != 0
                || libc::setresgid(uid, uid, uid) != 0 || libc::setresuid(uid, uid, uid) != 0
                || libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) != 0 {
                *libc::__errno()
            } else if libc::getppid() != parent { libc::EPIPE }
            else { exchange(device, socket, &mut buffer, true) };
            libc::write(pipe[1], (&status as *const i32).cast(), 4);
            libc::close(pipe[1]);
            if status == 0 {
                while exchange(device, socket, &mut buffer, false) == 0 {}
            }
            libc::_exit(0);
        }
        _ => drop(writer),
    }
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    match i32::from_ne_bytes(bytes) {
        0 => Ok(()),
        errno => Err(io::Error::from_raw_os_error(errno)),
    }
}

/// Relay one kernel record over the stream and issue exactly one device write per reply.
unsafe fn exchange(device: RawFd, socket: RawFd, buffer: &mut [u8], init: bool) -> i32 {
    let ptr = buffer.as_mut_ptr();
    let size = libc::read(device, ptr.cast(), buffer.len());
    if size < 0 { return *libc::__errno(); }
    if size < 40 { return libc::EPROTO; }
    let opcode = ptr.add(4).cast::<u32>().read_unaligned();
    if init != (opcode == 26) { return libc::EPROTO; }
    let unique = ptr.add(8).cast::<u64>().read_unaligned();
    let mut sent = 0;
    while sent < size {
        let n = libc::send(socket, ptr.offset(sent).cast(), (size - sent) as usize, libc::MSG_NOSIGNAL);
        if n <= 0 { return libc::EPIPE; }
        sent += n;
    }
    if matches!(opcode, 2 | 42) { return 0; } // FORGET, BATCH_FORGET
    if opcode == 38 { return libc::ENODEV; } // DESTROY
    if libc::recv(socket, ptr.cast(), 16, libc::MSG_WAITALL) != 16 { return libc::EPIPE; }
    let length = ptr.cast::<u32>().read_unaligned() as usize;
    if !(16..=buffer.len()).contains(&length) || ptr.add(8).cast::<u64>().read_unaligned() != unique {
        return libc::EPROTO;
    }
    if length > 16 && libc::recv(socket, ptr.add(16).cast(), length - 16, libc::MSG_WAITALL) != (length - 16) as isize {
        return libc::EPIPE;
    }
    let written = libc::write(device, ptr.cast(), length);
    if written < 0 {
        let errno = *libc::__errno();
        if !init && errno == libc::ENOENT { return 0; } // Interrupted kernel request.
        return errno;
    }
    if written != length as isize { return libc::EIO; }
    if init { return ptr.add(4).cast::<i32>().read_unaligned().wrapping_neg(); }
    0
}
