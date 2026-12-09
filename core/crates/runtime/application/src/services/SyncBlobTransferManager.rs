use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_host_api::{RuntimeStorageHost, RuntimeStorageWriteHost};
use operit_store::RuntimeFileSyncStore::{RuntimeFileSyncReference, RuntimeFileSyncStore};
use operit_util::stream::ReverseStream::ReverseStream;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use sha2::{Digest, Sha256};

const SYNC_BLOB_CHUNK_BYTES: usize = 1024 * 1024;

/// Owns streamed synchronization blob uploads for one CoreNode runtime.
#[derive(Clone)]
pub struct SyncBlobTransferManager {
    storageHost: Arc<dyn RuntimeStorageHost>,
    storageWriteHost: Arc<dyn RuntimeStorageWriteHost>,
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
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        let manager = SyncBlobTransferManager {
            storageHost: host.clone(),
            storageWriteHost: host.clone(),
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
        let storageWriteHost = hostManager.runtimeStorageWriteHost.clone().ok_or_else(|| {
            "RuntimeStorageWriteHost is not registered for blob synchronization".to_string()
        })?;
        Ok(Self {
            storageHost,
            storageWriteHost,
        })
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
            &[RuntimeFileSyncReference { contentHash, size }],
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
        let references: Vec<RuntimeFileSyncReference> =
            serde_json::from_value(references).map_err(|error| error.to_string())?;
        if references.len() > 512 {
            return Err("Synchronization blob manifest exceeds 512 files".into());
        }
        self.receiveBlobs(&references, &mut chunks).await
    }

    /// Uses manifest lengths as file boundaries and rejects incomplete, oversized or trailing bytes.
    async fn receiveBlobs(
        &self,
        references: &[RuntimeFileSyncReference],
        chunks: &mut ReverseStream<Vec<u8>>,
    ) -> Result<(), String> {
        let blobStore = RuntimeFileSyncStore::new(self.storageHost.clone(), RUNTIME_SYNC_DIR_PATH);
        let paths = references
            .iter()
            .map(|reference| blobStore.blobStoragePath(reference))
            .collect::<Result<Vec<_>, _>>()?;
        let mut chunk = Vec::new();
        let mut offset = 0;
        for (index, (reference, blobPath)) in references.iter().zip(paths).enumerate() {
            let expectedSize =
                usize::try_from(reference.size).map_err(|_| "Invalid synchronization blob size")?;
            let mut writer = self
                .storageWriteHost
                .createWriteSession(&blobPath)
                .map_err(|error| {
                    format!("synchronization blob create failed: path={blobPath}: {error}")
                })?;

            let mut received = 0usize;
            let mut hasher = Sha256::new();
            while received < expectedSize {
                if offset == chunk.len() {
                    let Some(next) = chunks.recv().await else {
                        writer.discard().map_err(|error| error.to_string())?;
                        return Err(format!("Synchronization blob is incomplete: expected {expectedSize}, got {received}"));
                    };
                    if next.is_empty() || next.len() > SYNC_BLOB_CHUNK_BYTES {
                        writer.discard().map_err(|error| error.to_string())?;
                        return Err(format!("Synchronization blob chunk must contain 1 to {SYNC_BLOB_CHUNK_BYTES} bytes"));
                    }
                    chunk = next;
                    offset = 0;
                }
                let length = (expectedSize - received).min(chunk.len() - offset);
                let bytes = &chunk[offset..offset + length];
                writer.writeChunk(bytes).map_err(|error| {
                    format!("synchronization blob write failed: path={blobPath} offset={received}: {error}")
                })?;
                hasher.update(bytes);
                received += length;
                offset += length;
            }
            let actualHash = hasher
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            if actualHash != reference.contentHash {
                writer.discard().map_err(|error| error.to_string())?;
                return Err(format!(
                    "synchronization blob hash mismatch: expected {}, got {actualHash}",
                    reference.contentHash
                ));
            }
            if index + 1 == references.len()
                && (offset != chunk.len() || chunks.recv().await.is_some())
            {
                writer.discard().map_err(|error| error.to_string())?;
                return Err("Synchronization blob stream has trailing bytes".into());
            }
            writer.commitFast().map_err(|error| {
                format!(
                    "synchronization blob commit failed: path={blobPath} size={received}: {error}"
                )
            })?;
        }
        if references.is_empty() && chunks.recv().await.is_some() {
            return Err("Synchronization blob stream has trailing bytes".into());
        }
        Ok(())
    }
}
