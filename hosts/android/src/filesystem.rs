use base64::Engine;
use operit_host_api::FileSystemResource::FileSystemResource;
use serde_json::{json, Value};
use std::sync::Arc;
use operit_host_api::{
    FileEntry, FileExistence, FileInfo, FileSystemHost, FindFilesRequest, GrepCodeRequest,
    GrepCodeResult, HostEnvironmentDescriptor, HostError, HostResult,
};

type FilePresentation = Arc<dyn for<'a> Fn(&'a str, &'a str, &'a str) -> operit_host_api::HostOperationFuture<'a, ()> + Send + Sync>;

#[derive(Clone, Default)]
pub struct AndroidFileSystemHost {
    inner: operit_host_native_common::PosixFileSystemHost,
    presentation: Option<FilePresentation>,
}

impl AndroidFileSystemHost {
    pub fn new() -> Self {
        Self {
            inner: operit_host_native_common::PosixFileSystemHost::new(),
            presentation: None,
        }
    }

    pub fn withPresentation(presentation: FilePresentation) -> Self {
        Self { inner: operit_host_native_common::PosixFileSystemHost::new(), presentation: Some(presentation) }
    }
}

#[operit_host_api::async_trait]
impl FileSystemHost for AndroidFileSystemHost {
    /// Opens an app-owned log file through the native file host.
    fn openAppendFile(&self, path: &str) -> HostResult<Box<dyn operit_host_api::FileAppendHandle>> {
        self.inner.openAppendFile(path)
    }
    fn envLabel(&self) -> &str {
        "android"
    }

    /// Reports actual Core privileges and removes redundant Root authorization actions.
    fn environmentDescriptor(&self) -> HostEnvironmentDescriptor {
        let mut descriptor = HostEnvironmentDescriptor::android();
        #[cfg(target_os = "android")]
        if unsafe { libc::geteuid() } == 0 {
            descriptor.privilege = operit_host_api::HostPrivilege::AndroidRoot;
            descriptor.isolation = operit_host_api::HostIsolation::None;
            for requirement in &mut descriptor.onboardingRequirements {
                if matches!(requirement.id.as_str(), "android.fileManagement" | "android.root" | "android.shizuku" | "android.batteryOptimization") {
                    requirement.status = operit_host_api::HostRequirementStatus::Satisfied;
                    requirement.action = operit_host_api::HostRequirementAction::None;
                }
            }
        }
        descriptor
    }

    fn validatePath(&self, path: &str, paramName: &str) -> HostResult<()> {
        if path.trim().is_empty() {
            return Err(HostError::new(format!("{paramName} parameter is required")));
        }
        // A bare VFS namespace path means the resolver fell through: writing it would
        // land on the real filesystem under a directory this host invents.
        operit_host_native_common::rejectVfsNamespacePath(path)?;
        if let Some(resource) = FileSystemResource::parse(path)? {
            if resource.backend != "android_documents" { return Err(HostError::new("Unsupported Android filesystem backend")); }
            // Encoded resource addresses are served by the document backend. Accepting
            // them here would let the inner native host create the target instead.
            return Err(HostError::new(format!(
                "Invalid path: '{path}'. Resource addresses are handled by the document backend, not the native host."
            )));
        }
        if !std::path::Path::new(path).is_absolute() {
            return Err(HostError::new(format!(
                "Invalid path: '{path}'. Path must be an absolute Android path."
            )));
        }
        Ok(())
    }

    fn listFiles(&self, path: &str) -> HostResult<Vec<FileEntry>> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "listFiles", "path": path}))?;
            return serde_json::from_value(value).map_err(|e| HostError::new(e.to_string()));
        }
        self.inner.listFiles(path)
    }

    fn readFile(&self, path: &str) -> HostResult<String> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "readFileBytes", "path": path}))?;
            return String::from_utf8(decodeBytes(value)?).map_err(|e| HostError::new(e.to_string()));
        }
        self.inner.readFile(path)
    }

    fn readFileWithLimit(&self, path: &str, maxBytes: usize) -> HostResult<String> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "readFileWithLimit", "path": path, "maxBytes": maxBytes}))?;
            return Ok(String::from_utf8_lossy(&decodeBytes(value)?).into_owned());
        }
        self.inner.readFileWithLimit(path, maxBytes)
    }

    fn readFileBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "readFileBytes", "path": path}))?;
            return decodeBytes(value);
        }
        self.inner.readFileBytes(path)
    }

    fn readFileBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "readFileBytesRange", "path": path, "offset": offset, "length": length}))?;
            return decodeBytes(value);
        }
        self.inner.readFileBytesRange(path, offset, length)
    }

    fn writeFile(&self, path: &str, content: &str, append: bool) -> HostResult<()> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "writeFile", "path": path, "content": base64::engine::general_purpose::STANDARD.encode(content.as_bytes()), "append": append}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.writeFile(path, content, append)
    }

    fn writeFileBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "writeFileBytes", "path": path, "content": base64::engine::general_purpose::STANDARD.encode(content)}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.writeFileBytes(path, content)
    }

    /// Appends transfer chunks through the backend that owns the file resource.
    fn appendFileBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "writeFile", "path": path,
                "content": base64::engine::general_purpose::STANDARD.encode(content), "append": true}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.appendFileBytes(path, content)
    }

    fn deleteFile(&self, path: &str, recursive: bool) -> HostResult<()> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "deleteFile", "path": path, "recursive": recursive}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.deleteFile(path, recursive)
    }

    fn fileExists(&self, path: &str) -> HostResult<FileExistence> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "fileExists", "path": path}))?;
            return serde_json::from_value(value).map_err(|e| HostError::new(e.to_string()));
        }
        self.inner.fileExists(path)
    }

    fn moveFile(&self, source: &str, destination: &str) -> HostResult<()> {
        if isResource(source)? || isResource(destination)? {
            let value = crate::document_filesystem::call(json!({"operation": "moveFile", "source": source, "destination": destination, "recursive": true}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.moveFile(source, destination)
    }

    fn copyFile(&self, source: &str, destination: &str, recursive: bool) -> HostResult<()> {
        if isResource(source)? || isResource(destination)? {
            let value = crate::document_filesystem::call(json!({"operation": "copyFile", "source": source, "destination": destination, "recursive": recursive}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.copyFile(source, destination, recursive)
    }

    fn makeDirectory(&self, path: &str, createParents: bool) -> HostResult<()> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "makeDirectory", "path": path, "createParents": createParents}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.makeDirectory(path, createParents)
    }

    fn findFiles(&self, request: FindFilesRequest) -> HostResult<Vec<String>> {
        if isResource(&request.path)? {
            let mut payload = serde_json::to_value(&request).map_err(|e| HostError::new(e.to_string()))?;
            payload["operation"] = json!("findFiles");
            let value = crate::document_filesystem::call(payload)?;
            return serde_json::from_value(value).map_err(|e| HostError::new(e.to_string()));
        }
        self.inner.findFiles(request)
    }

    fn fileInfo(&self, path: &str) -> HostResult<FileInfo> {
        if isResource(path)? {
            let value = crate::document_filesystem::call(json!({"operation": "fileInfo", "path": path}))?;
            return serde_json::from_value(value).map_err(|e| HostError::new(e.to_string()));
        }
        self.inner.fileInfo(path)
    }

    fn grepCode(&self, request: GrepCodeRequest) -> HostResult<GrepCodeResult> {
        if isResource(&request.path)? {
            let mut payload = serde_json::to_value(&request).map_err(|e| HostError::new(e.to_string()))?;
            payload["operation"] = json!("grepCode");
            let value = crate::document_filesystem::call(payload)?;
            return serde_json::from_value(value).map_err(|e| HostError::new(e.to_string()));
        }
        self.inner.grepCode(request)
    }

    fn zipFiles(&self, source: &str, destination: &str) -> HostResult<()> {
        if isResource(source)? || isResource(destination)? {
            let value = crate::document_filesystem::call(json!({"operation": "zipFiles", "source": source, "destination": destination}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.zipFiles(source, destination)
    }

    fn unzipFiles(&self, source: &str, destination: &str) -> HostResult<()> {
        if isResource(source)? || isResource(destination)? {
            let value = crate::document_filesystem::call(json!({"operation": "unzipFiles", "source": source, "destination": destination}))?;
            return if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid document operation response")) };
        }
        self.inner.unzipFiles(source, destination)
    }

    async fn openFile(&self, path: &str) -> HostResult<()> {
        self.validatePath(path, "path")?;
        if let Some(presentation) = &self.presentation {
            return presentation("openFile", path, "").await;
        }
        let value = crate::document_filesystem::call(json!({
            "operation": "openFile", "path": path
        }))?;
        if value.is_null() {
            Ok(())
        } else {
            Err(HostError::new("Invalid Android open-file response"))
        }
    }

    async fn shareFile(&self, path: &str, title: &str) -> HostResult<()> {
        self.validatePath(path, "path")?;
        if let Some(presentation) = &self.presentation {
            return presentation("shareFile", path, title).await;
        }
        let value = crate::document_filesystem::call(json!({"operation": "shareFile", "path": path, "title": title}))?;
        if value.is_null() { Ok(()) } else { Err(HostError::new("Invalid Android share-file response")) }
    }
}

fn isResource(path: &str) -> HostResult<bool> {
    Ok(FileSystemResource::parse(path)?.is_some())
}
fn decodeBytes(value: Value) -> HostResult<Vec<u8>> {
    let text = value.as_str().ok_or_else(|| HostError::new("Invalid document byte response"))?;
    base64::engine::general_purpose::STANDARD.decode(text).map_err(|e| HostError::new(e.to_string()))
}

#[cfg(test)]
mod presentation_tests {
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn open_and_share_forward_only_valid_paths_and_preserve_errors() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let saved = calls.clone();
        let host = AndroidFileSystemHost::withPresentation(Arc::new(move |operation, path, title| {
            saved.lock().unwrap().push((operation.to_string(), path.to_string(), title.to_string()));
            Box::pin(std::future::ready(if operation == "shareFile" { Err(HostError::new("share denied")) } else { Ok(()) }))
        }));
        host.openFile("/tmp/a").await.unwrap();
        assert!(host.shareFile("/tmp/a", "Example").await.unwrap_err().to_string().contains("share denied"));
        assert!(host.openFile("relative").await.is_err());
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1], ("shareFile".into(), "/tmp/a".into(), "Example".into()));
    }
}
