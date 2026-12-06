mod grep;
mod bundled_resources;
pub use bundled_resources::{ArchiveBundledResourceHost, DirectoryBundledResourceHost};

pub use grep::grepCode;

/// Preserves walker I/O error kinds for the shared file scan policy.
fn scanWalkEntry(entry: Result<ignore::DirEntry, ignore::Error>) -> operit_host_contract::HostResult<Option<ignore::DirEntry>> {
    match entry {
        Ok(entry) => Ok(Some(entry)),
        Err(error) => {
            let Some(io) = error.io_error() else { return Err(HostError::new(format!("walk error: {error}"))); };
            let typed = HostError::from(std::io::Error::new(io.kind(), error.to_string()));
            operit_host_contract::FileScan::readPath("file search", Err(typed))
        }
    }
}

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

use globset::GlobBuilder;
use ignore::WalkBuilder;
use operit_host_contract::{
    FileEntry, FileExistence, FileInfo, FileSystemHost, FindFilesRequest, GrepCodeRequest,
    GrepCodeResult, HostEnvironmentDescriptor, HostError, HostResult,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Keeps a native append descriptor open without buffering log records in user space.
pub struct NativeFileAppendHandle {
    file: File,
    length: u64,
}

impl NativeFileAppendHandle {
    /// Opens one append-only file and reads its starting size once.
    pub fn open(path: &str) -> HostResult<Box<dyn operit_host_contract::FileAppendHandle>> {
        let file = fs::OpenOptions::new().create(true).append(true).open(path)?;
        let length = file.metadata()?.len();
        Ok(Box::new(Self { file, length }))
    }
}

impl operit_host_contract::FileAppendHandle for NativeFileAppendHandle {
    /// Returns the byte count maintained by the sole writer.
    fn byteLength(&self) -> u64 {
        self.length
    }

    /// Appends directly to the descriptor; failed handles must be discarded by the owner.
    fn append(&mut self, content: &[u8]) -> HostResult<()> {
        self.file.write_all(content)?;
        self.length += content.len() as u64;
        Ok(())
    }
}

#[cfg(test)]
mod append_tests {
    use super::*;

    /// Preserves existing bytes and closes the descriptor before rotating the file on Windows too.
    #[test]
    fn append_handle_preserves_bytes_and_reopens_after_rotation() {
        let directory = std::env::temp_dir().join(format!(
            "operit-append-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("operit.log");
        let archive = directory.join("operit.log.1");
        fs::write(&path, b"previous\n").unwrap();
        {
            let mut writer = NativeFileAppendHandle::open(path.to_str().unwrap()).unwrap();
            assert_eq!(writer.byteLength(), 9);
            writer.append(b"next\n").unwrap();
            writer.append(b"last\n").unwrap();
            assert_eq!(writer.byteLength(), 19);
            assert_eq!(fs::read(&path).unwrap(), b"previous\nnext\nlast\n");
        }
        fs::rename(&path, &archive).unwrap();
        {
            let mut writer = NativeFileAppendHandle::open(path.to_str().unwrap()).unwrap();
            assert_eq!(writer.byteLength(), 0);
            writer.append(b"fresh\n").unwrap();
        }
        assert_eq!(fs::read(&archive).unwrap(), b"previous\nnext\nlast\n");
        assert_eq!(fs::read(&path).unwrap(), b"fresh\n");
        fs::remove_file(path).unwrap();
        fs::remove_file(archive).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}

/// A resource address must never reach the native filesystem on any platform.
#[cfg(test)]
mod resource_address_tests {
    use super::*;
    use operit_host_contract::FileSystemResource::FileSystemResource;

    /// Encoded resource addresses are rejected before any host directory is created.
    #[test]
    fn resource_addresses_are_rejected_without_touching_the_filesystem() {
        let host = PosixFileSystemHost::new();
        let resource = FileSystemResource {
            backend: "android_documents".into(),
            root: "content://provider/tree/opaque%2Fid".into(),
            path: "task/notes.txt".into(),
        };
        let encoded = resource.encode().unwrap();
        let error = host.validatePath(&encoded, "path").unwrap_err();
        assert!(
            error.message.contains("document filesystem backend"),
            "unexpected error: {}",
            error.message
        );
    }

    /// Writes through an encoded resource must fail instead of inventing a host directory.
    #[test]
    fn resource_writes_do_not_create_directories_or_files() {
        let host = PosixFileSystemHost::new();
        let resource = FileSystemResource {
            backend: "android_documents".into(),
            root: "content://provider/tree/opaque%2Fid".into(),
            path: "task/notes.txt".into(),
        };
        let encoded = resource.encode().unwrap();
        assert!(host.writeFile(&encoded, "payload", false).is_err());
        assert!(host.writeFileBytes(&encoded, b"payload").is_err());
        assert!(host.makeDirectory(&encoded, true).is_err());
        // The rejected address must not have produced a directory named after its prefix.
        assert!(!Path::new("operit-resource:").exists());
    }

    /// Ordinary absolute paths keep working, so the guard cannot break native hosts.
    #[test]
    fn absolute_native_paths_are_still_accepted() {
        let host = PosixFileSystemHost::new();
        let directory = std::env::temp_dir().join(format!(
            "operit-native-guard-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let file = directory.join("plain.txt");
        host.writeFile(file.to_str().unwrap(), "payload", false).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "payload");
        fs::remove_dir_all(directory).unwrap();
    }

    /// A bare VFS namespace path is what actually reaches this host when the
    /// document resolver falls through. It carries no `operit-resource:` prefix, so
    /// the encoded-resource guard above never sees it.
    #[test]
    fn bare_vfs_namespace_paths_are_rejected() {
        let host = PosixFileSystemHost::new();
        for path in [
            "/virtual/android/documents/opaque-id/task/notes.txt",
            "/virtual/android/sdcard/Documents/project/main.dart",
            "/operitapp/workspaces/project/src/main.rs",
            "/operitapp/outputs/2026-12-05/report.md",
            "/virtual",
            "/operitapp",
        ] {
            let error = host.validatePath(path, "path").unwrap_err();
            assert!(
                error.message.contains("VFS namespaces"),
                "unexpected error for {path}: {}",
                error.message
            );
        }
    }

    /// Writing a bare VFS path must not invent a `task (n)` directory on the real filesystem.
    #[test]
    fn bare_vfs_writes_do_not_create_directories() {
        let host = PosixFileSystemHost::new();
        let before = std::env::current_dir().unwrap();
        let path = "/virtual/android/documents/opaque-id/task/vfs-guard-probe.txt";
        assert!(host.writeFile(path, "payload", false).is_err());
        assert!(host.writeFileBytes(path, b"payload").is_err());
        assert!(host.makeDirectory(path, true).is_err());
        // No relative spill next to the working directory.
        for entry in fs::read_dir(&before).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            assert!(
                !name.starts_with("task (") && !name.starts_with(".operit ("),
                "write spilled into real directory: {name}"
            );
        }
    }
}

#[derive(Clone, Debug)]
pub struct PosixFileSystemHost {
    envLabel: &'static str,
    environmentDescriptor: HostEnvironmentDescriptor,
}

/// VFS namespaces are resolved by the owning document/mount backend before a
/// host call. A path in one of these namespaces reaching a native host means
/// the resolver fell through, so writing it would create directories on the real
/// filesystem while reads still resolve through the owning backend.
pub fn rejectVfsNamespacePath(path: &str) -> HostResult<()> {
    const VFS_NAMESPACES: &[&str] = &[
        "/virtual/",
        "/operitapp/",
    ];
    let normalized = path.trim();
    for namespace in VFS_NAMESPACES {
        if normalized == namespace.trim_end_matches('/')
            || normalized.starts_with(namespace)
        {
            return Err(HostError::new(format!(
                "Invalid path: '{path}'. VFS namespaces are resolved by their owning backend and must not reach the native host."
            )));
        }
    }
    Ok(())
}

impl PosixFileSystemHost {
    /// Creates the shared POSIX file host with the Linux descriptor.
    pub fn new() -> Self {
        Self::newForEnvironment("posix", HostEnvironmentDescriptor::linux())
    }

    /// Creates the shared POSIX file host with an owner-specific descriptor.
    pub fn newForEnvironment(
        envLabel: &'static str,
        environmentDescriptor: HostEnvironmentDescriptor,
    ) -> Self {
        Self {
            envLabel,
            environmentDescriptor,
        }
    }
}

impl Default for PosixFileSystemHost {
    /// Creates the default shared POSIX file host.
    fn default() -> Self {
        Self::new()
    }
}

#[operit_host_contract::async_trait]
impl FileSystemHost for PosixFileSystemHost {
    /// Opens a persistent append descriptor after validating the native path.
    fn openAppendFile(&self, path: &str) -> HostResult<Box<dyn operit_host_contract::FileAppendHandle>> {
        self.validatePath(path, "path")?;
        NativeFileAppendHandle::open(path)
    }

    fn envLabel(&self) -> &str {
        self.envLabel
    }

    fn environmentDescriptor(&self) -> HostEnvironmentDescriptor {
        self.environmentDescriptor.clone()
    }

    fn validatePath(&self, path: &str, paramName: &str) -> HostResult<()> {
        if path.trim().is_empty() {
            return Err(HostError::new(format!("{paramName} parameter is required")));
        }
        rejectVfsNamespacePath(path)?;
        // Resource addresses belong to a document backend, never to this native host.
        // Without this guard an encoded resource reaches `fs::create_dir_all` and
        // `fs::write`, so the bytes land on the real filesystem under a directory this
        // host invents, while reads still resolve through the owning backend.
        if operit_host_contract::FileSystemResource::FileSystemResource::parse(path)?.is_some() {
            return Err(HostError::new(format!(
                "Invalid path: '{path}'. Resource addresses require a document filesystem backend, not the native host."
            )));
        }
        let pathValue = Path::new(path);
        if !pathValue.is_absolute() {
            return Err(HostError::new(format!(
                "Invalid path: '{path}'. Path must be an absolute POSIX path."
            )));
        }
        Ok(())
    }

    fn listFiles(&self, path: &str) -> HostResult<Vec<FileEntry>> {
        self.validatePath(path, "path")?;
        let directory = Path::new(path);
        if !directory.exists() {
            return Err(HostError::new(format!("Directory does not exist: {path}")));
        }
        if !directory.is_dir() {
            return Err(HostError::new(format!("Path is not a directory: {path}")));
        }

        let mut entries = Vec::new();
        for item in fs::read_dir(directory)? {
            let Some(item) = operit_host_contract::FileScan::readPath(path, item.map_err(Into::into))? else { continue; };
            let itemPath = item.path();
            let Some(metadata) = operit_host_contract::FileScan::readPath(&itemPath.to_string_lossy(), item.metadata().map_err(Into::into))? else { continue; };
            entries.push(FileEntry {
                name: item.file_name().to_string_lossy().to_string(),
                isDirectory: metadata.is_dir(),
                size: metadata.len() as i64,
                permissions: permissions_string(&itemPath, &metadata),
                lastModified: modified_string(&metadata),
            });
        }
        Ok(entries)
    }

    fn readFile(&self, path: &str) -> HostResult<String> {
        self.validateReadableFile(path)?;
        fs::read_to_string(path).map_err(HostError::from)
    }

    fn readFileWithLimit(&self, path: &str, maxBytes: usize) -> HostResult<String> {
        self.validateReadableFile(path)?;
        let mut file = File::open(path)?;
        let mut buffer = vec![0; maxBytes];
        let readCount = file.read(&mut buffer)?;
        buffer.truncate(readCount);
        Ok(String::from_utf8_lossy(&buffer).to_string())
    }

    fn readFileBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        self.validateReadableFile(path)?;
        fs::read(path).map_err(HostError::from)
    }

    fn readFileBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
        self.validateReadableFile(path)?;
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut buffer = vec![0u8; length];
        let mut read = 0;
        loop {
            let readCount = file.read(&mut buffer[read..])?;
            if readCount == 0 {
                break;
            }
            read += readCount;
            if read == buffer.len() {
                break;
            }
        }
        buffer.truncate(read);
        Ok(buffer)
    }

    fn writeFile(&self, path: &str, content: &str, append: bool) -> HostResult<()> {
        self.validatePath(path, "path")?;
        ensure_parent_directory(path)?;
        let mut options = fs::OpenOptions::new();
        options.create(true).write(true);
        if append {
            options.append(true);
        } else {
            options.truncate(true);
        }
        let mut file = options.open(path)?;
        file.write_all(content.as_bytes())?;
        Ok(())
    }

    fn writeFileBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.validatePath(path, "path")?;
        ensure_parent_directory(path)?;
        fs::write(path, content).map_err(HostError::from)
    }

    fn appendFileBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.validatePath(path, "path")?;
        ensure_parent_directory(path)?;
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(content)?;
        Ok(())
    }

    fn deleteFile(&self, path: &str, recursive: bool) -> HostResult<()> {
        self.validatePath(path, "path")?;
        let target = Path::new(path);
        if !target.exists() {
            return Err(HostError::new(format!(
                "File or directory does not exist: {path}"
            )));
        }
        if target.is_dir() {
            if recursive {
                fs::remove_dir_all(target)?;
            } else {
                fs::remove_dir(target)?;
            }
        } else {
            fs::remove_file(target)?;
        }
        Ok(())
    }

    fn fileExists(&self, path: &str) -> HostResult<FileExistence> {
        self.validatePath(path, "path")?;
        let target = Path::new(path);
        if !target.exists() {
            return Ok(FileExistence {
                exists: false,
                isDirectory: false,
                size: 0,
            });
        }
        let metadata = fs::metadata(target)?;
        Ok(FileExistence {
            exists: true,
            isDirectory: metadata.is_dir(),
            size: metadata.len() as i64,
        })
    }

    fn moveFile(&self, source: &str, destination: &str) -> HostResult<()> {
        self.validatePath(source, "source")?;
        self.validatePath(destination, "destination")?;
        if !Path::new(source).exists() {
            return Err(HostError::new(format!(
                "Source file does not exist: {source}"
            )));
        }
        ensure_parent_directory(destination)?;
        fs::rename(source, destination).map_err(HostError::from)
    }

    fn copyFile(&self, source: &str, destination: &str, recursive: bool) -> HostResult<()> {
        self.validatePath(source, "source")?;
        self.validatePath(destination, "destination")?;
        let sourcePath = Path::new(source);
        if !sourcePath.exists() {
            return Err(HostError::new(format!(
                "Source path does not exist: {source}"
            )));
        }
        ensure_parent_directory(destination)?;
        if sourcePath.is_dir() {
            if !recursive {
                return Err(HostError::new(
                    "Source is a directory and recursive flag is not set",
                ));
            }
            copy_directory(sourcePath, Path::new(destination))?;
        } else {
            fs::copy(source, destination)?;
        }
        Ok(())
    }

    fn makeDirectory(&self, path: &str, createParents: bool) -> HostResult<()> {
        self.validatePath(path, "path")?;
        if createParents {
            fs::create_dir_all(path)?;
        } else {
            fs::create_dir(path)?;
        }
        Ok(())
    }

    fn findFiles(&self, request: FindFilesRequest) -> HostResult<Vec<String>> {
        self.validatePath(&request.path, "path")?;
        if request.pattern.trim().is_empty() {
            return Err(HostError::new("pattern parameter is required"));
        }
        let target = Path::new(&request.path);
        if !target.exists() {
            return Err(HostError::new(format!(
                "Base path does not exist: {}",
                request.path
            )));
        }
        let matcher = GlobBuilder::new(&request.pattern)
            .case_insensitive(request.caseInsensitive)
            .build()
            .map_err(|error| HostError::new(format!("Invalid file pattern: {error}")))?
            .compile_matcher();
        let mut walkBuilder = WalkBuilder::new(target);
        if request.maxDepth >= 0 {
            walkBuilder.max_depth(Some(request.maxDepth as usize + 1));
        }
        let mut files = Vec::new();
        for entry in walkBuilder.build() {
            let Some(entry) = scanWalkEntry(entry)? else { continue; };
            let entryPath = entry.path();
            if !entryPath.is_file() {
                continue;
            }
            let candidate = if request.usePathPattern {
                entryPath
            } else {
                Path::new(
                    entryPath
                        .file_name()
                        .expect("walk file entry must have file name"),
                )
            };
            if matcher.is_match(candidate) {
                files.push(entryPath.to_string_lossy().to_string());
            }
        }
        Ok(files)
    }

    fn fileInfo(&self, path: &str) -> HostResult<FileInfo> {
        self.validatePath(path, "path")?;
        let target = Path::new(path);
        if !target.exists() {
            return Ok(FileInfo {
                path: path.to_string(),
                exists: false,
                fileType: String::new(),
                size: 0,
                permissions: String::new(),
                owner: String::new(),
                group: String::new(),
                lastModified: String::new(),
                rawStatOutput: String::new(),
            });
        }
        let metadata = fs::metadata(target)?;
        let fileType = if metadata.is_dir() {
            "directory"
        } else if metadata.is_file() {
            "file"
        } else {
            "other"
        };
        let permissions = permissions_string(target, &metadata);
        let lastModified = modified_string(&metadata);
        let rawStatOutput = format!(
            "File: {path}\nSize: {} bytes\nType: {fileType}\nPermissions: {permissions}\nLast Modified: {lastModified}\n",
            metadata.len()
        );
        Ok(FileInfo {
            path: path.to_string(),
            exists: true,
            fileType: fileType.to_string(),
            size: metadata.len() as i64,
            permissions,
            owner: String::new(),
            group: String::new(),
            lastModified,
            rawStatOutput,
        })
    }

    /// Searches through the shared native streaming grep implementation.
    fn grepCode(&self, request: GrepCodeRequest) -> HostResult<GrepCodeResult> {
        self.validatePath(&request.path, "path")?;
        grepCode(request)
    }

    fn zipFiles(&self, source: &str, destination: &str) -> HostResult<()> {
        self.validatePath(source, "source")?;
        self.validatePath(destination, "destination")?;
        let sourcePath = Path::new(source);
        if !sourcePath.exists() {
            return Err(HostError::new(format!(
                "Source path does not exist: {source}"
            )));
        }
        ensure_parent_directory(destination)?;
        let destinationFile = File::create(destination)?;
        let mut zipWriter = ZipWriter::new(destinationFile);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        if sourcePath.is_dir() {
            let baseName = sourcePath
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_else(|| "root".to_string());
            zip_directory(sourcePath, sourcePath, &baseName, &mut zipWriter, options)?;
        } else {
            let fileName = sourcePath
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .ok_or_else(|| HostError::new(format!("Invalid source path: {source}")))?;
            zip_file(sourcePath, &fileName, &mut zipWriter, options)?;
        }
        zipWriter
            .finish()
            .map_err(|error| HostError::new(format!("Error finalizing zip archive: {error}")))?;
        Ok(())
    }

    fn unzipFiles(&self, source: &str, destination: &str) -> HostResult<()> {
        self.validatePath(source, "source")?;
        self.validatePath(destination, "destination")?;
        validate_readable_file(self, source)?;
        fs::create_dir_all(destination)?;
        let sourceFile = File::open(source)?;
        let mut archive = ZipArchive::new(sourceFile)
            .map_err(|error| HostError::new(format!("Error opening zip archive: {error}")))?;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| HostError::new(format!("Error reading zip entry: {error}")))?;
            let enclosedPath = entry
                .enclosed_name()
                .ok_or_else(|| HostError::new("Zip entry contains invalid path"))?
                .to_path_buf();
            let outputPath = Path::new(destination).join(enclosedPath);
            if entry.is_dir() {
                fs::create_dir_all(&outputPath)?;
                continue;
            }
            if let Some(parent) = outputPath.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut outputFile = File::create(&outputPath)?;
            std::io::copy(&mut entry, &mut outputFile)?;
        }
        Ok(())
    }

    async fn openFile(&self, path: &str) -> HostResult<()> {
        Err(HostError::new(format!(
            "Shared POSIX file host does not own platform open_file: {path}"
        )))
    }

    async fn shareFile(&self, path: &str, title: &str) -> HostResult<()> {
        Err(HostError::new(format!(
            "Shared POSIX file host does not own platform share_file: {path} ({title})"
        )))
    }
}

fn ensure_parent_directory(path: &str) -> HostResult<()> {
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

fn validate_readable_file(host: &PosixFileSystemHost, path: &str) -> HostResult<()> {
    host.validatePath(path, "path")?;
    let target = Path::new(path);
    if !target.exists() {
        return Err(HostError::new(format!("File does not exist: {path}")));
    }
    if !target.is_file() {
        return Err(HostError::new(format!("Path is not a file: {path}")));
    }
    Ok(())
}

impl PosixFileSystemHost {
    fn validateReadableFile(&self, path: &str) -> HostResult<()> {
        validate_readable_file(self, path)
    }
}

fn permissions_string(_path: &Path, metadata: &fs::Metadata) -> String {
    let canRead = 'r';
    let canWrite = if metadata.permissions().readonly() {
        '-'
    } else {
        'w'
    };
    let canExecute = if metadata.is_dir() { 'x' } else { '-' };
    format!("{canRead}{canWrite}{canExecute}")
}

fn modified_string(metadata: &fs::Metadata) -> String {
    metadata
        .modified()
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_default()
}

fn copy_directory(source: &Path, destination: &Path) -> HostResult<()> {
    if !destination.exists() {
        fs::create_dir_all(destination)?;
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let sourcePath = entry.path();
        let destinationPath = destination.join(entry.file_name());
        if sourcePath.is_dir() {
            copy_directory(&sourcePath, &destinationPath)?;
        } else {
            fs::copy(&sourcePath, &destinationPath)?;
        }
    }
    Ok(())
}

fn zip_directory(
    root: &Path,
    current: &Path,
    zipPrefix: &str,
    zipWriter: &mut ZipWriter<File>,
    options: SimpleFileOptions,
) -> HostResult<()> {
    let relative = current
        .strip_prefix(root)
        .map_err(|error| HostError::new(format!("Error building zip path: {error}")))?;
    let entryName = if relative.as_os_str().is_empty() {
        zipPrefix.to_string()
    } else {
        format!(
            "{zipPrefix}/{}",
            relative.to_string_lossy().replace('\\', "/")
        )
    };
    if !entryName.is_empty() {
        zipWriter
            .add_directory(format!("{entryName}/"), options)
            .map_err(|error| HostError::new(format!("Error writing zip directory: {error}")))?;
    }
    let Some(entries) = operit_host_contract::FileScan::readPath(&current.to_string_lossy(), fs::read_dir(current).map_err(Into::into))? else { return Ok(()); };
    for entry in entries {
        let Some(entry) = operit_host_contract::FileScan::readPath(&current.to_string_lossy(), entry.map_err(Into::into))? else { continue; };
        let path = entry.path();
        if path.is_dir() {
            zip_directory(root, &path, zipPrefix, zipWriter, options)?;
        } else {
            let fileRelative = path
                .strip_prefix(root)
                .map_err(|error| HostError::new(format!("Error building zip path: {error}")))?;
            let fileName = format!(
                "{zipPrefix}/{}",
                fileRelative.to_string_lossy().replace('\\', "/")
            );
            zip_file(&path, &fileName, zipWriter, options)?;
        }
    }
    Ok(())
}

/// Streams accessible files and removes an incomplete ZIP member when source access is lost.
fn zip_file(
    path: &Path,
    entryName: &str,
    zipWriter: &mut ZipWriter<File>,
    options: SimpleFileOptions,
) -> HostResult<()> {
    let Some(mut file) = operit_host_contract::FileScan::readPath(&path.to_string_lossy(), File::open(path).map_err(Into::into))? else { return Ok(()); };
    zipWriter
        .start_file(entryName, options)
        .map_err(|error| HostError::new(format!("Error writing zip entry: {error}")))?;
    let mut buffer = [0; 64 * 1024];
    loop {
        let Some(count) = operit_host_contract::FileScan::readPath(&path.to_string_lossy(), file.read(&mut buffer).map_err(Into::into))? else {
            zipWriter.abort_file().map_err(|error| HostError::new(error.to_string()))?;
            return Ok(());
        };
        if count == 0 { break; }
        zipWriter.write_all(&buffer[..count])?;
    }
    Ok(())
}
