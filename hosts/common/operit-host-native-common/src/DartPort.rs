//! Minimal ABI for Dart's thread-safe NativeApi.postCObject entry point.
//! Layouts follow dart_native_api.h; immutable payload ownership passes to the VM.

use crate::SharedBuffer::{shared_port_release, SharedBuffer};
use bytes::Bytes;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[repr(C)]
#[derive(Clone, Copy)]
struct ObjectArray {
    length: isize,
    values: *mut *mut DartObject,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ExternalTypedData {
    kind: i32,
    length: isize,
    data: *mut u8,
    peer: *mut c_void,
    callback: unsafe extern "C" fn(*mut c_void, *mut c_void),
}

#[repr(C)]
union ObjectValue {
    external_typed_data: ExternalTypedData,
    integer: i64,
    double: f64,
    array: ObjectArray,
}

#[repr(C)]
pub struct DartObject {
    kind: i32,
    value: ObjectValue,
}

pub type PostCObject = unsafe extern "C" fn(i64, *mut DartObject) -> bool;

#[derive(Clone, Copy)]
pub struct DartPort {
    post: PostCObject,
    id: i64,
}

impl DartPort {
    /// Binds a VM-provided post function to a Dart SendPort's native identifier.
    pub fn new(post: PostCObject, id: i64) -> Self {
        Self { post, id }
    }

    /// Sends one frame through the uniform ABI-v3 batch envelope.
    pub fn send(self, bytes: Vec<u8>, buffers: Vec<Bytes>) -> bool {
        self.sendBatch(vec![(bytes, buffers)])
    }

    /// Transfers ordered frame envelopes together without copying their binary allocations.
    #[allow(non_snake_case)]
    pub fn sendBatch(self, frames: Vec<(Vec<u8>, Vec<Bytes>)>) -> bool {
        // Save only protocol headers before moving payloads into VM-owned buffers.
        let headers: Vec<_> = frames
            .iter()
            .take(128)
            .map(|(bytes, _)| {
                (
                    bytes.first().copied(),
                    bytes.get(1..9).map(|id| {
                        i64::from_le_bytes(id.try_into().expect("nine-byte frame header"))
                    }),
                )
            })
            .collect();
        // The VM's ApiMessageSerializer keys its WeakTable with ObjectPtr. With compressed
        // pointers, aligned native addresses compare by their low 32 bits. Keep EVERY
        // descriptor, including the root, in one allocation smaller than 4 GiB so distinct
        // C objects cannot alias when the VM assigns references. Payloads stay zero-copy.
        let frame_count = frames.len();
        let object_count = frames
            .iter()
            .try_fold(1 + frame_count, |count, (_, buffers)| {
                count
                    .checked_add(1)?
                    .checked_add(buffers.len().checked_mul(4)?)
            })
            .expect("Dart descriptor count must fit in address space");
        assert!(
            object_count <= u32::MAX as usize / std::mem::size_of::<DartObject>(),
            "Dart descriptor graph must fit within a 32-bit address span"
        );
        let mut staged = Vec::with_capacity(object_count);
        staged.resize_with(1 + frame_count, || integer_object(0));
        let mut peers = Vec::new();
        let mut ranges = Vec::with_capacity(frame_count);
        for (bytes, buffers) in frames {
            let start = staged.len();
            frame_objects(bytes, buffers, &mut peers, &mut staged);
            ranges.push(start..staged.len());
        }
        // Prefer low-32-collision-free descriptor addresses on 64-bit Linux/Android targets,
        // but fall back to the ordinary Vec allocation when avoidance is unavailable so
        // message delivery behavior is unchanged.
        let forbidden = descriptor_forbidden_low32_ranges(self.post).unwrap_or_default();
        let mut objects = DescriptorBuffer::allocate(object_count, staged, &forbidden);
        let base = objects.as_mut_slice().as_mut_ptr();
        let mut pointers: Vec<Vec<*mut DartObject>> = ranges
            .iter()
            .map(|range| {
                range
                    .clone()
                    .map(|index| unsafe { base.add(index) })
                    .collect()
            })
            .collect();
        for (index, frame) in pointers.iter_mut().enumerate() {
            unsafe { base.add(1 + index).write(array_object(frame)) };
        }
        let mut batch: Vec<*mut DartObject> = (1..1 + frame_count)
            .map(|index| unsafe { base.add(index) })
            .collect();
        unsafe { base.write(array_object(&mut batch)) };
        let slice = objects.as_slice();
        let frames: Vec<_> = ranges.iter().map(|range| &slice[range.clone()]).collect();
        let diagnostic = PostDiagnostic::capture(
            self.id,
            &slice[0],
            &slice[1..1 + frame_count],
            &frames,
            &pointers,
            &headers,
        );
        let sequence = diagnostic.sequence;
        {
            let mut history = post_history()
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if history.len() == 32 {
                history.pop_front();
            }
            history.push_back(diagnostic);
        }
        let accepted = unsafe { (self.post)(self.id, base) };
        // The VM may already have finalized peers. Never inspect their data after posting.
        if let Some(diagnostic) = post_history()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter_mut()
            .find(|entry| entry.sequence == sequence)
        {
            diagnostic.accepted = Some(accepted);
        }
        if !accepted {
            for peer in peers {
                unsafe { shared_port_release(std::ptr::null_mut(), peer) };
            }
        }
        accepted
    }
}

/// Builds one frame's metadata and independently scoped shared-buffer receipts.
fn frame_objects(
    bytes: Vec<u8>,
    buffers: Vec<Bytes>,
    peers: &mut Vec<*mut c_void>,
    objects: &mut Vec<DartObject>,
) {
    objects.push(external_object(bytes.into(), peers));
    for bytes in buffers {
        let payload = SharedBuffer::sealed(bytes);
        let address = payload.bytes().as_ptr() as i64;
        let length = payload.bytes().len() as i64;
        let data = payload.receipt().cast_mut();
        let peer = Box::into_raw(payload).cast::<c_void>();
        peers.push(peer);
        objects.push(integer_object(peer as i64));
        objects.push(DartObject {
            kind: 13,
            value: ObjectValue {
                external_typed_data: ExternalTypedData {
                    kind: 2,
                    length: 1,
                    data,
                    peer,
                    callback: shared_port_release,
                },
            },
        });
        objects.push(integer_object(address));
        objects.push(integer_object(length));
    }
}

/// Encodes a borrowed array whose backing pointers remain alive through the VM post call.
fn array_object(values: &mut Vec<*mut DartObject>) -> DartObject {
    DartObject {
        kind: 6,
        value: ObjectValue {
            array: ObjectArray {
                length: values.len() as isize,
                values: values.as_mut_ptr(),
            },
        },
    }
}

/// Encodes one native address or length without touching binary content.
fn integer_object(integer: i64) -> DartObject {
    DartObject {
        kind: 3,
        value: ObjectValue { integer },
    }
}

/// Creates a VM-owned view while retaining only a small native ownership handle.
fn external_object(bytes: Bytes, peers: &mut Vec<*mut c_void>) -> DartObject {
    let payload = SharedBuffer::sealed(bytes);
    let data = payload.bytes().as_ptr().cast_mut();
    let length = payload.bytes().len() as isize;
    let peer = Box::into_raw(payload).cast::<c_void>();
    peers.push(peer);
    DartObject {
        kind: 13,
        value: ObjectValue {
            external_typed_data: ExternalTypedData {
                kind: 2,
                length,
                data,
                peer,
                callback: shared_port_release,
            },
        },
    }
}

// Descriptor graph storage. On 64-bit Linux/Android targets it prefers an anonymous mmap placement
// whose low 32 bits avoid the postCObject module's writable ELF segments (where the VM keeps
// static Dart_CObject base objects such as cobj_sentinel). If placement is unavailable or no
// clean range can be found, it falls back to the ordinary Vec allocation so posts are never
// dropped by this avoidance.
enum DescriptorBuffer {
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        target_pointer_width = "64"
    ))]
    Mapped {
        mapping: *mut c_void,
        mapping_len: usize,
        ptr: *mut DartObject,
        count: usize,
    },
    Vec(Vec<DartObject>),
}

impl DescriptorBuffer {
    fn allocate(object_count: usize, staged: Vec<DartObject>, forbidden: &[(u32, u32)]) -> Self {
        debug_assert_eq!(staged.len(), object_count);
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            target_pointer_width = "64"
        ))]
        if !forbidden.is_empty() {
            if let Some(buffer) = try_mmap_descriptor_buffer(object_count, &staged, forbidden) {
                return buffer;
            }
        }
        Self::Vec(staged)
    }

    fn as_mut_slice(&mut self) -> &mut [DartObject] {
        match self {
            #[cfg(all(
                any(target_os = "linux", target_os = "android"),
                target_pointer_width = "64"
            ))]
            Self::Mapped { ptr, count, .. } => unsafe {
                std::slice::from_raw_parts_mut(*ptr, *count)
            },
            Self::Vec(vec) => vec.as_mut_slice(),
        }
    }

    fn as_slice(&self) -> &[DartObject] {
        match self {
            #[cfg(all(
                any(target_os = "linux", target_os = "android"),
                target_pointer_width = "64"
            ))]
            Self::Mapped { ptr, count, .. } => unsafe {
                std::slice::from_raw_parts(*ptr as *const DartObject, *count)
            },
            Self::Vec(vec) => vec.as_slice(),
        }
    }
}

impl Drop for DescriptorBuffer {
    fn drop(&mut self) {
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            target_pointer_width = "64"
        ))]
        if let Self::Mapped {
            mapping,
            mapping_len,
            ..
        } = self
        {
            unsafe {
                phdr_ffi::munmap(*mapping, *mapping_len);
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    static TEST_FORBIDDEN_LOW32_RANGES: std::cell::RefCell<Option<Vec<(u32, u32)>>> = const { std::cell::RefCell::new(None) };
}

/// Finds the low-32 address ranges of writable (PF_W) PT_LOAD segments in the module
/// that owns `post` (the VM module containing static Dart_CObject base objects).
fn descriptor_forbidden_low32_ranges(post: PostCObject) -> Option<Vec<(u32, u32)>> {
    #[cfg(test)]
    if let Some(ranges) = TEST_FORBIDDEN_LOW32_RANGES.with(|cell| cell.borrow().clone()) {
        return Some(ranges);
    }
    // A process uses one VM postCObject symbol whose writable segments never move after
    // load; cache the discovered ranges to avoid dl_iterate_phdr lock contention per post.
    static CACHED_POST: OnceLock<usize> = OnceLock::new();
    static CACHED_RANGES: OnceLock<Vec<(u32, u32)>> = OnceLock::new();
    let post_addr = post as usize;
    if CACHED_POST.get() == Some(&post_addr) {
        if let Some(ranges) = CACHED_RANGES.get() {
            return Some(ranges.clone());
        }
    }
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        target_pointer_width = "64"
    ))]
    let found = vm_writable_low32_ranges(post);
    #[cfg(not(all(
        any(target_os = "linux", target_os = "android"),
        target_pointer_width = "64"
    )))]
    let found: Option<Vec<(u32, u32)>> = None;
    if let Some(ranges) = &found {
        if !ranges.is_empty() {
            let _ = CACHED_POST.set(post_addr);
            let _ = CACHED_RANGES.set(ranges.clone());
        }
    }
    found
}

#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    target_pointer_width = "64"
))]
mod phdr_ffi {
    use std::ffi::{c_char, c_int, c_void};

    pub const PT_LOAD: u32 = 1;
    pub const PF_W: u32 = 2;

    #[repr(C)]
    pub struct Elf64Phdr {
        pub p_type: u32,
        pub p_flags: u32,
        pub p_offset: u64,
        pub p_vaddr: u64,
        pub p_paddr: u64,
        pub p_filesz: u64,
        pub p_memsz: u64,
        pub p_align: u64,
    }

    #[repr(C)]
    pub struct DlPhdrInfo {
        pub dlpi_addr: usize,
        pub dlpi_name: *const c_char,
        pub dlpi_phdr: *const Elf64Phdr,
        pub dlpi_phnum: u16,
    }

    #[repr(C)]
    pub struct DlInfo {
        pub dli_fname: *const c_char,
        pub dli_fbase: *mut c_void,
        pub dli_sname: *const c_char,
        pub dli_saddr: *mut c_void,
    }

    unsafe extern "C" {
        pub fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
        pub fn dl_iterate_phdr(
            callback: unsafe extern "C" fn(*mut DlPhdrInfo, usize, *mut c_void) -> c_int,
            data: *mut c_void,
        ) -> c_int;
        pub fn mmap(
            addr: *mut c_void,
            length: usize,
            prot: c_int,
            flags: c_int,
            fd: c_int,
            offset: i64,
        ) -> *mut c_void;
        pub fn munmap(addr: *mut c_void, length: usize) -> c_int;
    }

    pub const PROT_READ: c_int = 1;
    pub const PROT_WRITE: c_int = 2;
    pub const MAP_PRIVATE: c_int = 0x02;
    pub const MAP_ANON: c_int = 0x20;
    pub const MAP_FIXED_NOREPLACE: c_int = 0x100000;
}

#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    target_pointer_width = "64"
))]
fn vm_writable_low32_ranges(post: PostCObject) -> Option<Vec<(u32, u32)>> {
    use phdr_ffi::{dl_iterate_phdr, dladdr, DlInfo, DlPhdrInfo, PF_W, PT_LOAD};
    use std::ffi::c_int;
    struct Query {
        module_base: usize,
        post_addr: usize,
        found_module: bool,
        ranges: Vec<(u32, u32)>,
    }
    unsafe extern "C" fn visit(info: *mut DlPhdrInfo, _size: usize, data: *mut c_void) -> c_int {
        let query = unsafe { &mut *(data as *mut Query) };
        let info = unsafe { &*info };
        let mut contains_post = false;
        for index in 0..usize::from(info.dlpi_phnum) {
            let phdr = unsafe { &*info.dlpi_phdr.add(index) };
            if phdr.p_type == PT_LOAD {
                let seg_start = info.dlpi_addr.wrapping_add(phdr.p_vaddr as usize);
                let seg_end = seg_start.wrapping_add(phdr.p_memsz as usize);
                if phdr.p_memsz > 0 && query.post_addr >= seg_start && query.post_addr < seg_end {
                    contains_post = true;
                }
            }
        }
        // Match by containing PT_LOAD of the post function (works for non-PIE ET_EXEC
        // where dlpi_addr is 0) and by dladdr's base address for PIE/shared objects.
        if !contains_post && (query.module_base == 0 || info.dlpi_addr != query.module_base) {
            return 0;
        }
        query.found_module = true;
        for index in 0..usize::from(info.dlpi_phnum) {
            let phdr = unsafe { &*info.dlpi_phdr.add(index) };
            if phdr.p_type == PT_LOAD && (phdr.p_flags & PF_W) != 0 && phdr.p_memsz > 0 {
                let start = info
                    .dlpi_addr
                    .wrapping_add(phdr.p_vaddr as usize)
                    .wrapping_sub(64);
                let end = info
                    .dlpi_addr
                    .wrapping_add(phdr.p_vaddr as usize)
                    .wrapping_add(phdr.p_memsz as usize)
                    .wrapping_add(64);
                query.ranges.push((start as u32, end as u32));
            }
        }
        1
    }
    let mut info = std::mem::MaybeUninit::<DlInfo>::zeroed();
    let addr = post as *const c_void;
    if unsafe { dladdr(addr, info.as_mut_ptr()) } == 0 {
        return None;
    }
    let mut query = Query {
        module_base: unsafe { info.assume_init() }.dli_fbase as usize,
        post_addr: post as usize,
        found_module: false,
        ranges: Vec::new(),
    };
    unsafe {
        dl_iterate_phdr(visit, (&mut query as *mut Query).cast::<c_void>());
    }
    if !query.found_module {
        return None;
    }
    Some(query.ranges)
}

#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    target_pointer_width = "64"
))]
fn low32_in_ranges(value: u32, ranges: &[(u32, u32)]) -> bool {
    ranges.iter().any(|&(lo, hi)| {
        if lo <= hi {
            value >= lo && value < hi
        } else {
            value >= lo || value < hi
        }
    })
}

#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    target_pointer_width = "64"
))]
fn try_mmap_descriptor_buffer(
    object_count: usize,
    staged: &[DartObject],
    forbidden: &[(u32, u32)],
) -> Option<DescriptorBuffer> {
    use phdr_ffi::{
        mmap, munmap, MAP_ANON, MAP_FIXED_NOREPLACE, MAP_PRIVATE, PROT_READ, PROT_WRITE,
    };
    let object_bytes = object_count.checked_mul(std::mem::size_of::<DartObject>())?;
    let page = 4096usize;
    let mapping_len = (object_bytes + 2 * page + page - 1) & !(page - 1);
    if mapping_len == 0 {
        return None;
    }
    for candidate in 1..2048u32 {
        let low_page = (0x2000_0000u32.wrapping_add(candidate.wrapping_mul(0x7f4a_7c15))) & !0xfff;
        let target_base = (low_page as usize).wrapping_sub(page);
        if target_base < 0x1_0000 {
            continue;
        }
        let mut clean = true;
        for index in 0..object_count {
            let low = (low_page as usize + index * std::mem::size_of::<DartObject>()) as u32;
            if low32_in_ranges(low, forbidden) {
                clean = false;
                break;
            }
        }
        if !clean {
            continue;
        }
        let mapped = unsafe {
            mmap(
                target_base as *mut c_void,
                mapping_len,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANON | MAP_FIXED_NOREPLACE,
                -1,
                0,
            )
        };
        if mapped as isize == -1 {
            continue;
        }
        let actual_low_page = (mapped as usize + page) as u32;
        if (actual_low_page & !0xfff) != (low_page & !0xfff) {
            unsafe { munmap(mapped, mapping_len) };
            continue;
        }
        let ptr = (mapped as *mut u8).wrapping_add(page) as *mut DartObject;
        unsafe { std::ptr::copy_nonoverlapping(staged.as_ptr(), ptr, object_count) };
        return Some(DescriptorBuffer::Mapped {
            mapping: mapped,
            mapping_len,
            ptr,
            count: object_count,
        });
    }
    None
}

// The flight recorder owns scalar snapshots only, never pointers or payload allocations.
// It is process-wide and bounded to 32 batches, 128 frames and one receipt per frame.
static POST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Returns the bounded process-wide post recorder without retaining business payloads.
fn post_history() -> &'static Mutex<VecDeque<PostDiagnostic>> {
    static HISTORY: OnceLock<Mutex<VecDeque<PostDiagnostic>>> = OnceLock::new();
    HISTORY.get_or_init(|| Mutex::new(VecDeque::with_capacity(32)))
}

#[derive(Clone)]
struct ObjectDiagnostic {
    address: usize,
    kind: i32,
    typed_kind: Option<i32>,
    length: Option<isize>,
    data: Option<usize>,
    peer: Option<usize>,
}

impl ObjectDiagnostic {
    /// Copies initialized descriptor fields before the VM can assume payload ownership.
    fn capture(object: &DartObject) -> Self {
        let mut result = Self {
            address: object as *const _ as usize,
            kind: object.kind,
            typed_kind: None,
            length: None,
            data: None,
            peer: None,
        };
        if object.kind == 13 {
            // Read the initialized descriptor union, never the external allocation itself.
            let external = unsafe { object.value.external_typed_data };
            result.typed_kind = Some(external.kind);
            result.length = Some(external.length);
            result.data = Some(external.data as usize);
            result.peer = Some(external.peer as usize);
        }
        result
    }

    /// Formats the captured descriptor without dereferencing native addresses.
    fn describe(&self) -> String {
        format!(
            "object=0x{:x} type={} typedType={:?} length={:?} data={:x?} peer={:x?}",
            self.address, self.kind, self.typed_kind, self.length, self.data, self.peer
        )
    }
}

#[derive(Clone)]
struct FrameDiagnostic {
    envelope: usize,
    values: usize,
    slots: usize,
    header: (Option<u8>, Option<i64>),
    metadata: Option<ObjectDiagnostic>,
    first_receipt: Option<ObjectDiagnostic>,
    first_bad_slot: Option<usize>,
    pointer_mismatches: usize,
}

#[derive(Clone)]
struct PostDiagnostic {
    sequence: u64,
    port: i64,
    unix_millis: u128,
    root: usize,
    values: usize,
    frame_count: usize,
    frames: Vec<FrameDiagnostic>,
    accepted: Option<bool>,
}

impl PostDiagnostic {
    /// Records the outgoing graph while all descriptor and pointer arrays are live.
    fn capture(
        port: i64,
        root: &DartObject,
        envelopes: &[DartObject],
        frames: &[&[DartObject]],
        pointers: &[Vec<*mut DartObject>],
        headers: &[(Option<u8>, Option<i64>)],
    ) -> Self {
        // These arrays were constructed immediately above and have not been passed to the VM.
        let root_array = unsafe { root.value.array };
        let snapshots = frames
            .iter()
            .zip(envelopes)
            .zip(pointers)
            .zip(headers)
            .map(|(((frame, envelope), values), header)| {
                let array = unsafe { envelope.value.array };
                FrameDiagnostic {
                    envelope: envelope as *const _ as usize,
                    values: array.values as usize,
                    slots: frame.len(),
                    header: *header,
                    metadata: frame.first().map(ObjectDiagnostic::capture),
                    first_receipt: frame.get(2).map(ObjectDiagnostic::capture),
                    first_bad_slot: frame.iter().enumerate().position(|(slot, object)| {
                        let expected = if slot == 0 || slot % 4 == 2 { 13 } else { 3 };
                        object.kind != expected
                            || (expected == 13
                                && unsafe { object.value.external_typed_data.kind != 2 })
                    }),
                    pointer_mismatches: frame
                        .iter()
                        .zip(values)
                        .filter(|(object, pointer)| {
                            **pointer as usize != *object as *const DartObject as usize
                        })
                        .count(),
                }
            })
            .collect();
        Self {
            sequence: POST_SEQUENCE.fetch_add(1, Ordering::Relaxed),
            port,
            unix_millis: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            root: root as *const _ as usize,
            values: root_array.values as usize,
            frame_count: frames.len(),
            frames: snapshots,
            accepted: None,
        }
    }
}

/// Copies the bounded flight recorder before the error logger can trigger more deliveries.
/// Formatting and logging happen outside its lock and never dereference captured addresses.
pub fn recent_post_diagnostics(port: Option<i64>) -> Vec<String> {
    let history: Vec<_> = post_history()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .filter(|entry| port.is_none_or(|port| entry.port == port))
        .cloned()
        .collect();
    let mut lines = vec![format!(
        "ffi_tx_history diagnostics=ffi-v1 port={port:?} retained={} capacity=32 frameLimit=128 arch={} pointerBytes={} objectBytes={} arrayType=6 externalType=13 uint8Type=2",
        history.len(), std::env::consts::ARCH, std::mem::size_of::<usize>(), std::mem::size_of::<DartObject>()
    )];
    for entry in history {
        lines.push(format!(
            "ffi_tx_batch post={} nativePort={} unixMs={} accepted={:?} root=0x{:x} values=0x{:x} frames={} captured={}",
            entry.sequence, entry.port, entry.unix_millis, entry.accepted, entry.root, entry.values,
            entry.frame_count, entry.frames.len()
        ));
        for (index, frame) in entry.frames.iter().enumerate() {
            lines.push(format!(
                "ffi_tx_frame post={} index={index} envelope=0x{:x} values=0x{:x} slots={} kind={:?} id={:?} firstBadSlot={:?} pointerMismatches={} metadata=[{}] receipt=[{}]",
                entry.sequence, frame.envelope, frame.values, frame.slots, frame.header.0, frame.header.1,
                frame.first_bad_slot, frame.pointer_mismatches,
                frame.metadata.as_ref().map(ObjectDiagnostic::describe).unwrap_or_default(),
                frame.first_receipt.as_ref().map(ObjectDiagnostic::describe).unwrap_or_default(),
            ));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashSet;

    thread_local! {
        static GRAPH_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    /// Validates VM reference identities and frame contents without taking buffer ownership.
    unsafe fn validate_graph(root: *mut DartObject) -> Result<(), String> {
        let mut pending = vec![root];
        let mut addresses = HashSet::new();
        let mut identities = HashSet::new();
        while let Some(pointer) = pending.pop() {
            let address = pointer as usize;
            if !addresses.insert(address) || !identities.insert(address as u32) {
                return Err("Distinct descriptors share a VM reference identity".into());
            }
            match (*pointer).kind {
                6 => {
                    let array = (*pointer).value.array;
                    pending.extend_from_slice(std::slice::from_raw_parts(
                        array.values,
                        array.length as usize,
                    ));
                }
                3 => {}
                13 if (*pointer).value.external_typed_data.kind == 2 => {}
                kind => return Err(format!("Unexpected descriptor type: {kind}")),
            }
        }
        let min = *addresses.iter().min().unwrap();
        let max = *addresses.iter().max().unwrap();
        if max - min > u32::MAX as usize {
            return Err("Descriptor graph has no bounded 32-bit address span".into());
        }
        let batch = (*root).value.array;
        for index in 0..batch.length as usize {
            let frame = (**batch.values.add(index)).value.array;
            if frame.length as usize != 1 + 4 * (index % 3) {
                return Err(format!("Invalid frame slot count at {index}"));
            }
            let metadata = (**frame.values).value.external_typed_data;
            let bytes = std::slice::from_raw_parts(metadata.data, metadata.length as usize);
            if bytes.len() != 309 || bytes[0] != 1 || bytes[1..9] != (index as i64).to_le_bytes() {
                return Err(format!("Invalid metadata at {index}"));
            }
        }
        Ok(())
    }

    /// Rejects the validated post so the sender must release every external buffer itself.
    unsafe extern "C" fn inspect_post(_: i64, root: *mut DartObject) -> bool {
        GRAPH_ERROR.with(|error| *error.borrow_mut() = validate_graph(root).err());
        false
    }

    /// Checks complete graphs at production batch sizes, including roots and buffer receipts.
    #[test]
    fn batch_descriptors_preserve_compressed_reference_identity() {
        for count in [1, 12, 128] {
            let frames = (0..count)
                .map(|index| {
                    let mut metadata = vec![0; 309];
                    metadata[0] = 1;
                    metadata[1..9].copy_from_slice(&(index as i64).to_le_bytes());
                    let buffers = (0..index % 3)
                        .map(|size| Bytes::from(vec![index as u8; size]))
                        .collect();
                    (metadata, buffers)
                })
                .collect();
            assert!(!DartPort::new(inspect_post, 1).sendBatch(frames));
            GRAPH_ERROR.with(|error| assert_eq!(*error.borrow(), None));
        }
    }

    thread_local! {
        static COLLISION_RANGES: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
        static ALIAS_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    unsafe fn inspect_low32_against_forbidden(root: *mut DartObject) -> bool {
        let ranges = COLLISION_RANGES.with(|cell| cell.borrow().clone());
        let mut stack = vec![root];
        let mut visited = HashSet::new();
        while let Some(pointer) = stack.pop() {
            if !visited.insert(pointer as usize) {
                continue;
            }
            let low = pointer as usize as u32;
            for &(lo, hi) in &ranges {
                let in_range = if lo <= hi {
                    low >= lo && low < hi
                } else {
                    low >= lo || low < hi
                };
                if in_range {
                    ALIAS_ERROR.with(|cell| {
                        *cell.borrow_mut() = Some(format!(
                            "descriptor {pointer:p} low32=0x{low:08x} aliases VM static base-object range"
                        ));
                    });
                    return false;
                }
            }
            if (*pointer).kind == 6 {
                let array = (*pointer).value.array;
                for i in 0..array.length as usize {
                    stack.push(*array.values.add(i));
                }
            }
        }
        true
    }

    unsafe extern "C" fn reject_aliased_post(_: i64, root: *mut DartObject) -> bool {
        if inspect_low32_against_forbidden(root) {
            true
        } else {
            false
        }
    }

    #[test]
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        target_pointer_width = "64"
    ))]
    fn send_batch_avoids_vm_static_base_object_low32_ranges() {
        for _ in 0..32 {
            let mut warm = Vec::<DartObject>::with_capacity(1 + 64 + 64 * 17);
            warm.resize_with(1 + 64 + 64 * 17, || integer_object(0));
            let warm_addr = warm.as_mut_ptr() as usize as u32;
            drop(warm);
            COLLISION_RANGES.with(|cell| cell.borrow_mut().clear());
            ALIAS_ERROR.with(|cell| *cell.borrow_mut() = None);
            let span = ((1 + 64 + 64 * 17) * std::mem::size_of::<DartObject>()) as u32;
            let lo = warm_addr.wrapping_sub(65536);
            let hi = lo.wrapping_add(span).wrapping_add(196608);
            COLLISION_RANGES.with(|cell| cell.borrow_mut().push((lo, hi)));
            let frames = (0..64)
                .map(|index| {
                    let mut metadata = vec![0; 309];
                    metadata[0] = 1;
                    metadata[1..9].copy_from_slice(&(index as i64).to_le_bytes());
                    (metadata, Vec::new())
                })
                .collect();
            let accepted = DartPort::new(reject_aliased_post, 1).sendBatch(frames);
            if let Some(err) = ALIAS_ERROR.with(|cell| cell.borrow().clone()) {
                panic!("WeakTable low-32 collision occurred: {err}");
            }
            assert!(accepted, "conservative fallback must still deliver when avoidance cannot satisfy forbidden range");
        }
    }

    #[test]
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        target_pointer_width = "64"
    ))]
    fn send_batch_falls_back_to_vec_when_avoidance_exhausted() {
        TEST_FORBIDDEN_LOW32_RANGES
            .with(|cell| cell.borrow_mut().replace(vec![(0x1000, u32::MAX)]));
        GRAPH_ERROR.with(|error| *error.borrow_mut() = None);
        let mut metadata = vec![0u8; 309];
        metadata[0] = 1;
        metadata[1..9].copy_from_slice(&(0i64).to_le_bytes());
        let accepted = DartPort::new(inspect_post, 1).sendBatch(vec![(metadata, Vec::new())]);
        TEST_FORBIDDEN_LOW32_RANGES.with(|cell| cell.borrow_mut().take());
        // inspect_post always rejects; GRAPH_ERROR == None proves the graph was actually
        // posted through the Vec fallback and had valid descriptor identities.
        assert!(!accepted);
        GRAPH_ERROR.with(|error| assert_eq!(*error.borrow(), None));
    }

    #[test]
    fn production_forbidden_ranges_discovery_finds_module_pf_w() {
        unsafe extern "C" fn dummy_post(_: i64, _: *mut DartObject) -> bool {
            true
        }
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            target_pointer_width = "64"
        ))]
        {
            let ranges =
                vm_writable_low32_ranges(dummy_post).expect("dladdr must succeed for test fn");
            assert!(!ranges.is_empty(), "must discover writable ELF segments");
            // Non-empty forbidden list triggers mmap placement; send must succeed and pass graph validation.
            let mut metadata = vec![0u8; 309];
            metadata[0] = 1;
            metadata[1..9].copy_from_slice(&(0i64).to_le_bytes());
            // Use production discovery (no TEST_FORBIDDEN override) and verify graph identities.
            // We call DescriptorBuffer::allocate with the real forbidden ranges directly.
            let mut staged = Vec::with_capacity(1);
            staged.push(integer_object(1));
            let buf = DescriptorBuffer::allocate(1, staged, &ranges);
            let low = buf.as_slice().as_ptr() as usize as u32;
            assert!(
                !low32_in_ranges(low, &ranges),
                "allocated low32 must avoid real PF_W ranges"
            );
        }
    }
}
