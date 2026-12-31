//! Offline, portable data rescue over Host-owned storage; no Core or database startup.
#![allow(non_snake_case)]

use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::Arc;
use base64::{Engine, engine::general_purpose::STANDARD};
use operit_host_api::ArchiveStagingHost;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

pub mod archive;
pub mod plugins;
pub mod secrets;
pub mod snapshot;

pub const CHUNK_BYTES: usize = 64 * 1024;
const MAX_METADATA_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILES: usize = 500_000;

/// Measures completed work within one explicit maintenance stage.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RescueProgress {
    pub phase: String,
    pub completed: u64,
    pub total: Option<u64>,
    pub unit: String,
}
impl RescueProgress {
    /// Creates a stage counter whose total is known or still being enumerated.
    pub fn new(phase: &str, total: Option<u64>, unit: &str) -> Self {
        Self { phase: phase.into(), completed: 0, total, unit: unit.into() }
    }
    /// Advances only after the corresponding work has succeeded.
    pub fn advance(&mut self, host: &dyn RescueHost, amount: u64) {
        self.completed += amount;
        host.report_progress(self.clone());
    }
}

/// Adds declared byte lengths without accepting integer overflow.
pub fn payload_bytes(files: &[RescueFile]) -> Result<u64, String> {
    files.iter().try_fold(0u64, |total, file| total.checked_add(file.byte_length).ok_or_else(|| "Payload size overflow".into()))
}

/// Describes one regular file without opening its database or interpreting its contents.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RescueFile {
    pub path: String,
    pub byte_length: u64,
    pub sha256: String,
}

/// Declares every verified payload and the Host layout required to restore it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RescueManifest {
    pub format: String,
    pub version: u32,
    pub layout: String,
    pub files: Vec<RescueFile>,
    pub metadata: Value,
}

/// Owns offline storage, exclusive access, and publication of fully staged imports.
pub trait RescueHost: Send + Sync {
    /// Publishes measured work without waiting for a UI request.
    fn report_progress(&self, progress: RescueProgress);
    /// Identifies the physical storage representation independently of the UI platform.
    fn layout(&self) -> &str;
    /// Describes the selected roots, identities, and any interrupted publication.
    fn describe(&self) -> Result<Value, String>;
    /// Lists every selected file, including bootstrap records and portable secret values.
    fn list_files(&self) -> Result<Vec<RescueFile>, String>;
    /// Reads a bounded range without allocating the entire source file.
    fn read_file(&self, path: &str, offset: u64, length: usize) -> Result<Vec<u8>, String>;
    /// Preserves source access failures so export can omit one file without aborting its siblings.
    fn read_export_file(&self, path: &str, offset: u64, length: usize) -> Result<Vec<u8>, archive::ArchiveReadError>;
    /// Describes only files actually copied, keeping Host node metadata consistent with ZIP membership.
    fn export_metadata(&self, files: &[RescueFile]) -> Result<Value, String>;
    /// Supplies plaintext preferences for export through the Host storage contract.
    fn export_preferences(&self, path: &str) -> Result<Option<Vec<u8>>, String>;
    /// Selects portable payloads and matching Host metadata after archive integrity validation.
    fn filter_import_manifest(&self, _manifest: &mut RescueManifest) -> Result<(), String> { Ok(()) }
    /// Creates an isolated destination owned by this import identifier.
    fn begin_restore(&self, id: &str, manifest: &RescueManifest) -> Result<(), String>;
    /// Appends a verified payload chunk to its isolated destination.
    fn write_restore(&self, id: &str, path: &str, chunk: &[u8]) -> Result<(), String>;
    /// Durably completes one staged file, including empty files.
    fn finish_restore_file(&self, id: &str, path: &str) -> Result<(), String>;
    /// Publishes the staged import under a durable maintenance journal.
    fn commit_restore(&self, id: &str, manifest: &RescueManifest) -> Result<Value, String>;
    /// Resumes an explicitly requested interrupted publication from its journal.
    fn resume_restore(&self) -> Result<Value, String>;
    /// Abandons a pending import and restores the retained pre-import data.
    fn abort_restore(&self) -> Result<Value, String> {
        Err("This Host cannot abort a pending import".into())
    }
    /// Removes only uncommitted files owned by this import identifier.
    fn discard_restore(&self, id: &str) -> Result<(), String>;
}

/// Executes only offline operations and keeps staged archives outside selected data roots.
pub struct DataRescue {
    pub host: Arc<dyn RescueHost>,
    pub archives: Arc<dyn ArchiveStagingHost>,
}

impl DataRescue {
    /// Dispatches a typed operation without ever constructing an application runtime.
    pub fn execute(&self, request: Value) -> Result<Value, String> {
        match string(&request, "operation")? {
            "describe" => self.host.describe(),
            "export" => self.export(),
            "beginUpload" => {
                let id = uuid::Uuid::new_v4().to_string();
                let length = request["byteLength"].as_u64().ok_or("byteLength is required")?;
                if length == 0 { return Err("The selected archive is empty".into()); }
                self.archives.createArchive(&id, length).map_err(text)?;
                Ok(json!({"archiveId": id}))
            }
            "uploadChunk" => {
                let bytes = STANDARD.decode(string(&request, "bytes")?).map_err(text)?;
                if bytes.len() > CHUNK_BYTES { return Err("Upload chunk exceeds 64 KiB".into()); }
                self.archives.appendArchive(archive_id(&request)?, &bytes).map_err(text)?;
                Ok(Value::Null)
            }
            "sealUpload" => Ok(json!({"byteLength": self.archives.sealArchive(archive_id(&request)?).map_err(text)?})),
            "inspect" => Ok(serde_json::to_value(self.inspect(archive_id(&request)?)?).map_err(text)?),
            "restore" => self.restore(archive_id(&request)?),
            "resumeRestore" => self.host.resume_restore(),
            "abortRestore" => self.host.abort_restore(),
            "verifyFiles" => {
                let manifest: RescueManifest = serde_json::from_value(request["manifest"].clone()).map_err(text)?;
                self.verify_storage_manifest(&manifest)?;
                Ok(Value::Null)
            }
            "discardArchive" => {
                self.archives.removeArchive(archive_id(&request)?).map_err(text)?;
                Ok(Value::Null)
            }
            _ => Err("Unknown data rescue operation".into()),
        }
    }

    /// Streams portable payloads and their integrity manifest into Host staging.
    pub fn export(&self) -> Result<Value, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let pending = PendingExport::new(self.archives.as_ref(), &id)?;
        pending.finish(self.write_export(&id))
    }

    /// Rechecks persisted staged payloads through the Host before resuming publication.
    pub fn verify_storage_manifest(&self, manifest: &RescueManifest) -> Result<(), String> {
        if manifest.format != "operit.data-rescue" || manifest.version != 1 || manifest.layout != self.host.layout() {
            return Err("Unsupported staged rescue manifest".into());
        }
        validate_files(&manifest.files)?;
        let mut progress = RescueProgress::new("verifyRestored", Some(payload_bytes(&manifest.files)?), "bytes");
        self.host.report_progress(progress.clone());
        for file in &manifest.files {
            let mut offset = 0;
            let mut hash = Sha256::new();
            while offset < file.byte_length {
                let count = (file.byte_length - offset).min(CHUNK_BYTES as u64) as usize;
                let bytes = self.host.read_file(&file.path, offset, count)?;
                if bytes.len() != count { return Err(format!("Staged payload is truncated: {}", file.path)); }
                hash.update(&bytes);
                offset += count as u64;
                progress.advance(self.host.as_ref(), count as u64);
            }
            if !self.host.read_file(&file.path, offset, 1)?.is_empty() || format!("{:x}", hash.finalize()) != file.sha256 {
                return Err(format!("Staged payload integrity check failed: {}", file.path));
            }
        }
        Ok(())
    }

    /// Hashes each exported payload while writing its portable archive entry.
    fn write_export(&self, id: &str) -> Result<Value, String> {
        self.host.report_progress(RescueProgress::new("scan", None, "files"));
        let manifest = archive::write_archive_with_skips(
            ArchiveIo::new(self.archives.clone(), id, 0), self.host.layout(),
            |files| self.host.export_metadata(files), self.host.list_files()?,
            |path, offset, length| self.host.read_export_file(path, offset, length),
            |file| self.host.export_preferences(&file.path),
            |progress| self.host.report_progress(progress),
        )?;
        let byte_length = self.archives.sealArchive(id).map_err(text)?;
        let reference = self.archives.archiveFileReference(id).map_err(text)?;
        self.host.report_progress(RescueProgress { phase: "finalizeExport".into(), completed: 3, total: Some(3), unit: "items".into() });
        Ok(json!({"archiveId": id, "byteLength": byte_length, "fileReference": reference, "fileCount": manifest.files.len()}))
    }

    /// Verifies every archive entry and checks exact membership before exposing a preview.
    pub fn inspect(&self, id: &str) -> Result<RescueManifest, String> {
        let length = self.archives.sealArchive(id).map_err(text)?;
        let mut zip = ZipArchive::new(ArchiveIo::new(self.archives.clone(), id, length)).map_err(text)?;
        let mut manifest = archive::inspect_archive(&mut zip, self.host.layout(), |progress| self.host.report_progress(progress))?;
        self.host.filter_import_manifest(&mut manifest)?;
        Ok(manifest)
    }

    /// Verifies the entire archive, stages complete files, then publishes one explicit restore.
    pub fn restore(&self, id: &str) -> Result<Value, String> {
        let manifest = self.inspect(id)?;
        let restore_id = uuid::Uuid::new_v4().to_string();
        if let Err(error) = self.host.begin_restore(&restore_id, &manifest) {
            let cleanup = self.host.discard_restore(&restore_id);
            return match cleanup {
                Ok(()) => Err(error),
                Err(cleanup_error) => Err(format!("{error}; staging cleanup failed: {cleanup_error}")),
            };
        }
        let result = self.stage_restore(id, &restore_id, &manifest);
        if let Err(error) = result {
            self.host.discard_restore(&restore_id).map_err(|cleanup| format!("{error}; staging cleanup failed: {cleanup}"))?;
            return Err(error);
        }
        self.host.commit_restore(&restore_id, &manifest)
    }

    /// Rechecks each payload while streaming it into isolated Host destinations.
    fn stage_restore(&self, id: &str, restore_id: &str, manifest: &RescueManifest) -> Result<(), String> {
        let length = self.archives.sealArchive(id).map_err(text)?;
        let mut zip = ZipArchive::new(ArchiveIo::new(self.archives.clone(), id, length)).map_err(text)?;
        let mut progress = RescueProgress::new("restore", Some(payload_bytes(&manifest.files)?), "bytes");
        self.host.report_progress(progress.clone());
        for file in &manifest.files {
            archive::read_payload(&mut zip, file, |chunk| {
                self.host.write_restore(restore_id, &file.path, chunk)?;
                progress.advance(self.host.as_ref(), chunk.len() as u64);
                Ok(())
            })?;
            self.host.finish_restore_file(restore_id, &file.path)?;
        }
        Ok(())
    }
}

/// Validates one payload path before it reaches any Host filesystem operation.
pub fn validate_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > 4096 || path.contains('\\') || path.contains(':') || path.contains('\0') ||
        path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(format!("Invalid rescue path: {path}"));
    }
    Ok(())
}

/// Rejects duplicate, excessive, or malformed manifest records.
fn validate_files(files: &[RescueFile]) -> Result<(), String> {
    if files.len() > MAX_FILES { return Err("Archive exceeds the file count limit".into()); }
    let mut paths = BTreeSet::new();
    for file in files {
        validate_path(&file.path)?;
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(format!("Invalid SHA-256 digest: {}", file.path));
        }
        if !paths.insert(file.path.as_str()) { return Err(format!("Duplicate rescue path: {}", file.path)); }
    }
    validate_ancestors(&paths)?;
    Ok(())
}

/// Validates source paths before their authenticated digests are computed.
fn validate_source_files(files: &[RescueFile]) -> Result<(), String> {
    if files.len() > MAX_FILES { return Err("Archive exceeds the file count limit".into()); }
    let mut paths = BTreeSet::new();
    for file in files {
        validate_path(&file.path)?;
        if !paths.insert(file.path.as_str()) { return Err(format!("Duplicate rescue path: {}", file.path)); }
    }
    validate_ancestors(&paths)?;
    Ok(())
}

/// Rejects file ancestors even when sibling names separate them in lexical order.
fn validate_ancestors(paths: &BTreeSet<&str>) -> Result<(), String> {
    for path in paths {
        for (index, _) in path.match_indices('/') {
            if paths.contains(&path[..index]) {
                return Err(format!("Rescue paths overlap: {} and {}", &path[..index], path));
            }
        }
    }
    Ok(())
}

/// Extracts an exact string field from a structured command.
fn string<'a>(request: &'a Value, field: &str) -> Result<&'a str, String> {
    request[field].as_str().ok_or_else(|| format!("Missing string field: {field}"))
}

/// Accepts only UUID identifiers issued by the archive service.
fn archive_id(request: &Value) -> Result<&str, String> {
    let id = string(request, "archiveId")?;
    uuid::Uuid::parse_str(id).map_err(text)?;
    Ok(id)
}

/// Converts a concrete error without hiding its original diagnostic text.
fn text(error: impl std::fmt::Display) -> String { error.to_string() }

/// Owns export cleanup until a sealed archive has been handed to the caller.
pub struct PendingExport<'a> {
    host: &'a dyn ArchiveStagingHost,
    id: Option<&'a str>,
}

impl<'a> PendingExport<'a> {
    /// Acquire cleanup responsibility only after the host accepts the ID.
    pub fn new(host: &'a dyn ArchiveStagingHost, id: &'a str) -> Result<Self, String> {
        host.createExportArchive(id).map_err(text)?;
        Ok(Self { host, id: Some(id) })
    }

    /// Preserve both errors when explicit cleanup fails.
    pub fn finish<T>(mut self, result: Result<T, String>) -> Result<T, String> {
        if let (Some(id), Err(error)) = (self.id.take(), &result) {
            self.host.removeArchive(id).map_err(|cleanup| format!("{error}; archive cleanup failed: {cleanup}"))?;
        }
        result
    }
}

impl Drop for PendingExport<'_> {
    /// Release the archive when an asynchronous export is cancelled.
    fn drop(&mut self) {
        if let Some(id) = self.id {
            if let Err(error) = self.host.removeArchive(id) {
                operit_host_api::logHostError("ArchiveTransfer", &error.message);
            }
        }
    }
}

/// Adapts Host-owned bounded staging to the standard ZIP seekable I/O contract.
pub struct ArchiveIo { host: Arc<dyn ArchiveStagingHost>, id: String, position: u64, length: u64 }
impl ArchiveIo {
    /// Creates an independent cursor over one staged archive.
    pub fn new(host: Arc<dyn ArchiveStagingHost>, id: &str, length: u64) -> Self {
        Self { host, id: id.into(), position: 0, length }
    }

    /// Return the current archive size without querying the host again.
    pub fn byte_length(&self) -> u64 { self.length }

    /// Check host reads against the sealed length shared by both import paths.
    pub fn read_at(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        let remaining = self.length.checked_sub(offset).ok_or_else(|| io::Error::other("Archive offset outside upload"))?;
        let count = remaining.min(length as u64) as usize;
        let bytes = self.host.readArchive(&self.id, offset, count).map_err(io::Error::other)?;
        if bytes.len() != count { return Err(io::Error::other("Truncated staged archive")); }
        Ok(bytes)
    }
}
impl Read for ArchiveIo {
    /// Reads at most one bounded Host range and advances this cursor.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = buffer.len().min(CHUNK_BYTES).min(self.length.saturating_sub(self.position) as usize);
        if count == 0 { return Ok(0); }
        let bytes = self.read_at(self.position, count)?;
        buffer[..count].copy_from_slice(&bytes);
        self.position += count as u64;
        Ok(count)
    }
}
impl Write for ArchiveIo {
    /// Writes ZIP payloads and header updates in bounded Host chunks.
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        for chunk in buffer.chunks(CHUNK_BYTES) {
            let next = self.position.checked_add(chunk.len() as u64).ok_or_else(|| io::Error::other("Snapshot size overflow"))?;
            self.host.writeExportArchive(&self.id, self.position, chunk).map_err(io::Error::other)?;
            self.position = next;
            self.length = self.length.max(self.position);
        }
        Ok(buffer.len())
    }
    /// Leaves durability to the Host archive sealing operation.
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
impl Seek for ArchiveIo {
    /// Rejects cursor overflow and negative ZIP seeks explicitly.
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let position = match from {
            SeekFrom::Start(value) => i128::from(value),
            SeekFrom::Current(delta) => i128::from(self.position) + i128::from(delta),
            SeekFrom::End(delta) => i128::from(self.length) + i128::from(delta),
        };
        if position > i128::from(self.length) { return Err(io::Error::other("Snapshot seek is outside the output")); }
        self.position = u64::try_from(position).map_err(io::Error::other)?;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rejects traversal, platform separators, and empty path segments.
    #[test]
    fn rescue_paths_reject_boundary_escapes() {
        for path in ["", "runtime/../secret", "runtime\\file", "runtime//file", "runtime/:file"] {
            assert!(validate_path(path).is_err(), "accepted invalid path: {path}");
        }
        assert!(validate_path("runtime/identities/a/data.bin").is_ok());
    }

    /// Rejects malformed digests and namespace prefix collisions in manifests.
    #[test]
    fn manifests_require_exact_authenticated_files() {
        let valid = RescueFile { path: "runtime/file".into(), byte_length: 0, sha256: "0".repeat(64) };
        assert!(validate_files(std::slice::from_ref(&valid)).is_ok());
        let invalid_digest = RescueFile { sha256: "x".repeat(64), ..valid.clone() };
        assert!(validate_files(std::slice::from_ref(&invalid_digest)).is_err());
        let collision = [
            valid,
            RescueFile { path: "runtime/file-sibling".into(), byte_length: 0, sha256: "0".repeat(64) },
            RescueFile { path: "runtime/file/child".into(), byte_length: 0, sha256: "0".repeat(64) },
        ];
        assert!(validate_files(&collision).is_err());
    }
}
