//! Bounded JSON I/O for verified synchronization blobs. Publication remains atomic.
use std::io::{self, BufReader, BufWriter, Read, Write};
use operit_host_api::{RuntimeStorageHost, RuntimeStorageWriteSession};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use crate::SyncOperationStore::SyncOperation;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeFileSyncReference {
    pub contentHash: String,
    pub size: i64,
}

/// Validates one content-addressed blob reference.
pub(crate) fn validateBlobReference(reference: &RuntimeFileSyncReference) -> Result<(), String> {
    validateContentHash(&reference.contentHash)?;
    if reference.size < 0 {
        return Err("runtime file blob size must not be negative".to_string());
    }
    Ok(())
}

/// Validates a lowercase SHA-256 storage key.
pub(crate) fn validateContentHash(contentHash: &str) -> Result<(), String> {
    if contentHash.len() != 64 || !contentHash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
        return Err("runtime file blob hash must be lowercase SHA-256 hex".to_string());
    }
    Ok(())
}

/// Verifies declared blob size and content identity.
pub(crate) fn verifyBlob(reference: &RuntimeFileSyncReference, content: &[u8]) -> Result<(), String> {
    validateBlobReference(reference)?;
    let size = i64::try_from(content.len())
        .map_err(|_| "runtime file size does not fit i64".to_string())?;
    if size != reference.size {
        return Err(format!("runtime file blob size mismatch: expected {}, got {size}", reference.size));
    }
    let actualHash = format!("{:x}",Sha256::digest(content));
    if actualHash != reference.contentHash {
        return Err(format!("runtime file blob hash mismatch: expected {}, got {actualHash}", reference.contentHash));
    }
    Ok(())
}

/// Resolves the transport envelope shared by ordinary operations and initializers.
pub(crate) fn transaction_reference(operation:&SyncOperation)->Result<Option<RuntimeFileSyncReference>,String> {
    operation.payload.get("transactionBlob").map(|value| {
        if operation.payload.as_object().is_none_or(|payload|payload.len()!=1) { return Err("Invalid transaction blob envelope".into()); }
        let reference:RuntimeFileSyncReference=RuntimeFileSyncReference::deserialize(value).map_err(|e|e.to_string())?;
        validateBlobReference(&reference)?;
        Ok(reference)
    }).transpose()
}
/// Validates the immutable header before reserving a downloaded operation's journal identity.
pub(crate) fn verify_transaction(host:&dyn RuntimeStorageHost,root:&str,operation:&SyncOperation)->Result<(),String> {
    let Some(reference)=transaction_reference(operation)? else { return Ok(()); };
    let path=format!("{root}/blobs/{}",reference.contentHash);
    if !host.exists(&path).map_err(|e|e.to_string())? { return Ok(()); }
    let header:SyncOperation<serde::de::IgnoredAny>=read_json(host,&path,&reference)?;
    if header.with_payload(serde_json::Value::Null)!=operation.with_payload(serde_json::Value::Null) { return Err("Transaction blob differs from its envelope".into()); }
    Ok(())
}


const BUFFER_BYTES: usize = 64 * 1024;

struct SessionWriter<'a> {
    host: &'a dyn RuntimeStorageHost,
    path: &'a str,
    session: Option<Box<dyn RuntimeStorageWriteSession>>,
    hash: Sha256,
    bytes: u64,
}
impl<'a> SessionWriter<'a> {
    /// Owns private bytes until the verified content can be published in a single commit.
    fn open(host: &'a dyn RuntimeStorageHost, path: &'a str) -> Result<Self, String> {
        let session = host.openWriteSession(path).map_err(|error| error.to_string())?
            .ok_or("Storage host cannot stream synchronization blobs")?;
        Ok(Self { host, path, session: Some(session), hash: Sha256::new(), bytes: 0 })
    }

    /// A failed check leaves the unpublished session to be discarded on drop.
    fn publish(mut self, reference: &RuntimeFileSyncReference, flush: BlobFlush) -> Result<bool, String> {
        if self.bytes != reference.size as u64 || format!("{:x}", self.hash.clone().finalize()) != reference.contentHash {
            return Ok(false);
        }
        let session = self.session.take().expect("open blob writer");
        match flush {
            BlobFlush::All => session.commit(),
            BlobFlush::File => session.commitFile(),
        }.map_err(|error| error.to_string())?;
        Ok(true)
    }
}

#[cfg(feature = "full")]
/// Copies a leased source in bounded chunks and rejects growth past the advertised length.
pub(crate) fn pin_file(host: &dyn RuntimeStorageHost, path: &str, source: &str,
    reference: &RuntimeFileSyncReference, flush: BlobFlush) -> Result<(), String> {
    if host.exists(path).map_err(|error| error.to_string())? { return Ok(()); }
    let mut writer = SessionWriter::open(host, path)?;
    let end = reference.size as u64 + 1;
    while writer.bytes < end {
        let take = (end - writer.bytes).min(crate::RuntimeFileSyncStore::SYNC_BLOB_CHUNK_BYTES as u64) as usize;
        let bytes = host.readBytesRange(source, writer.bytes, take).map_err(|error| error.to_string())?;
        if bytes.len() > take { return Err("Host returned more blob bytes than requested".into()); }
        if bytes.is_empty() { break; }
        writer.write_all(&bytes).map_err(|error| error.to_string())?;
    }
    if !writer.publish(reference, flush)? { return Err("Synchronization blob changed during serialization".into()); }
    Ok(())
}

impl Write for SessionWriter<'_> {
    /// Small inline snapshots never open a file.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.session.is_none() {
            self.session = Some(self.host.openWriteSession(self.path).map_err(io::Error::other)?
                .ok_or_else(|| io::Error::other("Storage host cannot stream synchronization blobs"))?);
        }
        self.session.as_mut().expect("open blob writer").writeChunk(bytes).map_err(io::Error::other)?;
        self.hash.update(bytes);
        self.bytes += bytes.len() as u64;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
impl Drop for SessionWriter<'_> {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() { let _ = session.discard(); }
    }
}

pub(crate) fn write_json<T: Serialize>(host: &dyn RuntimeStorageHost, path: &str, value: &T,
    reference: &RuntimeFileSyncReference) -> Result<(), String> {
    if reference.size<=BUFFER_BYTES as i64 {
        let bytes=serde_json::to_vec(value).map_err(|e|e.to_string())?;
        verifyBlob(reference,&bytes)?;
        return host.writeBytesAtomically(path,&bytes).map_err(|e|e.to_string());
    }
    write_stream(host,path,reference,|writer|serde_json::to_writer(writer,value).map_err(|e|e.to_string()))
}

/// Capture a selected immutable original once. Only verified bytes may become a blob or inline payload.
pub(crate) fn capture_original(host: &dyn RuntimeStorageHost, path: &str, expected: &str, value: &impl Serialize)
    -> Result<Option<serde_json::Value>, String> {
    let sink = SessionWriter { host, path, session: None, hash: Sha256::new(), bytes: 0 };
    let mut writer = BufWriter::with_capacity(32 * 1024 + 1, sink);
    serde_json::to_writer(&mut writer, value).map_err(|e| e.to_string())?;
    if writer.get_ref().session.is_none() && writer.buffer().len() <= 32 * 1024 {
        let (_, bytes) = writer.into_parts();
        let bytes = bytes.map_err(|e| e.to_string())?;
        if format!("{:x}", Sha256::digest(&bytes)) != expected { return Ok(None); }
        let original: SyncOperation = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        return Ok(Some(original.payload));
    }
    let mut sink = writer.into_inner().map_err(|e| e.to_string())?;
    if format!("{:x}", sink.hash.clone().finalize()) != expected { return Ok(None); }
    let reference = RuntimeFileSyncReference { contentHash: expected.to_owned(), size: sink.bytes as i64 };
    sink.session.take().expect("streamed original").commit().map_err(|e| e.to_string())?;
    Ok(Some(serde_json::json!({"transactionBlob": reference})))
}

pub(crate) enum BlobFlush { All, File }

pub(crate) fn write_stream(host:&dyn RuntimeStorageHost,path:&str,reference:&RuntimeFileSyncReference,
    write:impl FnOnce(&mut dyn Write)->Result<(),String>)->Result<(),String> {
    if !write_stream_with_flush(host, path, reference, BlobFlush::All, write)? {
        return Err("Synchronization blob changed during serialization".into());
    }
    Ok(())
}

/// Return false only for mismatched bytes. Storage failures leave resumable data intact.
pub(crate) fn write_stream_with_flush(host:&dyn RuntimeStorageHost,path:&str,reference:&RuntimeFileSyncReference,
    flush: BlobFlush, write:impl FnOnce(&mut dyn Write)->Result<(),String>)->Result<bool,String> {
    let mut writer = BufWriter::with_capacity(BUFFER_BYTES, SessionWriter::open(host, path)?);
    write(&mut writer)?;
    writer.flush().map_err(|error| error.to_string())?;
    writer.into_inner().map_err(|error| error.to_string())?.publish(reference, flush)
}

pub(crate) struct VerifiedReader<'a> {
    reader: crate::LegacyTransactionImport::JournalReader<'a>,
    hash: Sha256,
    bytes: u64,
}
impl Read for VerifiedReader<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(bytes)?;
        self.hash.update(&bytes[..count]);
        self.bytes += count as u64;
        Ok(count)
    }
}

pub(crate) fn reader<'a>(host:&'a dyn RuntimeStorageHost,path:&'a str,reference:&RuntimeFileSyncReference)->VerifiedReader<'a> {
    VerifiedReader { reader:crate::LegacyTransactionImport::JournalReader::new(host,path,0,reference.size as u64+1),hash:Sha256::new(),bytes:0 }
}
pub(crate) fn verify_reader(reader:VerifiedReader<'_>,reference:&RuntimeFileSyncReference)->Result<(),String> {
    if reader.bytes!=reference.size as u64 || format!("{:x}",reader.hash.finalize())!=reference.contentHash { return Err("Synchronization blob content hash or size differs".into()); }
    Ok(())
}

pub(crate) fn read_json<T: DeserializeOwned>(host: &dyn RuntimeStorageHost, path: &str,
    reference: &RuntimeFileSyncReference) -> Result<T, String> {
    let inner = reader(host,path,reference);
    let mut reader = BufReader::with_capacity(BUFFER_BYTES, inner);
    let value = serde_json::from_reader(&mut reader).map_err(|e|e.to_string())?;
    verify_reader(reader.into_inner(),reference)?;
    Ok(value)
}
