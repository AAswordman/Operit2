use operit_util::in_flight::{Claim, InFlight};
use std::sync::{Arc, LazyLock};
use sha2::{Digest, Sha256};

use operit_host_api::HostManager::HostManager;
use operit_host_api::RuntimeStorageHost;
use operit_store::RuntimeFileSyncStore::{BlobTransfer, RuntimeFileSyncReference, RuntimeFileSyncStore, SYNC_BLOB_CHUNK_BYTES};
use operit_util::stream::ReverseStream::ReverseStream;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;

static LIVE_UPLOADS: LazyLock<InFlight> = LazyLock::new(InFlight::default);

/// Only the owner may append or publish. A previous writer may have advanced since discovery.
fn stage_blob(host: &dyn RuntimeStorageHost, directory: &str, checkpoint: Option<&(i64, String)>, offset: i64)
    -> Result<Claim<'static>, String> {
    if let Some((_, path)) = checkpoint.filter(|(size, _)| *size == offset) {
        if let Ok(file) = LIVE_UPLOADS.claim(path) {
            let entries = host.list(directory).map_err(|e| e.to_string())?;
            if entries.iter().any(|entry| entry.path == *path && entry.size == offset) {
                return Ok(file);
            }
        }
    }
    LIVE_UPLOADS.claim(&format!("{directory}/{}.part", uuid::Uuid::new_v4()))
        .map_err(|_| "Synchronization blob staging path already in use".into())
}

/// Owns streamed synchronization blob uploads for one CoreNode runtime.
#[derive(Clone)]
pub struct SyncBlobTransferManager {
    storageHost: Arc<dyn RuntimeStorageHost>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Streams bounded input through the production receiver using temporary native storage.
    async fn receive(
        contents: &[&[u8]],
        chunks: Vec<Vec<u8>>,
    ) -> (
        std::path::PathBuf,
        Arc<operit_host_native_storage::NativeRuntimeStorageHost>,
        Vec<RuntimeFileSyncReference>,
        Result<(), String>,
    ) {
        let root = std::env::temp_dir().join(format!("operit-blob-batch-{}", uuid::Uuid::new_v4()));
        // A rejected stream can finish before the host performs its first write.
        std::fs::create_dir(&root).unwrap();
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        let manager = SyncBlobTransferManager {
            storageHost: host.clone(),
        };
        let references = contents
            .iter()
            .map(|bytes| RuntimeFileSyncReference {
                contentHash: format!("{:x}", Sha256::digest(bytes)),
                size: bytes.len() as i64,
            })
            .collect::<Vec<_>>();
        let (mut sender, input) = ReverseStream::channel();
        let send = async move {
            for chunk in chunks {
                if sender.send(chunk).await.is_err() {
                    break;
                }
            }
            sender.close();
        };
        let (result, _) = tokio::join!(
            manager.syncReceiveBlobs(serde_json::to_value(&references).unwrap(), input),
            send
        );
        (root, host, references, result)
    }

    /// Every file keeps its own hash, including empty and multichunk contents.
    #[tokio::test]
    async fn batch_blobs_preserve_independent_contents() {
        let (root, host, references, result) = receive(
            &[b"", b"first", b"second"],
            vec![b"fi".to_vec(), b"rst".to_vec(), b"second".to_vec()],
        )
        .await;
        result.unwrap();
        for (reference, expected) in references.iter().zip([b"".as_slice(), b"first", b"second"]) {
            assert_eq!(
                host.readBytes(&format!("runtime/sync/blobs/{}", reference.contentHash))
                    .unwrap(),
                expected
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Transport frames may cross file boundaries without combining file identities.
    #[tokio::test]
    async fn combined_chunks_split_at_manifest_boundaries() {
        let (root, host, references, result) = receive(
            &[b"first", b"", b"second"],
            vec![b"firstsec".to_vec(), b"ond".to_vec()],
        )
        .await;
        result.unwrap();
        for (reference, expected) in references.iter().zip([b"first".as_slice(), b"", b"second"]) {
            assert_eq!(
                host.readBytes(&format!("runtime/sync/blobs/{}", reference.contentHash))
                    .unwrap(),
                expected
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Truncation and hash failures preserve completed files and never publish a partial successor.
    #[tokio::test]
    async fn failed_batch_retains_only_verified_files() {
        for chunks in [
            vec![b"first".to_vec(), b"sec".to_vec()],
            vec![b"first".to_vec(), b"xxxxxx".to_vec()],
            vec![b"first".to_vec(), b"second!".to_vec()],
            vec![b"first".to_vec(), b"second".to_vec(), b"trailing".to_vec()],
        ] {
            let (root, host, references, result) = receive(&[b"first", b"second"], chunks).await;
            assert!(result.is_err());
            assert!(host
                .exists(&format!("runtime/sync/blobs/{}", references[0].contentHash))
                .unwrap());
            assert!(!host
                .exists(&format!("runtime/sync/blobs/{}", references[1].contentHash))
                .unwrap());
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// A recreated receiver needs only the suffix, and a corrupt prefix can never be published.
    #[tokio::test]
    async fn interrupted_blob_resumes_from_complete_blocks_and_verifies_the_prefix() {
        let mut content = vec![0x31; SYNC_BLOB_CHUNK_BYTES];
        content.extend_from_slice(b"suffix");
        for corrupt in [false, true] {
            let (root, host, references, result) = receive(&[&content], vec![
                content[..17].to_vec(), content[17..SYNC_BLOB_CHUNK_BYTES + 2].to_vec(),
            ]).await;
            assert!(result.is_err());
            let reference = &references[0];
            let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
            assert!(!files.hasBlob(reference).await.unwrap());
            let offset = files.blobResumeOffset(reference).unwrap();
            assert_eq!(offset, SYNC_BLOB_CHUNK_BYTES as i64);
            if corrupt {
                let (_, path) = files.blobCheckpoint(reference, |_| false).unwrap().unwrap();
                host.writeBytes(&path, &vec![0; SYNC_BLOB_CHUNK_BYTES]).unwrap();
            }
            let manager = SyncBlobTransferManager { storageHost: host.clone() };
            let manifest = serde_json::json!([BlobTransfer { reference: reference.clone(), offset }]);
            let (mut sender, input) = ReverseStream::channel();
            let (result, _) = tokio::join!(manager.syncReceiveBlobs(manifest, input), async {
                sender.send(content[offset as usize..].to_vec()).await.unwrap();
                sender.close();
            });
            assert_eq!(result.is_ok(), !corrupt, "{result:?}");
            assert_eq!(files.hasBlob(reference).await.unwrap(), !corrupt);
            if !corrupt { assert_eq!(files.readBlob(reference).await.unwrap(), content); }
            assert_eq!(files.blobResumeOffset(reference).unwrap(), 0);
            drop((manager, files, host));
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// A legacy suffix must neither advertise an offset nor displace a shorter, valid prefix.
    #[tokio::test]
    async fn resume_ignores_legacy_suffix_files() {
        let block = SYNC_BLOB_CHUNK_BYTES;
        let mut content = vec![1; block];
        content.extend(vec![2; 2_147_801]);
        let (root, host, references, _) = receive(&[&content], vec![]).await;
        let reference = &references[0];
        let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let directory = files.partialBlobDirectory(reference).unwrap();
        host.writeBytes(&format!("{directory}/legacy.part"), &content[block..]).unwrap();
        assert_eq!(files.blobResumeOffset(reference).unwrap(), 0);
        host.writeBytes(&format!("{directory}/valid.part"), &content[..block]).unwrap();
        let offset = files.blobResumeOffset(reference).unwrap();
        assert_eq!(offset, block as i64);

        let manager = SyncBlobTransferManager { storageHost: host.clone() };
        let manifest = serde_json::json!([BlobTransfer { reference: reference.clone(), offset }]);
        let (mut sender, input) = ReverseStream::channel();
        let (result, _) = tokio::join!(manager.syncReceiveBlobs(manifest, input), async {
            for chunk in content[offset as usize..].chunks(block) {
                sender.send(chunk.to_vec()).await.unwrap();
            }
            sender.close();
        });
        result.unwrap();
        assert_eq!(files.readBlob(reference).await.unwrap(), content);
        drop((manager, files, host));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A second sender cannot take a live prefix or append a suffix after publication.
    #[tokio::test]
    async fn concurrent_resume_finishes_without_taking_the_live_prefix() {
        let mut content = vec![7; SYNC_BLOB_CHUNK_BYTES];
        content.extend_from_slice(b"tail");
        let (root, host, references, _) = receive(&[&content], vec![]).await;
        let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let first = SyncBlobTransferManager { storageHost: host.clone() };
        let second = first.clone();
        let (mut sender, input) = ReverseStream::channel();
        let mut active = Box::pin(first.syncReceiveBlobs(serde_json::json!(references), input));
        sender.send(content[..SYNC_BLOB_CHUNK_BYTES].to_vec()).await.unwrap();
        assert!(futures_util::poll!(&mut active).is_pending());
        let reference = &references[0];
        let offset = files.blobResumeOffset(reference).unwrap();
        assert_eq!(offset, SYNC_BLOB_CHUNK_BYTES as i64);
        let (mut peer, input) = ReverseStream::channel();
        let manifest = serde_json::json!([BlobTransfer { reference: reference.clone(), offset }]);
        peer.send(b"tail".to_vec()).await.unwrap();
        peer.close();
        second.syncReceiveBlobs(manifest, input).await.unwrap();
        assert_eq!(files.readBlob(reference).await.unwrap(), content);
        assert_eq!(files.blobResumeOffset(reference).unwrap(), offset);
        sender.send(b"tail".to_vec()).await.unwrap();
        sender.close();
        active.await.unwrap();
        assert_eq!(files.readBlob(reference).await.unwrap(), content);
        assert!(host.list(&files.partialBlobDirectory(reference).unwrap()).unwrap().is_empty());
        drop((first, second, files, host));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Multiple checkpoints and a full final block must publish in original byte order.
    #[tokio::test]
    async fn complete_blocks_publish_in_order_across_frame_boundaries() {
        let mut content = vec![1; SYNC_BLOB_CHUNK_BYTES];
        content.extend(vec![2; SYNC_BLOB_CHUNK_BYTES]);
        content.extend(vec![3; SYNC_BLOB_CHUNK_BYTES]);
        let chunks = content.chunks(SYNC_BLOB_CHUNK_BYTES - 7).map(<[u8]>::to_vec).collect();
        let (root, host, references, result) = receive(&[&content], chunks).await;
        result.unwrap();
        let files = RuntimeFileSyncStore::new(host, RUNTIME_SYNC_DIR_PATH);
        assert_eq!(files.readBlob(&references[0]).await.unwrap(), content);
        assert_eq!(files.blobResumeOffset(&references[0]).unwrap(), 0);
        drop(files);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Invalid trailing data cannot publish even a fully received single file.
    #[tokio::test]
    async fn trailing_data_does_not_publish_the_last_file() {
        let (root, host, references, result) =
            receive(&[b"abc"], vec![b"abc".to_vec(), b"extra".to_vec()]).await;
        assert!(result.is_err());
        assert!(!host
            .exists(&format!("runtime/sync/blobs/{}", references[0].contentHash))
            .unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }
}

impl SyncBlobTransferManager {
    /// Creates a synchronization blob transfer manager over the runtime storage host.
    #[allow(non_snake_case)]
    pub fn getInstance(hostManager: &HostManager) -> Result<Self, String> {
        let storageHost = hostManager.runtimeStorageHost.clone().ok_or_else(|| {
            "RuntimeStorageHost is not registered for blob synchronization".to_string()
        })?;
        Ok(Self { storageHost })
    }

    /// Receives and verifies one complete content-addressed blob through a push stream.
    #[allow(non_snake_case)]
    pub async fn syncReceiveBlob(
        &self,
        contentHash: String,
        size: i64,
        mut chunks: ReverseStream<Vec<u8>>,
    ) -> Result<(), String> {
        self.receiveBlobs(
            &[BlobTransfer { reference: RuntimeFileSyncReference { contentHash, size }, offset: 0 }],
            &mut chunks,
        )
        .await
    }

    /// Receives a bounded manifest through one stream while committing each verified file independently.
    pub async fn syncReceiveBlobs(
        &self,
        references: serde_json::Value,
        mut chunks: ReverseStream<Vec<u8>>,
    ) -> Result<(), String> {
        let references: Vec<BlobTransfer> =
            serde_json::from_value(references).map_err(|error| error.to_string())?;
        if references.len() > 512 {
            return Err("Synchronization blob manifest exceeds 512 files".into());
        }
        self.receiveBlobs(&references, &mut chunks).await
    }

    /// Uses manifest lengths as file boundaries and rejects incomplete, oversized or trailing bytes.
    async fn receiveBlobs(
        &self,
        references: &[BlobTransfer],
        chunks: &mut ReverseStream<Vec<u8>>,
    ) -> Result<(), String> {
        let blobStore = RuntimeFileSyncStore::new(self.storageHost.clone(), RUNTIME_SYNC_DIR_PATH);
        for transfer in references { transfer.validate()?; }
        let mut chunk = Vec::new();
        let mut position = 0;
        let mut block = Vec::new();
        for (index, transfer) in references.iter().enumerate() {
            let reference = &transfer.reference;
            let large = reference.size > SYNC_BLOB_CHUNK_BYTES as i64;
            let host = self.storageHost.as_ref();
            let storage_error = |e: operit_host_api::HostError| e.to_string();
            let target = blobStore.blobStoragePath(reference).await?;
            let directory = blobStore.partialBlobDirectory(reference)?;
            let checkpoint = if transfer.offset > 0 {
                blobStore.blobCheckpoint(reference, |path| LIVE_UPLOADS.contains(path))?
                    .filter(|(size, _)| *size >= transfer.offset)
            } else { None };
            let published = large && host.exists(&target).map_err(storage_error)?;
            let staged = if large && !published {
                Some(stage_blob(host, &directory, checkpoint.as_ref(), transfer.offset)?)
            } else { None };
            let mut hash = Sha256::new();
            if transfer.offset > 0 {
                let mut source = if published { &target } else {
                    &checkpoint.as_ref().ok_or("Missing synchronization blob prefix")?.1
                };
                for offset in (0..transfer.offset).step_by(SYNC_BLOB_CHUNK_BYTES) {
                    let read = |path: &str| host.readBytesRange(path, offset as u64, SYNC_BLOB_CHUNK_BYTES);
                    // Atomic publication moves the source to its content-addressed name.
                    let bytes = match read(source) {
                        Err(_) if source != &target && !host.exists(source).map_err(storage_error)?
                            && host.exists(&target).map_err(storage_error)? => {
                            source = &target;
                            read(source)
                        }
                        result => result,
                    }.map_err(storage_error)?;
                    if bytes.len() != SYNC_BLOB_CHUNK_BYTES { return Err("Incomplete synchronization blob prefix".into()); }
                    hash.update(&bytes);
                    if let Some(file) = staged.as_ref().filter(|file| file.key() != source.as_str()) {
                        host.appendBytes(file.key(), &bytes).map_err(storage_error)?;
                    }
                }
            }
            let mut offset = transfer.offset;
            loop {
                let length = (reference.size - offset).min(SYNC_BLOB_CHUNK_BYTES as i64) as usize;
                block.clear();
                while block.len() < length {
                    if position == chunk.len() {
                        chunk = chunks.recv().await.ok_or("Synchronization blob is incomplete")?;
                        if chunk.is_empty() || chunk.len() > SYNC_BLOB_CHUNK_BYTES {
                            return Err("Invalid synchronization blob chunk length".into());
                        }
                        position = 0;
                    }
                    let count = (length - block.len()).min(chunk.len() - position);
                    block.extend_from_slice(&chunk[position..position + count]);
                    position += count;
                }
                hash.update(&block);
                offset += length as i64;
                if offset == reference.size { break; }
                if let Some(file) = &staged { host.appendBytes(file.key(), &block).map_err(storage_error)?; }
            }
            if index + 1 == references.len() && (position != chunk.len() || chunks.recv().await.is_some()) {
                return Err("Synchronization blob stream has trailing bytes".into());
            }
            if format!("{:x}", hash.finalize()) != reference.contentHash {
                if let Some(file) = &staged { host.delete(file.key(), false).map_err(storage_error)?; }
                return Err("Synchronization blob hash mismatch".into());
            }
            if let Some(file) = staged {
                let path = file.key();
                if host.exists(&target).map_err(storage_error)? {
                    host.delete(path, false).map_err(storage_error)?;
                    continue;
                }
                host.appendBytes(path, &block).map_err(storage_error)?;
                let entries = host.list(&directory).map_err(storage_error)?;
                if !entries.iter().any(|entry| entry.path == path && entry.size == reference.size) {
                    return Err("Synchronization blob staged size mismatch".into());
                }
                host.publishFile(path, &target).map_err(storage_error)?;
            } else if !large {
                host.writeBytes(&target, &block).map_err(storage_error)?;
            }
        }
        if references.is_empty() && chunks.recv().await.is_some() {
            return Err("Synchronization blob stream has trailing bytes".into());
        }
        Ok(())
    }
}
