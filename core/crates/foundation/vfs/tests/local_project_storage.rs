use std::sync::Arc;
use operit_host_contract::{FileSource, RuntimeStorageHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_vfs::{VfsPath, VisualFileSystem::VisualFileSystem};

/// Keeps VFS, native terminal paths and storage bytes on the same private identity mapping.
#[test]
fn local_projects_use_the_owning_hosts_backing_directory() {
    let root = std::env::temp_dir().join(format!("operit-project-mapping-{}", uuid::Uuid::new_v4()));
    let storage = Arc::new(NativeRuntimeStorageHost::new(
        root.join("selected/identities/identity-test"), root.join("workspaces"),
    ).withLocalWorkspaceRoot(|runtime| Ok(runtime.parent().unwrap().join("private/identity-test/data/local_workspaces"))));
    storage.writeBytes("runtime/data/local_workspaces/工程/main.sh", b"echo hello").unwrap();
    let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), storage.clone()).unwrap();
    let file = filesystem.file("/operitapp/data/data/local_workspaces/工程/main.sh").unwrap();
    let physical = storage.localWorkspaceRootDir().unwrap().join("工程/main.sh");
    assert_eq!(FileSource::nativePath(&file).unwrap(), physical.to_string_lossy().replace('\\', "/"));
    assert_eq!(std::fs::read(physical).unwrap(), b"echo hello");
    assert_eq!(filesystem.readFileBytes("/operitapp/data/data/local_workspaces/工程/main.sh").unwrap(), b"echo hello");
    assert!(!storage.runtimeRootDir().unwrap().join("data/local_workspaces/工程/main.sh").exists());
    assert!(storage.isSnapshotExcludedPath("runtime/data/local_workspaces/工程"));
    assert_eq!(VfsPath::workspaceFolderSharing("node://operitapp/data/data/local_workspaces/工程"), Some(false));
    assert_eq!(VfsPath::workspaceFolderSharing("/operitapp/workspaces/工程"), Some(true));
    assert!(filesystem.listFiles("/operitapp/data/data").unwrap().iter().any(|entry| entry.name == "local_workspaces"));
    let project = VfsPath::workspaceBindingAddress("offline://operitapp/data/data/local_workspaces/new").unwrap();
    assert_eq!(project, "/operitapp/data/data/local_workspaces/new");
    assert_eq!(VfsPath::normalizeWorkspaceBindingPath(&project).unwrap(), project);
    assert_eq!(VfsPath::workspaceBindingAddress("offline://virtual/local/folders/id").unwrap(), "offline://virtual/local/folders/id");
    assert!(!filesystem.fileExists(&project).unwrap().exists);
    assert!(filesystem.listFiles(&project).unwrap().is_empty());
    assert!(filesystem.listFiles(&format!("{project}/missing")).is_err());
    assert!(storage.localWorkspaceRootDir().unwrap().join("new").is_dir());
    let existing = "/operitapp/data/data/local_workspaces/工程";
    assert_eq!(filesystem.openWorkspacePath(existing).unwrap(), existing);
    assert_eq!(filesystem.readFileBytes("/operitapp/data/data/local_workspaces/工程/main.sh").unwrap(), b"echo hello");
    std::fs::remove_dir_all(root).unwrap();
}
