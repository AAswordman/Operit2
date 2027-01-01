#![allow(non_snake_case)]
use std::io::{BufWriter, Write};
use operit_data_rescue::{ArchiveIo, PendingExport, CHUNK_BYTES};
use std::sync::Arc;

use operit_host_api::ArchiveStagingHost;
use operit_host_api::HostManager::HostManager;
use operit_util::stream::ReverseStream::ReverseStream;
use operit_util::stream::Stream::Stream;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::data::archive::ArchiveSource::ArchiveSource;

const ARCHIVE_UPLOAD_MAX_CHUNK_BYTES: usize = 1024 * 1024;

/// Identifies one immutable archive staged by the runtime-owning host.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct StagedArchive {
    pub archiveId: String,
    pub byteLength: i64,
}

/// Refers to one sealed, file-backed snapshot ready for platform saving.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct StagedArchiveFile {
    pub archive: StagedArchive,
    pub fileReference: String,
}

/// Owns host-backed archive upload and immutable range-source creation.
#[derive(Clone)]
pub struct ArchiveTransferManager {
    archiveStagingHost: Arc<dyn ArchiveStagingHost>,
}

impl ArchiveTransferManager {
    /// Creates an archive transfer manager using the runtime owner's host capabilities.
    pub fn getInstance(hostManager: &HostManager) -> Result<Self, String> {
        let archiveStagingHost = hostManager.archiveStagingHost.clone()
            .ok_or("ArchiveStagingHost is not registered for streamed archive transfers")?;
        Ok(Self { archiveStagingHost })
    }

    /// Creates one host-owned target for a streamed archive upload of an exact byte length.
    pub fn beginArchiveUpload(&self, expectedByteLength: i64) -> Result<String, String> {
        let expectedByteLength = u64::try_from(expectedByteLength)
            .map_err(|_| "Archive byte length must not be negative".to_string())?;
        let archiveId = Uuid::new_v4().simple().to_string();
        self.archiveStagingHost
            .createArchive(&archiveId, expectedByteLength)
            .map_err(|error| error.message)?;
        Ok(archiveId)
    }

    /// Writes one complete caller-owned input stream into an archive upload.
    pub async fn writeArchiveUpload(
        &self,
        archiveId: String,
        mut bytes: ReverseStream<Vec<u8>>,
    ) -> Result<(), String> {
        let mut result = Ok(());
        bytes.collect(&mut |chunk| {
            if result.is_err() { return; }
            result = if chunk.len() > ARCHIVE_UPLOAD_MAX_CHUNK_BYTES {
                Err(format!("Archive upload chunk exceeds the {ARCHIVE_UPLOAD_MAX_CHUNK_BYTES}-byte limit"))
            } else {
                self.archiveStagingHost.appendArchive(&archiveId, &chunk).map_err(|error| error.message)
            };
        }).await;
        result
    }

    /// Seals one uploaded archive after verifying its caller-declared byte length.
    pub fn completeArchiveUpload(
        &self,
        archiveId: String,
        expectedByteLength: i64,
    ) -> Result<StagedArchive, String> {
        self.sealArchive(&archiveId, expectedByteLength)?;
        Ok(StagedArchive { archiveId, byteLength: expectedByteLength })
    }

    /// Removes one host-owned archive upload regardless of its sealed state.
    pub fn discardArchiveUpload(&self, archiveId: String) -> Result<(), String> {
        self.archiveStagingHost
            .removeArchive(&archiveId)
            .map_err(|error| error.message)
    }

    /// Generates and seals a snapshot using a bounded host-backed ZIP output buffer.
    pub(crate) async fn exportArchive(
        &self,
        generate: impl AsyncFnOnce(&mut BufWriter<ArchiveIo>) -> Result<(), String>,
    ) -> Result<StagedArchiveFile, String> {
        let host = &self.archiveStagingHost;
        let id = Uuid::new_v4().simple().to_string();
        let pending = PendingExport::new(host.as_ref(), &id)?;
        let result = async {
            let mut writer = BufWriter::with_capacity(CHUNK_BYTES, ArchiveIo::new(host.clone(), &id, 0));
            generate(&mut writer).await?;
            writer.flush().map_err(|error| error.to_string())?;
            let size = host.sealArchive(&id).map_err(|error| error.message)?;
            let byteLength = i64::try_from(size).map_err(|_| "Snapshot byte length does not fit i64")?;
            Ok(StagedArchiveFile {
                archive: StagedArchive { archiveId: id.clone(), byteLength },
                fileReference: host.archiveFileReference(&id).map_err(|error| error.message)?,
            })
        }.await;
        pending.finish(result)
    }

    /// Opens one sealed archive as a portable range-readable source for runtime consumers.
    pub(crate) fn openStagedArchive(
        &self,
        archive: &StagedArchive,
    ) -> Result<Arc<dyn ArchiveSource>, String> {
        let byteLength = self.sealArchive(&archive.archiveId, archive.byteLength)?;
        Ok(Arc::new(ArchiveIo::new(self.archiveStagingHost.clone(), &archive.archiveId, byteLength)))
    }

    /// Seals an archive and verifies that its persisted length matches the supplied value.
    fn sealArchive(&self, archiveId: &str, expectedByteLength: i64) -> Result<u64, String> {
        let expectedByteLength = u64::try_from(expectedByteLength)
            .map_err(|_| "Archive byte length must not be negative".to_string())?;
        let actualByteLength = self
            .archiveStagingHost
            .sealArchive(archiveId)
            .map_err(|error| error.message)?;
        if actualByteLength != expectedByteLength {
            return Err(format!(
                "Archive byte length does not match the uploaded content: expected {expectedByteLength}, got {actualByteLength}"
            ));
        }
        Ok(actualByteLength)
    }
}

impl ArchiveSource for ArchiveIo {
    /// Return the validated size of the sealed upload.
    fn len(&self) -> Result<u64, String> { Ok(self.byte_length()) }

    /// Use the same checked range reads as offline restore.
    fn readAt(&self, offset: u64, length: usize) -> Result<Vec<u8>, String> {
        self.read_at(offset, length).map_err(|error| error.to_string())
    }
}
