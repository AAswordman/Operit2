//! Executes the real Apple browser on desktop hosts with controlled DNS-SD replies.
#![allow(non_snake_case)]

extern crate self as operit_host_api;
extern crate self as operit_host_native_common;

use std::{
    collections::VecDeque,
    ffi::{c_char, c_void},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct HostError(String);
impl HostError {
    /// Matches the Host error construction used by the production browser.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}
impl std::fmt::Display for HostError {
    /// Exposes the original error without adding operation prefixes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
pub type HostResult<T> = Result<T, HostError>;

#[path = "../../../hosts/apple/src/service_discovery.rs"]
mod discovery;
#[path = "../../../core/crates/foundation/host-contract/src/ServiceDiscovery.rs"]
mod discoveryContract;

/// Runs the same blocking worker contract without a full application runtime.
pub fn scheduleNativeServiceTask(_: &str, task: impl FnOnce() + Send + 'static) -> HostResult<()> {
    std::thread::spawn(task);
    Ok(())
}

/// Ignores native console output while retaining error assertions through the Host API.
pub fn tryLogHostConsole(_: i32, _: &str, _: &str) -> bool {
    true
}

pub mod ServiceDiscovery {
    pub use crate::discoveryContract::*;

    /// Supplies no interface enumeration because these tests exercise browsing only.
    pub fn localNetworkAddresses() -> crate::HostResult<Vec<std::net::IpAddr>> {
        Ok(Vec::new())
    }
}

#[derive(Clone, Copy)]
enum Scenario {
    Closed,
    Denied,
    CallbackDenied,
    InitFailed,
    Healthy,
    Quiet,
}
struct FakeService {
    scenario: Scenario,
    browse: Option<(BrowseReply, *mut c_void)>,
    delivered: bool,
}
type BrowseReply = unsafe extern "C" fn(
    *mut c_void,
    u32,
    u32,
    i32,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
);
type ResolveReply = unsafe extern "C" fn(
    *mut c_void,
    u32,
    u32,
    i32,
    *const c_char,
    *const c_char,
    u16,
    u16,
    *const u8,
    *mut c_void,
);
type AddressReply = unsafe extern "C" fn(
    *mut c_void,
    u32,
    u32,
    i32,
    *const c_char,
    *const c_void,
    u32,
    *mut c_void,
);

static SCENARIOS: Mutex<VecDeque<Scenario>> = Mutex::new(VecDeque::new());
static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static EVENTS_ENABLED: AtomicBool = AtomicBool::new(false);
static CONNECTIONS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static CLOSED: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);

/// Allocates an independently owned DNS-SD reference with resource accounting.
fn allocate(scenario: Scenario) -> *mut c_void {
    LIVE.fetch_add(1, Ordering::SeqCst);
    Box::into_raw(Box::new(FakeService {
        scenario,
        browse: None,
        delivered: false,
    }))
    .cast()
}

/// Selects the next daemon outcome when the browser creates a fresh parent connection.
#[no_mangle]
unsafe extern "C" fn DNSServiceCreateConnection(service: *mut *mut c_void) -> i32 {
    ATTEMPTS.fetch_add(1, Ordering::SeqCst);
    let scenario = SCENARIOS
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or(Scenario::Healthy);
    if matches!(scenario, Scenario::InitFailed) {
        return -65563;
    }
    *service = allocate(scenario);
    CONNECTIONS.lock().unwrap().push(*service as usize);
    0
}

/// Releases every subordinate or parent reference exactly once.
#[no_mangle]
unsafe extern "C" fn DNSServiceRefDeallocate(service: *mut c_void) {
    let reference = Box::from_raw(service.cast::<FakeService>());
    CONNECTIONS
        .lock()
        .unwrap()
        .retain(|known| *known != service as usize);
    LIVE.fetch_sub(1, Ordering::SeqCst);
    if matches!(
        reference.scenario,
        Scenario::Closed | Scenario::CallbackDenied
    ) {
        if let Some(sender) = CLOSED.lock().unwrap().as_ref() {
            let _ = sender.send(());
        }
    }
}

/// Uses a stable parent index instead of an operating-system socket descriptor.
#[no_mangle]
unsafe extern "C" fn DNSServiceRefSockFD(service: *mut c_void) -> i32 {
    CONNECTIONS
        .lock()
        .unwrap()
        .iter()
        .position(|known| *known == service as usize)
        .unwrap() as i32
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

/// Emits readable-plus-hangup, closed, or healthy events without using real multicast.
#[no_mangle]
unsafe extern "C" fn poll(fd: *mut PollFd, _: u32, _: i32) -> i32 {
    std::thread::sleep(Duration::from_millis(5));
    if !EVENTS_ENABLED.load(Ordering::SeqCst) {
        (*fd).revents = 0;
        return 0;
    }
    let service = CONNECTIONS.lock().unwrap()[(*fd).fd as usize] as *mut FakeService;
    (*fd).revents = match (*service).scenario {
        Scenario::Closed => 16,
        Scenario::Denied => 1 | 16,
        _ if !(*service).delivered => 1,
        _ => 0,
    };
    i32::from((*fd).revents != 0)
}

/// Delivers one real browse callback or an actionable DNS-SD permission error.
#[no_mangle]
unsafe extern "C" fn DNSServiceProcessResult(service: *mut c_void) -> i32 {
    let reference = &mut *service.cast::<FakeService>();
    if matches!(reference.scenario, Scenario::Denied) {
        return -65570;
    }
    reference.delivered = true;
    if let Some((callback, context)) = reference.browse {
        let error = if matches!(reference.scenario, Scenario::CallbackDenied) {
            -65570
        } else {
            0
        };
        callback(
            service,
            2,
            1,
            error,
            c"peer".as_ptr(),
            c"_operit-link._tcp".as_ptr(),
            c"local.".as_ptr(),
            context,
        );
    }
    0
}

/// Registers the production browse callback on its parent reference.
#[no_mangle]
unsafe extern "C" fn DNSServiceBrowse(
    service: *mut *mut c_void,
    _: u32,
    _: u32,
    _: *const c_char,
    _: *const c_char,
    callback: BrowseReply,
    context: *mut c_void,
) -> i32 {
    (*(*service).cast::<FakeService>()).browse = Some((callback, context));
    0
}

/// Resolves one service through the production SRV and TXT callback.
#[no_mangle]
unsafe extern "C" fn DNSServiceResolve(
    service: *mut *mut c_void,
    _: u32,
    interface: u32,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    callback: ResolveReply,
    context: *mut c_void,
) -> i32 {
    *service = allocate(Scenario::Quiet);
    callback(
        *service,
        0,
        interface,
        0,
        c"peer._operit-link._tcp.local.".as_ptr(),
        c"peer.local.".as_ptr(),
        4430u16.to_be(),
        0,
        std::ptr::null(),
        context,
    );
    0
}

/// Supplies an IPv4 result through the production address callback and subscription path.
#[no_mangle]
unsafe extern "C" fn DNSServiceGetAddrInfo(
    service: *mut *mut c_void,
    _: u32,
    interface: u32,
    _: u32,
    hostname: *const c_char,
    callback: AddressReply,
    context: *mut c_void,
) -> i32 {
    *service = allocate(Scenario::Quiet);
    let mut address = [0u8; 16];
    address[0] = 16;
    address[1] = 2;
    address[4..8].copy_from_slice(&[192, 168, 1, 5]);
    callback(
        *service,
        2,
        interface,
        0,
        hostname,
        address.as_ptr().cast(),
        120,
        context,
    );
    0
}

/// Copies the fixed instance name used by the simulated daemon.
#[no_mangle]
unsafe extern "C" fn DNSServiceConstructFullName(
    name: *mut c_char,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
) -> i32 {
    let bytes = c"peer._operit-link._tcp.local.".to_bytes_with_nul();
    std::ptr::copy_nonoverlapping(bytes.as_ptr().cast(), name, bytes.len());
    0
}

/// Rejects advertising because the fixture exercises browser recovery only.
#[no_mangle]
unsafe extern "C" fn DNSServiceRegister(
    _: *mut *mut c_void,
    _: u32,
    _: u32,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    _: u16,
    _: u16,
    _: *const c_void,
    _: *const c_void,
    _: *mut c_void,
) -> i32 {
    -65544
}

/// Resets the daemon after all references from the preceding test have been released.
fn setup(scenarios: &[Scenario]) -> mpsc::Receiver<()> {
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
    ATTEMPTS.store(0, Ordering::SeqCst);
    EVENTS_ENABLED.store(false, Ordering::SeqCst);
    *SCENARIOS.lock().unwrap() = scenarios.iter().copied().collect();
    let (sender, receiver) = mpsc::channel();
    *CLOSED.lock().unwrap() = Some(sender);
    receiver
}

const KIND: &str = "_operit-link._tcp.local.";

/// Collects the first test advertisement or reads the browser error at the deadline.
fn scan(host: &discovery::AppleServiceDiscoveryHost) -> HostResult<Vec<ServiceDiscovery::DiscoveredService>> {
    use ServiceDiscovery::ServiceDiscoveryHost;
    let snapshot = host.startDiscovery(KIND)?;
    let (sender, received) = mpsc::channel();
    let _subscription = host.subscribe(KIND, Arc::new(move |_| { let _ = sender.send(()); }))?;
    let _ = received.recv_timeout(Duration::from_millis(100));
    snapshot()
}

/// Verifies automatic recovery across both a broken socket and failed reinitialization.
#[test]
fn backgroundRecoveryPreservesSubscriptions() {
    use ServiceDiscovery::ServiceDiscoveryHost;
    let closed = setup(&[Scenario::Closed, Scenario::InitFailed, Scenario::Healthy]);
    let host = discovery::AppleServiceDiscoveryHost::default();
    let (sender, records) = mpsc::channel();
    let subscription = host
        .subscribe(
            KIND,
            Arc::new(move |record| {
                sender.send(record).unwrap();
            }),
        )
        .unwrap();
    EVENTS_ENABLED.store(true, Ordering::SeqCst);
    closed.recv_timeout(Duration::from_secs(1)).unwrap();
    let record = records.recv_timeout(Duration::from_secs(4)).unwrap();
    assert_eq!(record.port, 4430);
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 3);
    drop(subscription);
    assert_eq!(scan(&host).unwrap().len(), 1);
    assert!(records.try_recv().is_err());
    drop(host);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}

/// Verifies a manual refresh can recreate a failed query immediately on the same worker.
#[test]
fn manualRefreshAfterClosedConnection() {
    use ServiceDiscovery::ServiceDiscoveryHost;
    let closed = setup(&[Scenario::Closed, Scenario::Healthy]);
    let host = discovery::AppleServiceDiscoveryHost::default();
    let (sender, records) = mpsc::channel();
    let subscription = host
        .subscribe(
            KIND,
            Arc::new(move |record| {
                sender.send(record).unwrap();
            }),
        )
        .unwrap();
    EVENTS_ENABLED.store(true, Ordering::SeqCst);
    closed.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(scan(&host).unwrap().len(), 1);
    records.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 2);
    drop(subscription);
    drop(host);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}

/// Verifies repeated initialization failures stay visible without killing future scans.
#[test]
fn initializationFailureDoesNotPoisonLaterScans() {
    setup(&[
        Scenario::InitFailed,
        Scenario::InitFailed,
        Scenario::Healthy,
    ]);
    EVENTS_ENABLED.store(true, Ordering::SeqCst);
    let host = discovery::AppleServiceDiscoveryHost::default();
    assert_eq!(
        scan(&host).unwrap_err().to_string(),
        "Bonjour discovery: DNS-SD error -65563"
    );
    assert_eq!(
        scan(&host).unwrap_err().to_string(),
        "Bonjour discovery: DNS-SD error -65563"
    );
    assert_eq!(scan(&host).unwrap().len(), 1);
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 3);
    drop(host);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}

/// Verifies a readable daemon error is dispatched before a simultaneous hangup is reported.
#[test]
fn permissionErrorSurvivesHangupWithoutRepeatedPrefixes() {
    setup(&[Scenario::Denied, Scenario::Healthy]);
    EVENTS_ENABLED.store(true, Ordering::SeqCst);
    let host = discovery::AppleServiceDiscoveryHost::default();
    assert_eq!(scan(&host).unwrap_err().to_string(), "Bonjour discovery: local-network access was denied; enable Local Network for Operit2 in system settings");
    assert_eq!(scan(&host).unwrap().len(), 1);
    drop(host);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}

/// Verifies asynchronous callback failures retire only their query and allow a fresh scan.
#[test]
fn callbackFailureDoesNotPoisonLaterScans() {
    use ServiceDiscovery::ServiceDiscoveryHost;
    let closed = setup(&[Scenario::CallbackDenied, Scenario::Healthy]);
    let host = discovery::AppleServiceDiscoveryHost::default();
    let (sender, records) = mpsc::channel();
    let subscription = host
        .subscribe(
            KIND,
            Arc::new(move |record| {
                sender.send(record).unwrap();
            }),
        )
        .unwrap();
    EVENTS_ENABLED.store(true, Ordering::SeqCst);
    closed.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(scan(&host).unwrap().len(), 1);
    records.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 2);
    drop(subscription);
    drop(host);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}

/// Verifies stopping interrupts the retry wait without creating another daemon connection.
#[test]
fn shutdownCancelsPendingRetry() {
    use ServiceDiscovery::ServiceDiscoveryHost;
    let closed = setup(&[Scenario::Closed, Scenario::Healthy]);
    let host = discovery::AppleServiceDiscoveryHost::default();
    let subscription = host.subscribe(KIND, Arc::new(|_| {})).unwrap();
    EVENTS_ENABLED.store(true, Ordering::SeqCst);
    closed.recv_timeout(Duration::from_secs(1)).unwrap();
    drop(subscription);
    drop(host);
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 1);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}

/// Verifies listeners registered during initialization failure receive the recovered query.
#[test]
fn subscriptionSurvivesInitialConnectionFailure() {
    use ServiceDiscovery::ServiceDiscoveryHost;
    setup(&[Scenario::InitFailed, Scenario::Healthy]);
    let host = discovery::AppleServiceDiscoveryHost::default();
    let (sender, records) = mpsc::channel();
    let subscription = host
        .subscribe(
            KIND,
            Arc::new(move |record| {
                sender.send(record).unwrap();
            }),
        )
        .unwrap();
    EVENTS_ENABLED.store(true, Ordering::SeqCst);
    assert_eq!(
        records.recv_timeout(Duration::from_secs(3)).unwrap().port,
        4430
    );
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 2);
    drop(subscription);
    drop(host);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}
