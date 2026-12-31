use std::path::PathBuf;
use std::sync::Arc;

use operit_host_api::HostManager::{HostManager, setDefaultHostRuntimeTaskSchedulerHost};
use operit_host_native_common::{NativeHostRuntimeTaskSchedulerHost, NativeRuntimeStorageHost, PosixFileSystemHost};
use operit_runtime::services::FileSelectionService::FileSelectionService;
use operit_runtime::services::ChatBackupDirectoryService::ChatBackupDirectoryService;
use operit_vfs::VfsPath;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_util::stream::ReverseStream::ReverseStream;

/// Owns an isolated host filesystem used by the picker and the VFS reader.
struct Fixture {
    root: PathBuf,
    storage: Arc<NativeRuntimeStorageHost>,
    service: FileSelectionService,
    vfs: VisualFileSystem,
    backup: ChatBackupDirectoryService,
}

impl Fixture {
    /// Connects the picker and VFS to exactly the same runtime storage host.
    async fn new() -> Self {
        setDefaultHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let root = std::env::temp_dir().join(format!(
            "operit-file-selection-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        std::fs::create_dir_all(&root).unwrap();
        let runtime = root.join("runtime");
        let workspaces = root.join("workspaces");
        let storage = Arc::new(NativeRuntimeStorageHost::new(
            runtime.clone(),
            workspaces.clone(),
        ));
        let files = Arc::new(PosixFileSystemHost::new());
        let host = HostManager {
            runtimeStorageHost: Some(storage.clone()),
            runtimeStorageWriteHost: Some(storage.clone()),
            runtimeSqliteHost: Some(storage.clone()),
            fileSystemHost: Some(files.clone()),
            ..HostManager::default()
        };
        Self {
            root,
            storage: storage.clone(),
            service: FileSelectionService::getInstance(&host).unwrap(),
            backup: ChatBackupDirectoryService::getInstance(&host).await.unwrap(),
            vfs: VisualFileSystem::fromStorage(files, storage).unwrap(),
        }
    }
}

/// Detects deleted destinations instead of recreating them, and preserves unrelated files.
#[tokio::test]
async fn backup_directory_publication_and_missing_directory_checks() {
    let fixture = Fixture::new().await;
    let selected = fixture.root.join("user-backups");
    std::fs::create_dir(&selected).unwrap();
    std::fs::write(selected.join("unrelated.txt"), "keep").unwrap();
    let source = serde_json::json!({
        "namespace":"/virtual/local/folders", "backend":"native", "root":selected, "name":"Backups",
    }).to_string();
    let directory = fixture.service.mountDirectory(source).unwrap();
    fixture.backup.checkDirectory(directory.clone()).unwrap();
    fixture.backup.checkDirectory(directory.clone()).unwrap();
    assert_eq!(std::fs::read_dir(&selected).unwrap().count(), 1);
    assert_eq!(std::fs::read_to_string(selected.join("unrelated.txt")).unwrap(), "keep");
    assert!(fixture.backup.checkDirectory(selected.to_string_lossy().into_owned()).is_err());
    let name = "operit-chats-source-2026-11-19-123.sqlite";
    std::fs::write(selected.join(name), b"incomplete database").unwrap();
    assert!(fixture.backup.createBackup(directory.clone(), name.into()).await.is_err());
    let database = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(fixture.storage.clone(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap();
    database.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("backup-chat".into(),"Snapshot".into(),1)).await.unwrap();
    let valid = "operit-chats-source-2026-11-19-456.sqlite.gz";
    // A backup must see the committed WAL and leave the live connection (including TEMP state) intact.
    database.store().executeBatch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        CREATE TEMP TABLE live_connection(id INTEGER); UPDATE chats SET title='WAL snapshot';").await.unwrap();
    let active = database.store().beginChatExecution("backup-chat").await.unwrap();
    let info = fixture.backup.createBackup(directory.clone(), valid.into()).await.unwrap();
    active.release().unwrap();
    assert_eq!(database.store().queryScalar::<i64>("SELECT count(*) FROM temp.live_connection", vec![]).await.unwrap(), 0);
    assert_eq!(info.createdAt, 456);
    assert_eq!(fixture.backup.listBackups(directory.clone()).unwrap().len(), 3);
    let compressed = std::fs::read(selected.join(valid)).unwrap();
    assert!(compressed.starts_with(&[0x1f, 0x8b]));
    let damaged = fixture.service.createFile("damaged.sqlite.gz".into()).unwrap();
    fixture.vfs.writeFileBytes(&damaged, &compressed[..compressed.len() - 1]).unwrap();
    assert!(fixture.backup.inspectBackup(damaged.clone()).await.is_err());
    fixture.service.deleteFile(damaged).unwrap();
    database.store().execute("UPDATE chats SET title='After backup'", vec![]).await.unwrap();
    assert!(fixture.backup.stageBackup(directory.clone(), "operit-chats-missing-789.sqlite".into()).is_err());
    assert_eq!(database.store().queryScalar::<String>("SELECT title FROM chats", vec![]).await.unwrap(), "After backup");
    // Listing a plausible filename is not sufficient proof of a usable SQLite backup.
    let invalid = fixture.backup.stageBackup(directory.clone(), name.into()).unwrap();
    assert!(fixture.backup.inspectBackup(invalid.clone()).await.is_err());
    fixture.service.deleteFile(invalid).unwrap();
    let empty = fixture.service.createFile("empty.sqlite".into()).unwrap();
    fixture.vfs.writeFile(&empty, "", false).unwrap();
    assert!(fixture.backup.inspectBackup(empty.clone()).await.is_err());
    fixture.service.deleteFile(empty).unwrap();
    assert!(fixture.backup.inspectBackup("/operitapp/data/database/operit2.sqlite".into()).await.is_err());
    let staged = fixture.backup.stageBackup(directory.clone(), valid.into()).unwrap();
    let mut preview = fixture.backup.inspectBackup(staged.clone()).await.unwrap();
    assert_eq!((preview.chats, preview.messages), (1, 0));
    assert!(preview.bytes > compressed.len() as i64);
    let legacy = fixture.service.createFile("legacy.sqlite".into()).unwrap();
    fixture.vfs.copyFile(&staged, &legacy, false).unwrap();
    assert_eq!(fixture.backup.inspectBackup(legacy.clone()).await.unwrap().chats, 1);
    fixture.service.deleteFile(legacy).unwrap();
    preview.bytes += 1;
    assert!(fixture.backup.restoreSelectedFile(staged.clone(), preview.clone()).await.is_err());
    assert!(fixture.vfs.fileExists(&staged).unwrap().exists);
    preview.bytes -= 1;
    preview.chats = 0;
    assert!(fixture.backup.restoreSelectedFile(staged.clone(), preview).await.is_err());
    fixture.service.deleteFile(staged).unwrap();
    assert_eq!(database.store().queryScalar::<String>("SELECT title FROM chats", vec![]).await.unwrap(), "After backup");
    // A failure initializing synchronization after the file swap must put the original back.
    let broken = fixture.backup.stageBackup(directory.clone(), valid.into()).unwrap();
    let preview = fixture.backup.inspectBackup(broken.clone()).await.unwrap();
    let key = operit_store::RuntimeStorageHost::runtimeStoragePath(std::path::Path::new(&broken));
    let mut connection = operit_host_api::RuntimeSqliteHost::openSqliteDatabase(fixture.storage.as_ref(), &key).unwrap();
    connection.executeBatch("DROP TABLE sync_sql_operations").unwrap();
    drop(connection);
    assert!(fixture.backup.restoreSelectedFile(broken.clone(), preview).await.is_err());
    fixture.service.deleteFile(broken).unwrap();
    assert_eq!(database.store().queryScalar::<String>("SELECT title FROM chats", vec![]).await.unwrap(), "After backup");
    assert!(database.store().tableExists("sync_sql_operations").await.unwrap());
    let restore = async || {
        let path = fixture.backup.stageBackup(directory.clone(), valid.into()).unwrap();
        let preview = fixture.backup.inspectBackup(path.clone()).await.unwrap();
        let result = fixture.backup.restoreSelectedFile(path.clone(), preview).await;
        fixture.service.deleteFile(path).unwrap();
        result
    };
    let lease = database.store().beginChatExecution("backup-chat").await.unwrap();
    assert!(restore().await.is_err());
    lease.release().unwrap();
    // An individually picked and renamed file needs neither a folder grant nor a timestamp.
    let picked = fixture.service.createFile("my chats.sqlite.gz".into()).unwrap();
    fixture.vfs.copyFile(&format!("{directory}/{valid}"), &picked, false).unwrap();
    let preview = fixture.backup.inspectBackup(picked.clone()).await.unwrap();
    fixture.backup.restoreSelectedFile(picked.clone(), preview).await.unwrap();
    assert!(!fixture.vfs.fileExists(&picked).unwrap().exists);
    assert!(selected.join(valid).exists());
    assert_eq!(database.store().queryScalar::<String>("SELECT title FROM chats", vec![]).await.unwrap(), "WAL snapshot");
    assert!(operit_store::sync::SqlChatSyncStore::SqlChatSyncStore::newWithStorage(fixture.storage.clone(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &database).await.unwrap().restoration().await.unwrap().is_some());
    assert_eq!(database.store().queryScalar::<i64>("SELECT count(*) FROM _operit_transaction_initialization", vec![]).await.unwrap(), 0);
    let manager = operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(
        fixture.storage.clone(), fixture.storage.clone(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(),
    ).await.unwrap();
    database.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("after-restore-chat".into(), "Later".into(), 2)).await.unwrap();
    manager.setCurrentChatId("after-restore-chat".into()).await.unwrap();
    restore().await.unwrap();
    assert!(!manager.chatExists("after-restore-chat".into()).await.unwrap());
    assert_eq!(manager.currentChatIdFlow().unwrap(), None);
    manager.setCurrentChatId("backup-chat".into()).await.unwrap();
    restore().await.unwrap();
    assert_eq!(manager.currentChatIdFlow().unwrap().as_deref(), Some("backup-chat"));
    assert!(fixture.backup.removeBackup(directory.clone(), "unrelated.txt".into()).is_err());
    assert!(fixture.backup.createBackup(directory.clone(), "operit-chats-../escape.sqlite".into()).await.is_err());
    std::fs::rename(&selected, fixture.root.join("moved-backups")).unwrap();
    assert!(fixture.backup.checkDirectory(directory).is_err());
    assert!(!selected.exists());
    assert_eq!(std::fs::read_to_string(fixture.root.join("moved-backups/unrelated.txt")).unwrap(), "keep");
}

/// Simulates process death after installation but before the restore was confirmed.
#[tokio::test]
async fn interrupted_restore_reinstates_original_before_open() {
    use operit_host_api::{RuntimeSqliteHost, RuntimeStorageHost};
    let fixture = Fixture::new().await;
    let live = operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH;
    let saved = format!("{live}.restore-pending");
    let storage = Arc::new(NativeRuntimeStorageHost::new(fixture.root.join("restart"), fixture.root.join("ws")));
    storage.openSqliteDatabase(&saved).unwrap().executeBatch("CREATE TABLE original(id INTEGER)").unwrap();
    storage.writeBytes(live, b"rejected").unwrap();
    storage.writeBytes(&format!("{live}-wal"), b"interrupted").unwrap();
    let database = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(
        storage.clone(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(),
    ).await.unwrap();
    assert!(database.store().tableExists("original").await.unwrap());
    assert!(!storage.exists(&saved).unwrap());
}

/// A restored chat can keep its ID and metadata while every open message window changes.
#[tokio::test]
async fn restore_refreshes_open_chat_with_unchanged_id() {
    use operit_host_native_common::NativeHostJavaScriptRuntimeHost;
    use operit_runtime::core::application::OperitApplication::OperitApplication;
    use operit_model::ChatMessage::ChatMessage;

    let fixture = Fixture::new().await;
    let application = OperitApplication::newWithContext(HostManager {
        fileSystemHost: Some(Arc::new(PosixFileSystemHost::new())),
        runtimeStorageHost: Some(fixture.storage.clone()),
        runtimeSqliteHost: Some(fixture.storage.clone()),
        hostRuntimeTaskSchedulerHost: Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new())),
        hostJavaScriptRuntimeHost: Some(Arc::new(NativeHostJavaScriptRuntimeHost::new())),
        ..HostManager::default()
    }).await;
    let selected = fixture.root.join("restore-open-chat");
    std::fs::create_dir(&selected).unwrap();
    let directory = fixture.service.mountDirectory(serde_json::json!({
        "namespace": "/virtual/local/folders", "backend": "native", "root": selected, "name": "Backup"
    }).to_string()).unwrap();
    let name = "operit-chats-previous-123.sqlite.gz";
    let messages = {
        let mut holder = application.chatRuntimeHolder.lock().await;
        let history = &mut holder.coreForTarget("main").unwrap().chatHistoryDelegate;
        let manager = &history.chatHistoryManager;
        let draft = manager.newChatDraft("Same chat".into(), Default::default(), None, None).await.unwrap();
        let id = manager.commitChatDraft(draft, None).await.unwrap().id;
        manager.addMessage(id.clone(), ChatMessage::new_with_markdown_timestamp("user".into(), "before".into(), 123)).await.unwrap();
        fixture.backup.createBackup(directory.clone(), name.into()).await.unwrap();
        manager.addMessage(id.clone(), ChatMessage::new_with_markdown_timestamp("user".into(), "after".into(), 456)).await.unwrap();
        history.openChatHistory(id.clone(), true).await.unwrap();
        history.chatMessageFlowForChat(id).await
    };
    assert_eq!(messages.value().len(), 2);
    let staged = fixture.backup.stageBackup(directory, name.into()).unwrap();
    let preview = fixture.backup.inspectBackup(staged.clone()).await.unwrap();
    assert_eq!((preview.chats, preview.messages), (1, 1));
    application.restoreChatDatabase(staged, preview).await.unwrap();
    assert_eq!(messages.value().len(), 1);
    assert_eq!(messages.value()[0].timestamp, 123);
}

/// Reads imported JSON through the same VFS surface used by file tools.
#[tokio::test]
async fn selected_json_is_readable_through_vfs_after_stream_commit() {
    let fixture = Fixture::new().await;
    let content = br#"{"entries":{"0":{"content":"world book","key":["world"]}}}"#;
    let path = fixture
        .service
        .createFile("Reborn2.4.2.json".into())
        .unwrap();
    let (mut sender, stream) = ReverseStream::channel();
    let (sent, written) = tokio::join!(
        async {
            for chunk in content.chunks(7) {
                sender.send(chunk.to_vec()).await?;
            }
            sender.close();
            Ok::<_, String>(())
        },
        fixture
            .service
            .writeFile(path.clone(), content.len() as i64, stream),
    );
    sent.unwrap();
    written.unwrap();
    assert!(path.starts_with("/operitapp/data/temp/clean_on_exit/file_picker/"));
    assert!(path.ends_with("/Reborn2.4.2.json"));
    assert_eq!(fixture.vfs.readFile(&path).unwrap().as_bytes(), content);
    assert_eq!(
        fixture.vfs.fileExists(&path).unwrap().size,
        content.len() as i64
    );
    fixture.service.deleteFile(path.clone()).unwrap();
    assert!(!fixture.vfs.fileExists(&path).unwrap().exists);
}

/// Rejects truncated streams without exposing a partially written VFS file.
#[tokio::test]
async fn truncated_selection_is_not_published() {
    let fixture = Fixture::new().await;
    let path = fixture.service.createFile("book.json".into()).unwrap();
    let (mut sender, stream) = ReverseStream::channel();
    sender.send(b"{}".to_vec()).await.unwrap();
    sender.close();
    let error = fixture
        .service
        .writeFile(path.clone(), 3, stream)
        .await
        .unwrap_err();
    assert!(error.starts_with("Selected file byte length mismatch"));
    assert!(!fixture.vfs.fileExists(&path).unwrap().exists);
}

/// Prevents physical source paths from becoming destinations for host writes.
#[tokio::test]
async fn physical_paths_and_oversized_chunks_are_rejected() {
    let fixture = Fixture::new().await;
    let (mut sender, stream) = ReverseStream::channel();
    sender.close();
    assert!(fixture
        .service
        .writeFile("/private/var/mobile/tmp/book.json".into(), 0, stream,)
        .await
        .is_err());

    let path = fixture.service.createFile("book.json".into()).unwrap();
    let (mut sender, stream) = ReverseStream::channel();
    sender.send(vec![0; 1024 * 1024 + 1]).await.unwrap();
    sender.close();
    assert!(fixture
        .service
        .writeFile(path.clone(), 1024 * 1024 + 1, stream)
        .await
        .is_err());
    assert!(!fixture.vfs.fileExists(&path).unwrap().exists);
}

/// Resolves selected directories through their registered host mount backend.
#[tokio::test]
async fn directory_selection_returns_a_readable_vfs_mount() {
    let fixture = Fixture::new().await;
    let selected = fixture.root.join("selected");
    std::fs::create_dir(&selected).unwrap();
    std::fs::write(selected.join("book.json"), b"{}").unwrap();
    let source = serde_json::json!({
        "namespace": "/virtual/local/folders",
        "backend": "native",
        "root": selected,
        "name": "selected",
    });
    let path = fixture.service.mountDirectory(source.to_string()).unwrap();
    assert!(path.starts_with("/virtual/local/folders/"));
    assert!(fixture.vfs.fileExists(&path).unwrap().isDirectory);
    assert_eq!(
        fixture.vfs.readFile(&format!("{path}/book.json")).unwrap(),
        "{}"
    );
}
