//! Indexed, immutable MessagePack snapshots shared by native Link consumers.
use crate::{codec::FieldCursor, CoreBytes, CoreLinkCodecError};

pub const SNAPSHOT_MAGIC: [u8; 8] = [0xc1, b'O', b'P', b'I', b'D', b'X', 1, 0];
pub const SNAPSHOT_HEADER: usize = 32;
const NODE_BYTES: usize = 24;

/// Supplies final immutable snapshot storage from the deployment's memory Host.
pub trait CoreLinkSnapshotBuffer: std::io::Write + AsRef<[u8]> + Send + Sync {
    /// Installs the completed header without relocating the already written payload.
    fn header(&mut self, header: &[u8; SNAPSHOT_HEADER]) -> std::io::Result<()>;
    /// Transfers final storage and any native publication lease to the immutable value.
    fn seal(self: Box<Self>) -> Result<CoreLinkSnapshot, CoreLinkCodecError>;
}

type SnapshotAllocator = fn() -> std::io::Result<Box<dyn CoreLinkSnapshotBuffer>>;
static SNAPSHOT_ALLOCATOR: std::sync::RwLock<SnapshotAllocator> =
    std::sync::RwLock::new(heap_snapshot_buffer);

/// Uses process-local immutable memory for in-process and portable Core deployments.
fn heap_snapshot_buffer() -> std::io::Result<Box<dyn CoreLinkSnapshotBuffer>> {
    Ok(Box::new(Vec::new()))
}

/// Configures memory allocation at the native Host boundary, independently of storage identities.
pub fn installSnapshotAllocator(allocator: SnapshotAllocator) {
    *SNAPSHOT_ALLOCATOR
        .write()
        .expect("Link snapshot allocator lock poisoned") = allocator;
}

impl CoreLinkSnapshotBuffer for Vec<u8> {
    /// Completes the header in the same owned allocation.
    fn header(&mut self, header: &[u8; SNAPSHOT_HEADER]) -> std::io::Result<()> {
        self[..SNAPSHOT_HEADER].copy_from_slice(header);
        Ok(())
    }
    /// Seals process-local immutable bytes for native FFI or portable serialization.
    fn seal(self: Box<Self>) -> Result<CoreLinkSnapshot, CoreLinkCodecError> {
        CoreLinkSnapshot::new(CoreBytes::from(*self))
    }
}

/// Encodes business data directly into the memory Host's final snapshot allocation.
pub fn freezeSnapshot(
    value: impl serde::Serialize,
) -> Result<CoreLinkSnapshot, CoreLinkCodecError> {
    let allocator = *SNAPSHOT_ALLOCATOR
        .read()
        .expect("Link snapshot allocator lock poisoned");
    let mut buffer = allocator().map_err(|error| CoreLinkCodecError::Encode(error.to_string()))?;
    writeSnapshot(value, &[], buffer.as_mut())?;
    buffer.seal()
}

/// Standard native Link attachment descriptor; process-local pointers are never transmitted.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", content = "body")]
pub enum CoreLinkCarrierFrame {
    Shared {
        frame: serde_bytes::ByteBuf,
        buffers: Vec<CoreLinkSharedRegion>,
    },
}

/// Identifies a retained immutable allocation without exposing process-local pointers.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CoreLinkSharedRegion {
    pub name: String,
    pub length: usize,
}

/// Retains payload and constant-time container indices in the same allocation.
#[derive(Clone)]
pub struct CoreLinkSnapshot {
    pub bytes: CoreBytes,
    pub publication:
        std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>>>,
}

impl std::fmt::Debug for CoreLinkSnapshot {
    /// Summarizes retained data without reading large shared payloads for diagnostics.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CoreLinkSnapshot")
            .field("length", &self.bytes.len())
            .finish()
    }
}

/// Retains either binary bytes or the publication lifetime of an indexed value.
#[derive(Clone)]
pub enum CoreLinkAttachment {
    Bytes(CoreBytes),
    Snapshot(CoreLinkSnapshot),
}

impl CoreLinkAttachment {
    /// Borrows the original immutable allocation without materializing its contents.
    pub fn bytes(&self) -> &CoreBytes {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Snapshot(snapshot) => &snapshot.bytes,
        }
    }

    /// Transfers native buffer ownership at an in-process FFI boundary.
    pub fn into_bytes(self) -> CoreBytes {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Snapshot(snapshot) => snapshot.bytes,
        }
    }
}

impl CoreLinkSnapshot {
    /// Identifies the explicitly indexed Link representation.
    pub fn is_snapshot(bytes: &[u8]) -> bool {
        bytes.starts_with(&SNAPSHOT_MAGIC)
    }

    /// Checks the fixed header without traversing the value tree.
    pub fn new(bytes: CoreBytes) -> Result<Self, CoreLinkCodecError> {
        let snapshot = Self {
            bytes,
            publication: Default::default(),
        };
        if snapshot.bytes.len() < SNAPSHOT_HEADER
            || !Self::is_snapshot(&snapshot.bytes)
            || snapshot.number(24)? as usize != snapshot.bytes.len()
            || snapshot.number(12)? == 0
            || snapshot.root()? >= snapshot.number(12)?
            || (snapshot.number(8)? as usize) > snapshot.bytes.len() - SNAPSHOT_HEADER
            || (snapshot.number(12)? as usize)
                > (snapshot.bytes.len() - SNAPSHOT_HEADER - snapshot.number(8)? as usize)
                    / NODE_BYTES
        {
            return Err(invalid());
        }
        Ok(snapshot)
    }

    /// Reads a checked little-endian index word.
    fn number(&self, offset: usize) -> Result<u32, CoreLinkCodecError> {
        Ok(u32::from_le_bytes(
            self.bytes
                .get(offset..offset.checked_add(4).ok_or_else(invalid)?)
                .ok_or_else(invalid)?
                .try_into()
                .unwrap(),
        ))
    }

    /// Returns the root exposed to the final value consumer.
    pub fn root(&self) -> Result<u32, CoreLinkCodecError> {
        self.number(20)
    }

    /// Returns one checked node word without walking preceding values.
    fn node(&self, node: u32, word: usize) -> Result<u32, CoreLinkCodecError> {
        if node >= self.number(12)? {
            return Err(invalid());
        }
        self.number(
            SNAPSHOT_HEADER + self.number(8)? as usize + node as usize * NODE_BYTES + word * 4,
        )
    }

    /// Borrows one encoded value directly from its shared allocation.
    pub fn value(&self, node: u32) -> Result<CoreBytes, CoreLinkCodecError> {
        let start = SNAPSHOT_HEADER + self.node(node, 0)? as usize;
        let end = start
            .checked_add(self.node(node, 1)? as usize)
            .ok_or_else(invalid)?;
        if end > SNAPSHOT_HEADER + self.number(8)? as usize {
            return Err(invalid());
        }
        Ok(self.bytes.slice(start..end))
    }

    /// Selects a map field through the producer-built hash table.
    pub fn field(&self, node: u32, name: &str) -> Result<Option<u32>, CoreLinkCodecError> {
        let capacity = self.node(node, 5)?;
        if capacity == 0 || !capacity.is_power_of_two() {
            return Err(invalid());
        }
        let mut bucket = hash(name.as_bytes()) & (capacity - 1);
        for _ in 0..capacity {
            let entry = self.number(self.node(node, 4)? as usize + bucket as usize * 4)?;
            if entry == 0 {
                return Ok(None);
            }
            let child = self.node(node, 2)? as usize + (entry as usize - 1) * 8;
            let key = self.number(child)?;
            if crate::decodeLink::<String>(&self.value(key)?)? == name {
                return Ok(Some(self.number(child + 4)?));
            }
            bucket = (bucket + 1) & (capacity - 1);
        }
        Err(invalid())
    }

    /// Materializes a structured value only for Rust consumers that request owned fields.
    pub fn materialize(&self) -> Result<crate::CoreValue, CoreLinkCodecError> {
        crate::codec::decodeLinkOwned(self.payload()?)
    }

    /// Returns the standard payload for Rust consumers that request materialized values.
    pub fn payload(&self) -> Result<CoreBytes, CoreLinkCodecError> {
        Ok(self
            .bytes
            .slice(SNAPSHOT_HEADER..SNAPSHOT_HEADER + self.number(8)? as usize))
    }
}

/// Uses the same fixed-width hash in Rust and Dart field lookup.
fn hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(5381u32, |hash, byte| {
        hash.wrapping_mul(33) ^ u32::from(*byte)
    })
}

/// Reports malformed snapshot metadata without selecting another representation.
fn invalid() -> CoreLinkCodecError {
    CoreLinkCodecError::Decode("Invalid indexed Link snapshot".into())
}

struct Index<'a> {
    cursor: FieldCursor<'a>,
    nodes: Vec<[u32; 6]>,
    children: Vec<u32>,
    buckets: Vec<u32>,
}

impl<'a> Index<'a> {
    /// Borrows a map key directly from the encoded payload.
    fn key(&self, node: u32) -> Result<&'a str, CoreLinkCodecError> {
        let node = self.nodes[node as usize];
        let bytes = &self.cursor.bytes[node[0] as usize..(node[0] + node[1]) as usize];
        let mut cursor = FieldCursor { bytes, at: 0 };
        use rmp::Marker::*;
        let length = match cursor.marker()? {
            FixStr(length) => length as usize,
            Str8 => cursor.number(1)?,
            Str16 => cursor.number(2)?,
            Str32 => cursor.number(4)?,
            _ => return Err(invalid()),
        };
        if bytes.len() - cursor.at != length {
            return Err(invalid());
        }
        std::str::from_utf8(&bytes[cursor.at..]).map_err(|_| invalid())
    }

    /// Indexes each value once in producer order, retaining no decoded business objects.
    fn visit(&mut self, depth: usize) -> Result<u32, CoreLinkCodecError> {
        if depth > 256 {
            return Err(invalid());
        }
        use rmp::Marker::*;
        let start = self.cursor.at;
        let id = self.nodes.len() as u32;
        self.nodes.push([start as u32, 0, 0, 0, 0, 0]);
        let (count, map) = match self.cursor.marker()? {
            FixArray(count) => (count as usize, false),
            Array16 => (self.cursor.number(2)?, false),
            Array32 => (self.cursor.number(4)?, false),
            FixMap(count) => (count as usize, true),
            Map16 => (self.cursor.number(2)?, true),
            Map32 => (self.cursor.number(4)?, true),
            _ => {
                self.cursor.at = start;
                self.cursor.skip()?;
                self.nodes[id as usize][1] = (self.cursor.at - start) as u32;
                return Ok(id);
            }
        };
        if count > self.cursor.bytes.len().saturating_sub(self.cursor.at) {
            return Err(invalid());
        }
        let child_count = count * if map { 2 } else { 1 };
        let child_start = self.children.len();
        self.children.resize(child_start + child_count, 0);
        for child in child_start..child_start + child_count {
            self.children[child] = self.visit(depth + 1)?;
        }
        let bucket_start = self.buckets.len();
        let capacity = if map {
            (count * 2).max(1).next_power_of_two()
        } else {
            0
        };
        self.buckets.resize(bucket_start + capacity, 0);
        if map {
            for entry in 0..count {
                let key = self.key(self.children[child_start + entry * 2])?;
                let mut bucket = hash(key.as_bytes()) as usize & (capacity - 1);
                while self.buckets[bucket_start + bucket] != 0 {
                    let previous = self.buckets[bucket_start + bucket] as usize - 1;
                    if self.key(self.children[child_start + previous * 2])? == key {
                        return Err(invalid());
                    }
                    bucket = (bucket + 1) & (capacity - 1);
                }
                self.buckets[bucket_start + bucket] = entry as u32 + 1;
            }
        }
        self.nodes[id as usize] = [
            start as u32,
            (self.cursor.at - start) as u32,
            child_start as u32,
            count as u32,
            bucket_start as u32,
            capacity as u32,
        ];
        Ok(id)
    }
}

/// Builds offset tables beside an already serialized payload; payload bytes never move.
fn indexLinkPayload(
    payload: &[u8],
    root_path: &[&str],
) -> Result<([u8; SNAPSHOT_HEADER], Vec<u8>), CoreLinkCodecError> {
    let mut index = Index {
        cursor: FieldCursor {
            bytes: payload,
            at: 0,
        },
        nodes: Vec::new(),
        children: Vec::new(),
        buckets: Vec::new(),
    };
    index.visit(0)?;
    if index.cursor.at != payload.len() {
        return Err(invalid());
    }
    let mut root = 0u32;
    for field in root_path {
        let node = index.nodes[root as usize];
        if node[5] == 0 {
            return Err(invalid());
        }
        let mut selected = None;
        for pair in index.children[node[2] as usize..node[2] as usize + node[3] as usize * 2]
            .chunks_exact(2)
        {
            let key = index.key(pair[0])?;
            if key == *field {
                selected = Some(pair[1]);
                break;
            }
        }
        root = selected.ok_or_else(invalid)?;
    }
    let children_offset = SNAPSHOT_HEADER + payload.len() + index.nodes.len() * NODE_BYTES;
    let buckets_offset = children_offset + index.children.len() * 4;
    let total = buckets_offset
        .checked_add(index.buckets.len() * 4)
        .filter(|n| *n <= u32::MAX as usize)
        .ok_or_else(invalid)?;
    let mut bytes = Vec::with_capacity(total - SNAPSHOT_HEADER - payload.len());
    for node in &mut index.nodes {
        node[2] = children_offset as u32 + node[2] * 4;
        node[4] = buckets_offset as u32 + node[4] * 4;
        for word in node {
            *word = word.to_le();
        }
    }
    for words in [&mut index.children, &mut index.buckets] {
        for word in words {
            *word = word.to_le();
        }
    }
    for words in [
        index.nodes.as_flattened(),
        index.children.as_slice(),
        index.buckets.as_slice(),
    ] {
        // Every u32 is initialized and converted to little endian; arrays have no padding.
        bytes.extend_from_slice(unsafe {
            std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), std::mem::size_of_val(words))
        });
    }
    let mut header = [0; SNAPSHOT_HEADER];
    header[..8].copy_from_slice(&SNAPSHOT_MAGIC);
    for (at, word) in [
        (8, payload.len() as u32),
        (12, index.nodes.len() as u32),
        (16, children_offset as u32),
        (20, root),
        (24, total as u32),
    ] {
        header[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    Ok((header, bytes))
}

/// Serializes an indexed value into its final native allocation, retaining binary attachments.
pub fn encodeIndexedLink(value: impl serde::Serialize) -> Result<CoreBytes, CoreLinkCodecError> {
    encodeIndexedLinkAt(value, &[])
}

/// Selects the final consumer's root while retaining the standard routing envelope.
pub fn encodeIndexedLinkAt(
    value: impl serde::Serialize,
    root_path: &[&str],
) -> Result<CoreBytes, CoreLinkCodecError> {
    let mut bytes = Vec::new();
    writeSnapshot(value, root_path, &mut bytes)?;
    Ok(bytes.into())
}

/// Builds the payload and index once in their final allocation.
fn writeSnapshot(
    value: impl serde::Serialize,
    root_path: &[&str],
    destination: &mut dyn CoreLinkSnapshotBuffer,
) -> Result<(), CoreLinkCodecError> {
    use std::io::Write;
    let encode_error = |error: std::io::Error| CoreLinkCodecError::Encode(error.to_string());
    destination
        .write_all(&[0; SNAPSHOT_HEADER])
        .map_err(encode_error)?;
    {
        let mut writer = std::io::BufWriter::with_capacity(64 * 1024, &mut *destination);
        crate::codec::encodeLinkWriter(value, &mut writer)?;
        writer.flush().map_err(encode_error)?;
    }
    let (header, index) = indexLinkPayload(&destination.as_ref()[SNAPSHOT_HEADER..], root_path)?;
    destination.write_all(&index).map_err(encode_error)?;
    destination.header(&header).map_err(encode_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Existing immutable snapshots retain constant-size delivery metadata as their contents grow.
    #[test]
    fn frozen_values_do_not_rebuild_their_tree_during_delivery() {
        let mut lengths = Vec::new();
        for count in [10, 10_000] {
            let value = crate::codec::freezeLink(vec!["body".repeat(64); count]).unwrap();
            let crate::CoreValue::Snapshot(snapshot) = &value else {
                panic!("snapshot expected")
            };
            let copy = value.clone();
            let crate::CoreValue::Snapshot(copy_snapshot) = &copy else {
                unreachable!()
            };
            assert_eq!(snapshot.bytes.as_ptr(), copy_snapshot.bytes.as_ptr());
            let (frame, buffers) = crate::codec::captureLinkBuffers(|| {
                encodeIndexedLink(Ok::<_, crate::CoreLinkError>(copy)).unwrap()
            });
            assert_eq!(buffers.len(), 1);
            assert_eq!(buffers[0].as_ptr(), snapshot.bytes.as_ptr());
            lengths.push(frame.len());
            let received: Result<crate::CoreValue, crate::CoreLinkError> =
                crate::codec::withLinkBuffers(buffers.into(), || {
                    crate::codec::decodeLinkOwned(
                        CoreLinkSnapshot::new(frame).unwrap().payload().unwrap(),
                    )
                    .unwrap()
                });
            let crate::CoreValue::Snapshot(received) = received.unwrap() else {
                panic!("retained snapshot expected")
            };
            assert_eq!(received.bytes.as_ptr(), snapshot.bytes.as_ptr());
        }
        assert_eq!(lengths[0], lengths[1]);
    }

    /// Portable byte carriers preserve the normal business representation of frozen values.
    #[test]
    fn frozen_values_remain_portable_and_decode_to_typed_rust() {
        let expected = vec!["one".to_owned(), "two".to_owned()];
        let value = crate::codec::freezeLink(&expected).unwrap();
        assert_eq!(
            crate::encodeLink(&value).unwrap(),
            crate::encodeLink(&expected).unwrap()
        );
        assert_eq!(
            crate::fromCoreValue::<Vec<String>>(value).unwrap(),
            expected
        );
    }
}
