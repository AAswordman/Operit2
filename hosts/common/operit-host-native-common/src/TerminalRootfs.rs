//! On-demand ARM64 root filesystems; archives are never part of the application bundle.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use operit_host_api::{
    HostError, HostResult, HttpDownloadControl, HttpDownloadFileRequest, HttpDownloadRequest,
    HttpHost, TerminalDistribution, TerminalDistributionInstance, TerminalDistributionStorage,
    TerminalInstallProgress, TerminalInstallProgressCallback,
    TerminalProfile,
};
use sha2::{Digest, Sha256};
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;

use crate::NativeHttpHost;

const MAX_ROOTFS_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_ROOTFS_ENTRIES: usize = 500_000;
const ROOTFS_UPSTREAM: &str = "https://github.com/termux/proot-distro/releases/download";

/// Recognizes installer-generated identities without treating arbitrary directories as managed systems.
fn managedInstanceId(value: &str) -> bool {
    value.strip_prefix("rootfs_").is_some_and(|suffix| {
        suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

/// Measures regular file bytes without following guest links into other filesystems.
fn storageBytes(path: &Path) -> HostResult<u64> {
    let Some(metadata) = operit_host_api::FileScan::readPath(&path.to_string_lossy(), fs::symlink_metadata(path).map_err(Into::into))? else { return Ok(0); };
    if metadata.is_symlink() { return Ok(0); }
    if !metadata.is_dir() { return Ok(metadata.len()); }
    let mut bytes = 0u64;
    let Some(entries) = operit_host_api::FileScan::readPath(&path.to_string_lossy(), fs::read_dir(path).map_err(Into::into))? else { return Ok(0); };
    for entry in entries {
        let Some(entry) = operit_host_api::FileScan::readPath(&path.to_string_lossy(), entry.map_err(Into::into))? else { continue; };
        bytes = bytes.checked_add(storageBytes(&entry.path())?)
            .ok_or_else(|| HostError::new("Terminal storage size overflow"))?;
    }
    Ok(bytes)
}

/// Lists installed instances even after their launch profiles were removed.
pub fn storage(root: &Path, canOpenDirectory: bool) -> HostResult<TerminalDistributionStorage> {
    let mut snapshot = TerminalDistributionStorage {
        directory: root.to_string_lossy().into_owned(),
        cacheBytes: 0,
        canOpenDirectory,
        instances: Vec::new(),
    };
    let Some(entries) = operit_host_api::FileScan::readPath(&root.to_string_lossy(), fs::read_dir(root).map_err(Into::into))? else { return Ok(snapshot); };
    for entry in entries {
        let Some(entry) = operit_host_api::FileScan::readPath(&root.to_string_lossy(), entry.map_err(Into::into))? else { continue; };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue; };
        let Some(kind) = operit_host_api::FileScan::readPath(&entry.path().to_string_lossy(), entry.file_type().map_err(Into::into))? else { continue; };
        if !kind.is_dir() { continue; }
        if name == ".downloads" {
            snapshot.cacheBytes = storageBytes(&entry.path())?;
        } else if managedInstanceId(name) {
            snapshot.instances.push(TerminalDistributionInstance {
                instanceId: name.into(),
                rootfsPath: entry.path().to_string_lossy().into_owned(),
                sizeBytes: storageBytes(&entry.path())?,
                profileIds: Vec::new(),
            });
        }
    }
    snapshot.instances.sort_by(|left, right| left.instanceId.cmp(&right.instanceId));
    Ok(snapshot)
}

/// Resolves only a real direct-child managed instance below the host's canonical installation root.
pub fn instanceDirectory(root: &Path, instanceId: &str) -> HostResult<PathBuf> {
    if !managedInstanceId(instanceId) {
        return Err(HostError::new("Invalid managed terminal instance identifier"));
    }
    let root = root.canonicalize()?;
    let target = root.join(instanceId);
    if !fs::symlink_metadata(&target)?.is_dir() {
        return Err(HostError::new("Terminal instance must be a real directory"));
    }
    let resolved = target.canonicalize()?;
    if resolved.parent() != Some(root.as_path()) {
        return Err(HostError::new("Terminal instance escapes its installation directory"));
    }
    Ok(resolved)
}

/// Deletes real guest directories with owner access and unlinks nested links without traversing them.
fn removeTree(path: &Path) -> HostResult<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() {
        makeDirectoryRemovable(path, &metadata)?;
        for entry in fs::read_dir(path)? { removeTree(&entry?.path())?; }
        fs::remove_dir(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Restores owner access before traversing Linux directories with read-only guest permissions.
#[cfg(unix)]
fn makeDirectoryRemovable(path: &Path, metadata: &fs::Metadata) -> HostResult<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(metadata.permissions().mode() | 0o700))?;
    Ok(())
}

/// Uses native directory permissions on hosts that do not install Unix guest filesystems.
#[cfg(not(unix))]
fn makeDirectoryRemovable(_path: &Path, _metadata: &fs::Metadata) -> HostResult<()> { Ok(()) }

/// Removes an explicitly selected managed system, preserving every sibling instance.
pub fn remove(root: &Path, instanceId: &str) -> HostResult<()> {
    removeTree(&instanceDirectory(root, instanceId)?)
}

/// Finds every launch profile whose resolved rootfs belongs to the selected managed instance.
pub fn profileIds(root: &Path, instanceId: &str, profiles: &[TerminalProfile]) -> HostResult<Vec<String>> {
    let directory = instanceDirectory(root, instanceId)?;
    let mut ids = Vec::new();
    for profile in profiles {
        let Some(path) = profile.options.get("rootfs") else { continue; };
        let resolved = match Path::new(path).canonicalize() {
            Ok(resolved) => resolved,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if resolved.starts_with(&directory) { ids.push(profile.id.clone()); }
    }
    Ok(ids)
}

/// Removes retained download files without touching active installation archives.
pub fn clearCache(root: &Path) -> HostResult<()> {
    let downloads = root.join(".downloads");
    let entries = match fs::read_dir(&downloads) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !fs::symlink_metadata(&downloads)?.is_dir() {
        return Err(HostError::new("Terminal download cache must be a real directory"));
    }
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_file() || entry.file_type()?.is_symlink() {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Uses the application's update mirror catalog and sample-throughput ranking on this host.
fn fastestSource(distribution: &TerminalDistribution, control: HttpDownloadControl) -> HostResult<String> {
    let url = distribution.url.clone();
    let expectedBytes = distribution.downloadBytes;
    let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
    let context = operit_host_api::HostManager::HostManager {
        httpHost: Some(Arc::new(NativeHttpHost::new())),
        hostRuntimeTaskSchedulerHost: Some(Arc::new(scheduler.clone())),
        ..Default::default()
    };
    scheduler.runNetworkTask("terminal-rootfs-sources", move || async move {
        operit_util::UpdateSources::fastestTermuxRootfsSource(&url, expectedBytes, &context, control)
            .await.map_err(HostError::new)
    })
}

/// Lists pinned ARM64 rootfs archives with publisher-provided SHA-256 digests.
pub fn distributions() -> Vec<TerminalDistribution> {
    [
        (
            "ubuntu-24_04",
            "Ubuntu 24.04 LTS",
            "https://github.com/termux/proot-distro/releases/download/v4.18.0",
            "ubuntu-noble-aarch64-pd-v4.18.0.tar.xz",
            "91acaa786b8e2fbba56a9fd0f8a1188cee482b5c7baeed707b29ddaa9a294daa",
            64_133_552,
            "",
        ),
        (
            "ubuntu-26_04",
            "Ubuntu 26.04 LTS",
            "https://cdimage.ubuntu.com/ubuntu-base/releases/26.04.1/release",
            "ubuntu-base-26.04.1-base-arm64.tar.gz",
            "5a1906794ced63a71a8119c3f211ef5f0bbe0a243001b4bbd41fdf80c5b219fd",
            35_092_106,
            "",
        ),
        (
            "debian-13",
            "Debian 13 (trixie)",
            "https://github.com/termux/proot-distro/releases/download/v4.29.0",
            "debian-trixie-aarch64-pd-v4.29.0.tar.xz",
            "3834a11cbc6496935760bdc20cca7e2c25724d0cd8f5e4926da8fd5ca1857918",
            35_409_704,
            "",
        ),
        (
            "fedora-42",
            "Fedora 42",
            "https://github.com/termux/proot-distro/releases/download/v4.29.0",
            "fedora-aarch64-pd-v4.29.0.tar.xz",
            "0f683e7c3b250660b490479f0c1c57e7450082f6ddc81375ddc863e611a76c65",
            33_788_404,
            "Upstream reports this image incompatible with Android 15 and later.",
        ),
    ]
    .into_iter()
    .map(
        |(id, name, source, file, sha256, downloadBytes, notice)| TerminalDistribution {
            id: id.into(),
            name: name.into(),
            architecture: "aarch64".into(),
            url: format!("{source}/{file}"),
            sha256: sha256.into(),
            downloadBytes,
            notice: notice.into(),
        },
    )
    .collect()
}

/// Fails promptly at each streaming boundary when the user cancels installation.
fn checkCancelled(control: &HttpDownloadControl) -> HostResult<()> {
    if control.isCancelled() {
        return Err(HostError::new("Terminal installation cancelled"));
    }
    Ok(())
}

/// Publishes one installation phase using small immutable progress messages.
fn report(progress: &TerminalInstallProgressCallback, state: &str, bytes: u64, total: u64) {
    progress(TerminalInstallProgress {
        state: state.into(),
        downloadedBytes: bytes,
        totalBytes: total,
    });
}

/// Downloads, verifies and publishes a fresh rootfs instance below the owning host's private root.
pub fn install(
    root: &Path,
    distributionId: &str,
    instanceId: &str,
    name: &str,
    terminal: &str,
    terminalType: &str,
    control: HttpDownloadControl,
    progress: TerminalInstallProgressCallback,
) -> HostResult<TerminalProfile> {
    if instanceId.is_empty()
        || !instanceId
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err(HostError::new("Invalid terminal instance identifier"));
    }
    if name.trim().is_empty() || name.contains('\0') {
        return Err(HostError::new(
            "Terminal instance name must not be blank or contain NUL",
        ));
    }
    let distribution = distributions()
        .into_iter()
        .find(|entry| entry.id == distributionId)
        .ok_or_else(|| HostError::new("Terminal distribution is not registered"))?;
    fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let target = root.join(instanceId);
    let staging = root.join(format!(".{instanceId}.installing"));
    if target.exists() {
        return Err(HostError::new("Terminal instance already exists"));
    }
    fs::create_dir(&staging)?;
    let result = (|| {
        checkCancelled(&control)?;
        let archiveExtension = if distribution.url.ends_with(".tar.gz") {
            "tar.gz"
        } else if distribution.url.ends_with(".tar.xz") {
            "tar.xz"
        } else {
            return Err(HostError::new("Unsupported terminal rootfs archive format"));
        };
        let archivePath = staging.join(format!(
            "{}-{}.{}",
            distribution.id, distribution.sha256, archiveExtension
        ));
        let archiveTarget = archivePath.to_string_lossy().into_owned();
        let downloadProgress = progress.clone();
        report(&progress, "connecting", 0, distribution.downloadBytes);
        let url = if distribution.url.starts_with(ROOTFS_UPSTREAM) {
            fastestSource(&distribution, control.clone())?
        } else {
            distribution.url.clone()
        };
        NativeHttpHost::new().downloadFiles(
            HttpDownloadRequest {
                downloadId: instanceId.into(),
                files: vec![HttpDownloadFileRequest {
                    fileId: instanceId.into(),
                    url,
                    targetPath: archiveTarget,
                    headers: vec![("Accept-Encoding".into(), "identity".into())],
                    expectedBytes: distribution.downloadBytes,
                }],
                maxConcurrency: 1,
                connectTimeoutSeconds: 12,
                readTimeoutSeconds: 30,
                followRedirects: true,
                ignoreSsl: false,
                proxyHost: String::new(),
                proxyPort: 0,
            },
            control.clone(),
            std::sync::Arc::new(move |value| {
                report(
                    &downloadProgress,
                    "downloading",
                    value.downloadedBytes,
                    value.totalBytes,
                );
            }),
        )?;
        report(
            &progress,
            "verifying",
            distribution.downloadBytes,
            distribution.downloadBytes,
        );
        if let Err(error) = verifyArchive(&archivePath, &distribution.sha256, &control) {
            if !control.isCancelled() {
                fs::remove_file(&archivePath)?;
            }
            return Err(error);
        }
        report(
            &progress,
            "extracting",
            distribution.downloadBytes,
            distribution.downloadBytes,
        );
        let extracted = staging.join("rootfs");
        fs::create_dir(&extracted)?;
        extractDistributionArchive(&archivePath, &distribution.url, &extracted, &control)?;
        validateArm64(&extracted)?;
        // DNS is provided explicitly; downloaded images may point resolv.conf at a systemd runtime.
        let resolver = extracted.join("etc/resolv.conf");
        if fs::symlink_metadata(&resolver).is_ok() {
            fs::remove_file(&resolver)?;
        }
        fs::write(&resolver, "nameserver 1.1.1.1\nnameserver 8.8.8.8\n")?;
        fs::create_dir_all(extracted.join("root"))?;
        checkCancelled(&control)?;
        fs::remove_file(&archivePath)?;
        fs::rename(&extracted, &target)?;
        Ok(TerminalProfile {
            id: instanceId.into(),
            name: name.trim().into(),
            nameKey: None,
            terminal: terminal.into(),
            terminalType: terminalType.into(),
            options: BTreeMap::from([("rootfs".into(), target.to_string_lossy().into_owned())]),
        })
    })();
    // Both paths are literal children of a canonical host-owned directory; never accept user paths here.
    let cleanup = removeTree(&staging);
    match (result, cleanup) {
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(HostError::new(format!(
            "{}; cannot clean installation staging: {cleanup}",
            error.message
        ))),
        (Ok(_), Err(error)) => {
            discard(&root, instanceId).map_err(|cleanup| {
                HostError::new(format!(
                    "Cannot clean installation staging: {error}; {}",
                    cleanup.message
                ))
            })?;
            Err(HostError::new(format!(
                "Cannot clean installation staging: {error}"
            )))
        }
        (Ok(profile), Ok(())) => Ok(profile),
    }
}

/// Rolls back only a direct child instance in the canonical host-owned rootfs directory.
pub fn discard(root: &Path, instanceId: &str) -> HostResult<()> {
    if instanceId.is_empty()
        || !instanceId
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err(HostError::new("Invalid terminal instance identifier"));
    }
    let root = root.canonicalize()?;
    let target = root.join(instanceId);
    if fs::symlink_metadata(&target)?.file_type().is_symlink() {
        return Err(HostError::new(
            "Terminal rollback target must not be a symlink",
        ));
    }
    let resolved = target.canonicalize()?;
    if resolved.parent() != Some(root.as_path()) {
        return Err(HostError::new(
            "Terminal rollback target escapes the rootfs directory",
        ));
    }
    removeTree(&resolved)
}

/// Verifies the complete archive incrementally before parsing its compressed contents.
fn verifyArchive(path: &Path, expected: &str, control: &HttpDownloadControl) -> HostResult<()> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        checkCancelled(control)?;
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    if format!("{:x}", digest.finalize()) != expected {
        return Err(HostError::new("Terminal rootfs SHA-256 mismatch"));
    }
    Ok(())
}

/// Removes the archive's single distribution prefix and rejects traversal or absolute member paths.
fn memberPath(path: &Path) -> HostResult<PathBuf> {
    archivePath(path, true)
}

/// Validates a tar pathname according to its declared bundled or distribution layout.
fn archivePath(path: &Path, stripPrefix: bool) -> HostResult<PathBuf> {
    let mut components = path.components().filter(|part| *part != Component::CurDir);
    if stripPrefix && !matches!(components.next(), Some(Component::Normal(_))) {
        return Err(HostError::new(
            "Rootfs archive requires a distribution directory prefix",
        ));
    }
    let mut result = PathBuf::new();
    for part in components {
        match part {
            Component::Normal(value) => result.push(value),
            _ => return Err(HostError::new("Rootfs archive member escapes its instance")),
        }
    }
    Ok(result)
}

/// Resolves guest link targets lexically inside the new instance without following host symlinks.
fn guestLink(member: &Path, target: &Path) -> HostResult<PathBuf> {
    let mut result = if target.has_root() {
        PathBuf::new()
    } else {
        member
            .parent()
            .ok_or_else(|| HostError::new("Rootfs link has no parent"))?
            .to_path_buf()
    };
    for part in target.components() {
        match part {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(value) => result.push(value),
            Component::ParentDir if result.pop() => {}
            _ => return Err(HostError::new("Rootfs link escapes its instance")),
        }
    }
    Ok(result)
}

/// Extracts regular data first and links last so archive links cannot redirect writes outside staging.
fn extract(reader: impl Read, root: &Path, control: &HttpDownloadControl) -> HostResult<()> {
    extractArchive(reader, root, control, true, crate::RootfsSymlink::create)
}

/// Extracts pinned Termux XZ bundles or Ubuntu's flat gzip base archive.
fn extractDistributionArchive(
    archivePath: &Path,
    url: &str,
    root: &Path,
    control: &HttpDownloadControl,
) -> HostResult<()> {
    let archive = File::open(archivePath)?;
    if url.ends_with(".tar.xz") {
        let decoder = lzma_rust2::XzReader::new(archive, true);
        extract(decoder, root, control)
    } else if url.ends_with(".tar.gz") {
        let decoder = flate2::read::GzDecoder::new(archive);
        extractArchive(decoder, root, control, false, crate::RootfsSymlink::create)
    } else {
        Err(HostError::new("Unsupported terminal rootfs archive format"))
    }
}

/// Installs a bundled filesystem through the same confined guest-aware extractor as downloaded systems.
pub fn extractBundled(reader: impl Read, root: &Path) -> HostResult<()> {
    extractArchive(reader, root, &HttpDownloadControl::new(), false, crate::RootfsSymlink::create)
}

/// Extracts one filesystem with an explicit archive layout and host-owned link representation.
fn extractArchive(
    reader: impl Read,
    root: &Path,
    control: &HttpDownloadControl,
    stripPrefix: bool,
    createLink: fn(&Path, &Path) -> HostResult<()>,
) -> HostResult<()> {
    let mut archive = tar::Archive::new(reader);
    let mut links = Vec::new();
    let mut modes = Vec::new();
    let mut expanded = 0u64;
    let mut prefix = None;
    for (index, entry) in archive.entries()?.enumerate() {
        checkCancelled(control)?;
        if index >= MAX_ROOTFS_ENTRIES {
            return Err(HostError::new("Rootfs archive has too many entries"));
        }
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let first = path.components().find(|part| *part != Component::CurDir);
        if stripPrefix {
            match (&prefix, first) {
                (None, Some(Component::Normal(value))) => prefix = Some(value.to_os_string()),
                (Some(expected), Some(Component::Normal(value))) if expected == value => {}
                _ => {
                    return Err(HostError::new(
                        "Rootfs archive must have one distribution directory",
                    ))
                }
            }
        }
        let relative = archivePath(&path, stripPrefix)?;
        if relative.as_os_str().is_empty() || relative.starts_with("dev") {
            continue;
        }
        let destination = root.join(&relative);
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(&destination)?;
            modes.push((destination, entry.header().mode()?));
        } else if kind.is_file() {
            expanded = expanded
                .checked_add(entry.size())
                .ok_or_else(|| HostError::new("Rootfs size overflow"))?;
            if expanded > MAX_ROOTFS_BYTES {
                return Err(HostError::new("Rootfs exceeds installation size limit"));
            }
            fs::create_dir_all(
                destination
                    .parent()
                    .ok_or_else(|| HostError::new("Invalid rootfs file"))?,
            )?;
            let mut output = File::options()
                .create_new(true)
                .write(true)
                .open(&destination)?;
            let mut buffer = [0; 64 * 1024];
            loop {
                checkCancelled(control)?;
                let count = entry.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                output.write_all(&buffer[..count])?;
            }
            modes.push((destination, entry.header().mode()?));
        } else if kind.is_symlink() || kind.is_hard_link() {
            let target = entry
                .link_name()?
                .ok_or_else(|| HostError::new("Rootfs link has no target"))?
                .into_owned();
            let resolved = if kind.is_hard_link() {
                archivePath(&target, stripPrefix)?
            } else {
                guestLink(&relative, &target)?
            };
            links.push((relative, resolved, kind.is_hard_link(), entry.header().mode()?));
        } else {
            return Err(HostError::new("Unsupported rootfs archive entry"));
        }
    }
    // Hardlinks must reference existing regular files before any symbolic links are created.
    // Some Android filesystems reject link() even inside app-private storage, so preserve
    // the archive by copying the file when the host refuses the hardlink operation.
    for (member, target, _, mode) in links.iter().filter(|(_, _, hard, _)| *hard) {
        let source = root.join(target);
        if !fs::symlink_metadata(&source)?.is_file() {
            return Err(HostError::new(
                "Rootfs hardlink target is not a regular file",
            ));
        }
        let destination = root.join(member);
        fs::create_dir_all(
            destination
                .parent()
                .ok_or_else(|| HostError::new("Invalid rootfs hardlink"))?,
        )?;
        if let Err(linkError) = fs::hard_link(&source, &destination) {
            let copied = (|| -> std::io::Result<()> {
                let mut input = File::open(&source)?;
                let mut output = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destination)?;
                std::io::copy(&mut input, &mut output)?;
                Ok(())
            })();
            if let Err(copyError) = copied {
                return Err(HostError::new(format!(
                    "Cannot preserve rootfs hardlink {} -> {}: link failed ({linkError}); copy failed ({copyError})",
                    member.display(),
                    target.display(),
                )));
            }
            modes.push((destination, *mode));
        }
    }
    for (member, target, _, _) in links.iter().filter(|(_, _, hard, _)| !*hard) {
        let parent = member
            .parent()
            .ok_or_else(|| HostError::new("Invalid rootfs symlink"))?;
        fs::create_dir_all(root.join(parent))?;
        // Every symlink parent must still be an ordinary directory, including after earlier links.
        let parentCanonical = root.join(parent).canonicalize()?;
        if !parentCanonical.starts_with(root.canonicalize()?) {
            return Err(HostError::new("Rootfs symlink parent escapes staging"));
        }
        let mut relativeTarget = PathBuf::new();
        for _ in parent.components() {
            relativeTarget.push("..");
        }
        relativeTarget.push(target);
        if relativeTarget.as_os_str().is_empty() {
            relativeTarget.push(".");
        }
        createLink(&relativeTarget, &root.join(member))?;
    }
    for (path, mode) in modes.into_iter().rev() {
        setMode(&path, mode & 0o777)?;
    }
    Ok(())
}

/// Checks that Bash is a real little-endian ELF64 AArch64 executable after guest links resolve.
fn validateArm64(root: &Path) -> HostResult<()> {
    let executable = crate::RootfsSymlink::resolve(root, Path::new("bin/bash"))?;
    let mut header = [0u8; 20];
    File::open(executable)?.read_exact(&mut header)?;
    if &header[..6] != b"\x7fELF\x02\x01" || u16::from_le_bytes([header[18], header[19]]) != 183 {
        return Err(HostError::new(
            "Terminal rootfs must contain an ARM64 Linux Bash executable",
        ));
    }
    if !root.join("etc").is_dir() {
        return Err(HostError::new("Rootfs has no /etc directory"));
    }
    Ok(())
}

/// Restores executable and directory permissions while removing special mode bits.
#[cfg(unix)]
fn setMode(path: &Path, mode: u32) -> HostResult<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(Into::into)
}

/// Leaves platform permissions intact when checking installer logic on a non-Unix host.
#[cfg(not(unix))]
fn setMode(_path: &Path, _mode: u32) -> HostResult<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTANCE_A: &str = "rootfs_0123456789abcdef0123456789abcdef";
    const INSTANCE_B: &str = "rootfs_abcdef0123456789abcdef0123456789";

    /// Enumerates orphaned instances and archive bytes without exposing arbitrary or in-progress directories.
    #[test]
    fn storage_lists_only_managed_instances_and_cache() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing");
        assert!(storage(&missing, true).unwrap().instances.is_empty());
        assert!(!missing.exists());
        for name in [INSTANCE_A, INSTANCE_B, "custom", ".rootfs_pending.installing", ".downloads"] {
            fs::create_dir(directory.path().join(name)).unwrap();
        }
        fs::write(directory.path().join(INSTANCE_A).join("data"), b"user files").unwrap();
        fs::write(directory.path().join(".downloads/archive.partial"), b"partial").unwrap();
        let snapshot = storage(directory.path(), true).unwrap();
        assert_eq!(snapshot.instances.len(), 2);
        assert_eq!(snapshot.instances.iter().find(|entry| entry.instanceId == INSTANCE_A).unwrap().sizeBytes, 10);
        assert_eq!(snapshot.cacheBytes, 7);
        assert!(remove(directory.path(), "../custom").is_err());
        assert!(remove(directory.path(), "custom").is_err());
        remove(directory.path(), INSTANCE_A).unwrap();
        assert!(directory.path().join(INSTANCE_B).is_dir());
        assert!(directory.path().join("custom").is_dir());
    }

    /// Cache cleanup must not remove a private archive used by an active installation.
    #[test]
    fn cache_cleanup_leaves_active_install_staging_untouched() {
        let directory = tempfile::tempdir().unwrap();
        let downloads = directory.path().join(".downloads");
        fs::create_dir(&downloads).unwrap();
        let staging = directory.path().join(".rootfs_installing");
        fs::create_dir(&staging).unwrap();
        let archive = downloads.join("ubuntu.partial");
        let active = staging.join("ubuntu.partial");
        fs::write(&archive, b"stale").unwrap();
        fs::write(&active, b"active").unwrap();
        clearCache(directory.path()).unwrap();
        assert!(!archive.exists());
        assert_eq!(fs::read(active).unwrap(), b"active");
    }

    /// Deletes read-only guest directories without following live or dangling symbolic links outside the instance.
    #[cfg(unix)]
    #[test]
    fn uninstall_handles_readonly_directories_and_never_follows_links() {
        let directory = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("keep"), b"outside").unwrap();
        let instance = directory.path().join(INSTANCE_A);
        fs::create_dir_all(instance.join("readonly" )).unwrap();
        fs::write(instance.join("readonly/data"), b"guest").unwrap();
        std::os::unix::fs::symlink(outside.path(), instance.join("outside")).unwrap();
        std::os::unix::fs::symlink("/missing/guest/target", instance.join("dangling")).unwrap();
        setMode(&instance.join("readonly"), 0o500).unwrap();
        assert_eq!(storage(directory.path(), false).unwrap().instances[0].sizeBytes, 5);
        remove(directory.path(), INSTANCE_A).unwrap();
        assert_eq!(fs::read(outside.path().join("keep")).unwrap(), b"outside");
        std::os::unix::fs::symlink(outside.path(), &instance).unwrap();
        assert!(remove(directory.path(), INSTANCE_A).is_err());
        fs::remove_file(instance).unwrap();
    }

    /// Resolves alias profiles before uninstall and never attributes unrelated filesystems to the selected system.
    #[cfg(unix)]
    #[test]
    fn references_include_rootfs_aliases() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir(directory.path().join(INSTANCE_A)).unwrap();
        fs::create_dir(directory.path().join(INSTANCE_B)).unwrap();
        let alias = directory.path().join("alias");
        std::os::unix::fs::symlink(directory.path().join(INSTANCE_A), &alias).unwrap();
        let profiles: Vec<_> = [("direct", directory.path().join(INSTANCE_A)), ("alias", alias), ("other", directory.path().join(INSTANCE_B))]
            .into_iter().map(|(id, root)| TerminalProfile {
                id: id.into(), name: id.into(), nameKey: None, terminal: "proot".into(), terminalType: "bash".into(),
                options: BTreeMap::from([("rootfs".into(), root.to_string_lossy().into_owned())]),
            }).collect();
        assert_eq!(profileIds(directory.path(), INSTANCE_A, &profiles).unwrap(), ["direct", "alias"]);
    }

    /// Builds a small real tar filesystem with a caller-selected ELF machine identifier.
    fn archive(machine: u16) -> Vec<u8> {
        let mut archive = tar::Builder::new(Vec::new());
        let mut elf = vec![0; 64];
        elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
        elf[18..20].copy_from_slice(&machine.to_le_bytes());
        for (name, bytes) in [
            ("distro/bin/bash", elf.as_slice()),
            ("distro/etc/os-release", b"ID=test"),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            archive.append_data(&mut header, name, bytes).unwrap();
        }
        archive.into_inner().unwrap()
    }

    /// Accepts a complete ARM64 filesystem and rejects an x86-64 executable before publication.
    #[test]
    fn validates_real_arm64_shell_after_extraction() {
        for (machine, accepted) in [(183, true), (62, false)] {
            let directory = tempfile::tempdir().unwrap();
            extract(
                archive(machine).as_slice(),
                directory.path(),
                &HttpDownloadControl::new(),
            )
            .unwrap();
            assert_eq!(validateArm64(directory.path()).is_ok(), accepted);
        }
    }

    /// Rejects unsafe member names and keeps both absolute and relative guest links inside the guest.
    #[test]
    fn confines_archive_paths_and_guest_links() {
        for path in [
            "/etc/passwd",
            "distro/../../outside",
            "distro/bin/../../../outside",
        ] {
            assert!(memberPath(Path::new(path)).is_err(), "{path}");
        }
        assert_eq!(
            memberPath(Path::new("distro/usr/bin/bash")).unwrap(),
            Path::new("usr/bin/bash")
        );
        assert_eq!(
            guestLink(Path::new("bin/sh"), Path::new("/usr/bin/bash")).unwrap(),
            Path::new("usr/bin/bash")
        );
        assert_eq!(
            guestLink(Path::new("bin/sh"), Path::new("../usr/bin/bash")).unwrap(),
            Path::new("usr/bin/bash")
        );
        assert!(guestLink(Path::new("bin/sh"), Path::new("../../outside")).is_err());
    }

    /// Checks whole-file digests and cancellation before any archive content can be installed.
    #[test]
    fn rejects_checksum_mismatch_and_cancelled_extraction() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("archive");
        fs::write(&path, b"archive bytes").unwrap();
        let control = HttpDownloadControl::new();
        assert!(verifyArchive(&path, &"0".repeat(64), &control).is_err());
        let digest = format!("{:x}", Sha256::digest(b"archive bytes"));
        verifyArchive(&path, &digest, &control).unwrap();
        control.cancel();
        assert!(verifyArchive(&path, &digest, &control).is_err());
        let extracted = directory.path().join("rootfs");
        fs::create_dir(&extracted).unwrap();
        assert!(extract(archive(183).as_slice(), &extracted, &control).is_err());
        assert_eq!(fs::read_dir(&extracted).unwrap().count(), 0);
    }

    /// Cancels before network activity and removes the private staging directory completely.
    #[test]
    fn cancellation_removes_staging_without_publishing_an_instance() {
        let directory = tempfile::tempdir().unwrap();
        let control = HttpDownloadControl::new();
        control.cancel();
        let result = install(
            directory.path(),
            "ubuntu-24_04",
            "instance_a",
            "Ubuntu A",
            "proot",
            "bash",
            control,
            std::sync::Arc::new(|_| panic!("cancelled install must not download")),
        );
        assert!(result.unwrap_err().message.contains("cancelled"));
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    /// Confirms absolute guest symlinks are rewritten within the installed instance on Unix.
    #[cfg(unix)]
    #[test]
    fn preserves_guest_symlinks_without_host_absolute_targets() {
        let directory = tempfile::tempdir().unwrap();
        let mut builder = tar::Builder::new(Vec::new());
        let mut elf = vec![0; 64];
        elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
        elf[18..20].copy_from_slice(&183u16.to_le_bytes());
        let mut header = tar::Header::new_gnu();
        header.set_size(64);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(&mut header, "distro/usr/bin/bash", elf.as_slice())
            .unwrap();
        let mut header = tar::Header::new_gnu();
        header.set_size(0);
        header.set_mode(0o777);
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_cksum();
        builder
            .append_link(&mut header, "distro/bin", "/usr/bin")
            .unwrap();
        let bytes = builder.into_inner().unwrap();
        extract(
            bytes.as_slice(),
            directory.path(),
            &HttpDownloadControl::new(),
        )
        .unwrap();
        assert_eq!(
            fs::read_link(directory.path().join("bin")).unwrap(),
            Path::new("usr/bin")
        );
        assert!(directory
            .path()
            .join("bin/bash")
            .canonicalize()
            .unwrap()
            .starts_with(directory.path()));
    }
    /// Installs the unprefixed bundled layout with forward guest links and executable permissions.
    #[cfg(unix)]
    #[test]
    fn extracts_bundled_rootfs_with_forward_links() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let mut builder = tar::Builder::new(Vec::new());
        let mut link = tar::Header::new_gnu();
        link.set_size(0);
        link.set_mode(0o777);
        link.set_entry_type(tar::EntryType::Symlink);
        link.set_cksum();
        builder.append_link(&mut link, "./bin/arch", "/bin/busybox").unwrap();
        let mut file = tar::Header::new_gnu();
        file.set_size(7);
        file.set_mode(0o755);
        file.set_cksum();
        builder.append_data(&mut file, "./bin/busybox", b"busybox".as_slice()).unwrap();
        extractBundled(builder.into_inner().unwrap().as_slice(), directory.path()).unwrap();
        let executable = crate::RootfsSymlink::resolve(directory.path(), Path::new("bin/arch")).unwrap();
        assert_eq!(fs::read(&executable).unwrap(), b"busybox");
        assert_eq!(fs::metadata(executable).unwrap().permissions().mode() & 0o777, 0o755);
    }

    /// Uses the same metadata link format for bundled and prefixed distribution archives.
    #[cfg(target_os = "linux")]
    #[test]
    fn extracts_guest_links_without_creating_host_symlinks() {
        for prefix in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let mut builder = tar::Builder::new(Vec::new());
            let mut link = tar::Header::new_gnu();
            link.set_size(0);
            link.set_mode(0o777);
            link.set_entry_type(tar::EntryType::Symlink);
            link.set_cksum();
            builder.append_link(&mut link, if prefix { "distro/bin/arch" } else { "./bin/arch" }, "/bin/busybox").unwrap();
            let mut file = tar::Header::new_gnu();
            file.set_size(7);
            file.set_mode(0o755);
            file.set_cksum();
            builder.append_data(&mut file, if prefix { "distro/bin/busybox" } else { "./bin/busybox" }, b"busybox".as_slice()).unwrap();
            extractArchive(builder.into_inner().unwrap().as_slice(), directory.path(), &HttpDownloadControl::new(),
                prefix, crate::RootfsSymlink::createStored).unwrap();
            assert!(fs::symlink_metadata(directory.path().join("bin/arch")).unwrap().is_file());
            let executable = crate::RootfsSymlink::resolveStored(directory.path(), Path::new("bin/arch")).unwrap();
            assert_eq!(fs::read(executable).unwrap(), b"busybox");
        }
        for path in ["/absolute", "../outside", "bin/../../outside"] {
            assert!(archivePath(Path::new(path), false).is_err());
        }
    }
}
