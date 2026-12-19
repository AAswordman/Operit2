//! Native shared-region ownership; only descriptor metadata travels over Link's byte carrier.
use std::{
    io::{self, Write},
    sync::Arc,
};

/// Reserves address space, committing pages only as the producer writes them.
pub const REGION_CAPACITY: usize = 1024 * 1024 * 1024;

pub struct SharedRegion {
    native: platform::Mapping,
    pub name: String,
    length: usize,
}

// Published regions are immutable. The readiness primitive lives outside payload storage.
unsafe impl Send for SharedRegion {}
unsafe impl Sync for SharedRegion {}

impl SharedRegion {
    /// Creates a private producer-owned anonymous memory region.
    pub fn create() -> io::Result<Self> {
        let name = format!("oplink-{}", uuid::Uuid::new_v4().simple());
        Ok(Self {
            native: platform::Mapping::create(&name)?,
            name,
            length: 0,
        })
    }

    /// Reuses a live process mapping and acknowledges each retained publication reference.
    pub fn open(name: String, length: usize) -> io::Result<bytes::Bytes> {
        if length == 0
            || length > REGION_CAPACITY
            || !name.starts_with("oplink-")
            || name.len() != 39
            || !name[7..].bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid shared Link region",
            ));
        }
        type Imports = std::collections::HashMap<(String, usize), std::sync::Weak<SharedRegion>>;
        static IMPORTS: std::sync::OnceLock<std::sync::Mutex<Imports>> = std::sync::OnceLock::new();
        let mut imports = IMPORTS
            .get_or_init(Default::default)
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let key = (name.clone(), length);
        let region = match imports.get(&key).and_then(std::sync::Weak::upgrade) {
            Some(region) => region,
            None => {
                let region = Arc::new(Self {
                    native: platform::Mapping::open(&name, length)?,
                    name,
                    length,
                });
                if imports.len() >= 256 {
                    imports.retain(|_, region| region.strong_count() != 0);
                }
                imports.insert(key, Arc::downgrade(&region));
                region
            }
        };
        drop(imports);
        region.native.signal()?;
        Ok(bytes::Bytes::from_owner(SnapshotOwner(region)))
    }

    /// Publishes a small immutable header after payload and index construction finish.
    pub fn set_header(&mut self, header: &[u8]) -> io::Result<()> {
        if header.len() > self.length {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(header.as_ptr(), self.native.pointer(), header.len());
        }
        Ok(())
    }

    /// Reports whether the consumer has opened independent kernel ownership.
    pub fn opened(&self) -> io::Result<bool> {
        self.native.opened()
    }

    /// Waits for bounded carrier credit; cancellation also releases the blocking waiter.
    pub async fn wait_opened(self: Arc<Self>) -> io::Result<()> {
        struct Cancel(Option<Arc<SharedRegion>>);
        impl Drop for Cancel {
            /// Wakes a native waiter when its connection task is cancelled or times out.
            fn drop(&mut self) {
                if let Some(region) = self.0.take() {
                    let _ = region.native.signal();
                }
            }
        }
        let mut cancel = Cancel(Some(self.clone()));
        let wait = tokio::task::spawn_blocking(move || self.native.wait());
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), wait)
            .await
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Shared Link receiver did not open its region",
                )
            })?
            .map_err(|error| io::Error::other(error.to_string()))?;
        cancel.0 = None;
        result
    }
}

/// Selects final shared-page allocation before the gateway dispatches business values.
pub fn install_snapshot_allocator() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        operit_link::snapshot::installSnapshotAllocator(|| Ok(Box::new(SharedRegion::create()?)))
    });
}

/// Keeps the same shared pages behind an immutable native byte view.
struct SnapshotOwner(Arc<SharedRegion>);
impl AsRef<[u8]> for SnapshotOwner {
    /// Borrows mapped pages for as long as the snapshot or a native view retains ownership.
    fn as_ref(&self) -> &[u8] {
        self.0.as_ref().as_ref()
    }
}

impl operit_link::snapshot::CoreLinkSnapshotBuffer for SharedRegion {
    /// Writes the index header after all payload pages are initialized.
    fn header(&mut self, header: &[u8; operit_link::snapshot::SNAPSHOT_HEADER]) -> io::Result<()> {
        self.set_header(header)
    }

    /// Publishes the original producer allocation without a second payload copy.
    fn seal(
        self: Box<Self>,
    ) -> Result<operit_link::CoreLinkSnapshot, operit_link::CoreLinkCodecError> {
        let region = Arc::new(*self);
        let snapshot = operit_link::CoreLinkSnapshot::new(bytes::Bytes::from_owner(
            SnapshotOwner(region.clone()),
        ))?;
        *snapshot
            .publication
            .lock()
            .expect("Link snapshot publication lock poisoned") = Some(region);
        Ok(snapshot)
    }
}

impl AsRef<[u8]> for SharedRegion {
    /// Borrows published pages while retaining the mapping's kernel handle.
    fn as_ref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.native.pointer(), self.length) }
    }
}

impl Write for SharedRegion {
    /// Serializes directly into shared pages, without a heap staging payload.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let end = self
            .length
            .checked_add(bytes.len())
            .filter(|end| *end <= REGION_CAPACITY)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::OutOfMemory,
                    "Shared Link region limit exceeded",
                )
            })?;
        self.native.commit(end)?;
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.native.pointer().add(self.length),
                bytes.len(),
            );
        }
        self.length = end;
        Ok(bytes.len())
    }
    /// Shared pages need no file or socket flush.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows_sys::Win32::{
        Foundation::*,
        System::{Memory::*, Threading::*},
    };
    pub struct Mapping {
        mapping: HANDLE,
        event: HANDLE,
        address: MEMORY_MAPPED_VIEW_ADDRESS,
        committed: usize,
    }
    impl Mapping {
        /// Opens or creates the named kernel objects with the current user's default ACL.
        fn bind(name: &str, length: usize, owner: bool) -> io::Result<Self> {
            let wide = |suffix: &str| {
                format!("Local\\{name}{suffix}")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect::<Vec<_>>()
            };
            unsafe {
                let mapping = if owner {
                    CreateFileMappingW(
                        INVALID_HANDLE_VALUE,
                        std::ptr::null(),
                        PAGE_READWRITE | SEC_RESERVE,
                        0,
                        REGION_CAPACITY as u32,
                        wide("").as_ptr(),
                    )
                } else {
                    OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, wide("").as_ptr())
                };
                if mapping.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let event = if owner {
                    CreateSemaphoreW(std::ptr::null(), 0, i32::MAX, wide("-ready").as_ptr())
                } else {
                    OpenSemaphoreW(
                        SEMAPHORE_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                        0,
                        wide("-ready").as_ptr(),
                    )
                };
                if event.is_null() {
                    let error = io::Error::last_os_error();
                    CloseHandle(mapping);
                    return Err(error);
                }
                let address = MapViewOfFile(mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, length);
                if address.Value.is_null() {
                    let error = io::Error::last_os_error();
                    CloseHandle(event);
                    CloseHandle(mapping);
                    return Err(error);
                }
                Ok(Self {
                    mapping,
                    event,
                    address,
                    committed: if owner { 0 } else { length },
                })
            }
        }
        /// Reserves virtual address space backed by the Windows paging file.
        pub fn create(name: &str) -> io::Result<Self> {
            Self::bind(name, REGION_CAPACITY, true)
        }
        /// Maps only the immutable range advertised by its producer.
        pub fn open(name: &str, length: usize) -> io::Result<Self> {
            Self::bind(name, length, false)
        }
        /// Returns the local mapping base; no process pointer crosses Link.
        pub fn pointer(&self) -> *mut u8 {
            self.address.Value.cast()
        }
        /// Commits new pages without relocating or copying earlier data.
        pub fn commit(&mut self, length: usize) -> io::Result<()> {
            if length > self.committed {
                let end = (length + 65535) & !65535;
                if unsafe {
                    VirtualAlloc(
                        self.pointer().add(self.committed).cast(),
                        end - self.committed,
                        MEM_COMMIT,
                        PAGE_READWRITE,
                    )
                }
                .is_null()
                {
                    return Err(io::Error::last_os_error());
                }
                self.committed = end;
            }
            Ok(())
        }
        /// Transfers readiness after the receiver holds its own mapping handle.
        pub fn signal(&self) -> io::Result<()> {
            if unsafe { ReleaseSemaphore(self.event, 1, std::ptr::null_mut()) } == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
        /// Consumes one ownership acknowledgement for each published reference.
        pub fn opened(&self) -> io::Result<bool> {
            match unsafe { WaitForSingleObject(self.event, 0) } {
                WAIT_OBJECT_0 => Ok(true),
                WAIT_TIMEOUT => Ok(false),
                _ => Err(io::Error::last_os_error()),
            }
        }
        /// Blocks on an OS event rather than polling shared pages.
        pub fn wait(&self) -> io::Result<()> {
            if unsafe { WaitForSingleObject(self.event, INFINITE) } == WAIT_OBJECT_0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
    }
    impl Drop for Mapping {
        /// Releases this process's ownership; existing consumer mappings remain valid.
        fn drop(&mut self) {
            unsafe {
                UnmapViewOfFile(self.address);
                CloseHandle(self.event);
                CloseHandle(self.mapping);
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "android")))]
mod platform {
    use super::*;
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    pub struct Mapping {
        semaphore: *mut libc::sem_t,
        address: *mut libc::c_void,
        length: usize,
        owner: bool,
        name: CString,
        ready: CString,
    }
    impl Mapping {
        /// Opens POSIX shared memory and its event semaphore under private random names.
        fn bind(name: &str, length: usize, owner: bool) -> io::Result<Self> {
            // macOS limits named semaphore identifiers to 31 characters.
            let ready = CString::new(format!("/or{}", &name[7..31]))
                .map_err(|_| io::ErrorKind::InvalidInput)?;
            let name = CString::new(format!("/om{}", &name[7..31]))
                .map_err(|_| io::ErrorKind::InvalidInput)?;
            unsafe {
                let flags = libc::O_RDWR
                    | if owner {
                        libc::O_CREAT | libc::O_EXCL
                    } else {
                        0
                    };
                let fd = libc::shm_open(name.as_ptr(), flags, 0o600);
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                // mmap retains the pages independently of the descriptor. In particular
                // Dart views can outlive hundreds of subsequent publications.
                let handle = OwnedFd::from_raw_fd(fd);
                let fd = handle.as_raw_fd();
                let semaphore = if owner {
                    libc::sem_open(
                        ready.as_ptr(),
                        libc::O_CREAT | libc::O_EXCL,
                        0o600 as libc::c_uint,
                        0u32,
                    )
                } else {
                    libc::SEM_FAILED
                };
                let mut region = Self {
                    semaphore,
                    address: libc::MAP_FAILED,
                    length,
                    owner,
                    name,
                    ready,
                };
                if owner && semaphore == libc::SEM_FAILED {
                    return Err(io::Error::last_os_error());
                }
                if owner && libc::ftruncate(fd, length as libc::off_t) != 0 {
                    return Err(io::Error::last_os_error());
                }
                let mut stat: libc::stat = std::mem::zeroed();
                if libc::fstat(fd, &mut stat) != 0 || stat.st_size < length as libc::off_t {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Shared Link extent is invalid",
                    ));
                }
                region.address = libc::mmap(
                    std::ptr::null_mut(),
                    length,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    fd,
                    0,
                );
                if region.address == libc::MAP_FAILED {
                    return Err(io::Error::last_os_error());
                }
                Ok(region)
            }
        }
        /// Reserves POSIX shared memory pages with no ordinary backing file.
        pub fn create(name: &str) -> io::Result<Self> {
            Self::bind(name, REGION_CAPACITY, true)
        }
        /// Maps only the producer's published range.
        pub fn open(name: &str, length: usize) -> io::Result<Self> {
            Self::bind(name, length, false)
        }
        /// Returns this process's mapping address.
        pub fn pointer(&self) -> *mut u8 {
            self.address.cast()
        }
        /// POSIX allocates physical pages on first write.
        pub fn commit(&mut self, _: usize) -> io::Result<()> {
            Ok(())
        }
        /// A consumer needs a semaphore only while acknowledging each publication.
        /// The producer keeps the name alive until that acknowledgement arrives.
        pub fn signal(&self) -> io::Result<()> {
            unsafe {
                let semaphore = if self.owner {
                    self.semaphore
                } else {
                    libc::sem_open(self.ready.as_ptr(), 0)
                };
                if semaphore == libc::SEM_FAILED {
                    return Err(io::Error::last_os_error());
                }
                let result = if libc::sem_post(semaphore) == 0 {
                    Ok(())
                } else {
                    Err(io::Error::last_os_error())
                };
                if !self.owner {
                    libc::sem_close(semaphore);
                }
                result
            }
        }
        /// Checks the semaphore once; an absent signal is explicit carrier backpressure.
        pub fn opened(&self) -> io::Result<bool> {
            if unsafe { libc::sem_trywait(self.semaphore) } == 0 {
                return Ok(true);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EAGAIN) {
                Ok(false)
            } else {
                Err(error)
            }
        }
        /// Waits for one receiver acknowledgement without a polling loop.
        pub fn wait(&self) -> io::Result<()> {
            if unsafe { libc::sem_wait(self.semaphore) } == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
    }
    impl Drop for Mapping {
        /// Unlinks producer names while preserving independently mapped consumer pages.
        fn drop(&mut self) {
            unsafe {
                if self.address != libc::MAP_FAILED {
                    libc::munmap(self.address, self.length);
                }
                if self.semaphore != libc::SEM_FAILED {
                    libc::sem_close(self.semaphore);
                }
                if self.owner {
                    libc::shm_unlink(self.name.as_ptr());
                    if self.semaphore != libc::SEM_FAILED {
                        libc::sem_unlink(self.ready.as_ptr());
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "android")]
mod platform {
    use super::*;
    pub struct Mapping;
    /// Android's embedded Core uses the native shared-buffer ABI instead of a desktop gateway.
    fn unsupported() -> io::Error {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "Independent shared-memory gateways are not distributed on Android",
        )
    }
    impl Mapping {
        /// Rejects a desktop-only carrier at the Host distribution boundary.
        pub fn create(_: &str) -> io::Result<Self> {
            Err(unsupported())
        }
        /// Rejects importing an unavailable desktop carrier.
        pub fn open(_: &str, _: usize) -> io::Result<Self> {
            Err(unsupported())
        }
        /// No mapping can be constructed on this distribution.
        pub fn pointer(&self) -> *mut u8 {
            unreachable!()
        }
        /// Rejects writing unavailable shared pages.
        pub fn commit(&mut self, _: usize) -> io::Result<()> {
            Err(unsupported())
        }
        /// Rejects desktop carrier signalling.
        pub fn signal(&self) -> io::Result<()> {
            Err(unsupported())
        }
        /// Rejects desktop carrier admission.
        pub fn opened(&self) -> io::Result<bool> {
            Err(unsupported())
        }
        /// Rejects waiting on unavailable desktop events.
        pub fn wait(&self) -> io::Result<()> {
            Err(unsupported())
        }
    }
}

/// Hold imported bytes longer than the transport, like a Dart view awaiting collection.
#[cfg(all(test, target_os = "macos"))]
#[test]
fn retained_imports_do_not_exhaust_descriptors() {
    const CHILD: &str = "OPERIT_TEST_SHARED_REGION_FDS";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["retained_imports_do_not_exhaust_descriptors", "--test-threads=1", "--nocapture"])
            .env(CHILD, "1")
            .output().unwrap();
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
        assert!(output.status.success());
        return;
    }
    // Never lower the parent test runner's descriptor limit.
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit), 0);
        limit.rlim_cur = limit.rlim_cur.min(256);
        assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &limit), 0);
    }
    let mut views = Vec::new();
    for i in 0..512u32 {
        let mut sender = SharedRegion::create().unwrap_or_else(|e| panic!("create {i}: {e}"));
        sender.write_all(&i.to_le_bytes()).unwrap();
        let view = SharedRegion::open(sender.name.clone(), 4).unwrap_or_else(|e| panic!("open {i}: {e}"));
        assert!(sender.opened().unwrap());
        let again = SharedRegion::open(sender.name.clone(), 4).unwrap();
        assert_eq!(view.as_ptr(), again.as_ptr());
        assert!(sender.opened().unwrap());
        assert!(!sender.opened().unwrap());
        views.push(view);
    }
    for (index, view) in views.iter().enumerate() {
        assert_eq!(&view[..], &(index as u32).to_le_bytes());
    }
    eprintln!("limit={} retained={} acknowledgements={} bytes verified", limit.rlim_cur, views.len(), views.len()*2);
}
