//! Bounded asset transport preserves the repository's commit and sync semantics.
use base64::{engine::general_purpose::STANDARD, Engine};
use operit_host_api::{HostManager::setDefaultHostRuntimeTaskSchedulerHost, RuntimeStorageHost};
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::{
    repository::RuntimeStorageRepository::RuntimeStorageRepository,
    CoreNodeIdentityStore::CoreNodeIdentityStore,
    RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost},
};
use operit_util::stream::ReverseStream::{ReverseStream, ReverseStreamSender};
use std::{io::Cursor, sync::Arc};

/// Verifies the repository sends a bounded thumbnail and never overwrites the source.
#[tokio::test]
async fn thumbnails_shrink_large_images_and_preserve_alpha_and_original_bytes() {
    let root = std::env::temp_dir().join(format!("operit-thumbnail-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let store = RuntimeStorageRepository::withStorage(host.clone());
    let path = format!("{}/original.png", store.themeAssetsDirPath());
    for (width, height, alpha, expected) in [(5120, 640, 255, (1024, 128)), (16, 32, 80, (16, 32))] {
        let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([30, 100, 180, alpha]));
        let mut original = Cursor::new(Vec::new());
        pixels.write_to(&mut original, image::ImageFormat::Png).unwrap();
        host.writeBytes(&path, original.get_ref()).unwrap();
        let bytes = store.readImageThumbnail(path.clone()).await.unwrap();
        let preview = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(preview.dimensions(), expected);
        assert_eq!(preview.get_pixel(0, 0)[3], alpha);
        assert_eq!(host.readBytes(&path).unwrap(), *original.get_ref());
        if width > 1024 {
            assert!(bytes.len() < original.get_ref().len());
        }
    }
    host.writeBytes(&path, b"invalid").unwrap();
    assert!(store.readImageThumbnail(path).await.is_err());
    std::fs::remove_dir_all(root).unwrap();
}

/// Streams chunks from a separate worker under the channel capacity limit.
async fn upload(
    store: &RuntimeStorageRepository,
    path: &str,
    length: i64,
    chunks: Vec<Vec<u8>>,
) -> Result<(), String> {
    let (sender, stream) = ReverseStream::channel();
    /// Feeds the bounded stream while the repository receives its chunks.
    #[tokio::main(flavor = "current_thread")]
    async fn produce(mut sender: ReverseStreamSender<Vec<u8>>, chunks: Vec<Vec<u8>>) {
        for chunk in chunks {
            if sender.send(chunk).await.is_err() {
                break;
            }
        }
        sender.close();
    }
    let producer = tokio::task::spawn_blocking(move || produce(sender, chunks));
    let result = store.writeBytesStream(path.into(), length, stream).await;
    producer.await.unwrap();
    result
}

#[tokio::test]
async fn bounded_uploads_and_reads_preserve_complete_fonts_and_reject_incomplete_writes() {
    let root = std::env::temp_dir().join(format!("operit-font-stream-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host.clone());
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    CoreNodeIdentityStore::new(host.clone())
        .writeNodeId("font-source".into()).await
        .unwrap();
    let store = RuntimeStorageRepository::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
    let path = format!("{}/large.ttf", store.themeAssetsDirPath());
    let content = vec![0x5a; 1024 * 1024 + 29];
    upload(
        &store,
        &path,
        content.len() as i64,
        content.chunks(1024 * 1024).map(Vec::from).collect(),
    ).await
    .unwrap();
    assert_eq!(host.readBytes(&path).unwrap(), content);
    assert!(host.exists("runtime/sync").unwrap());
    assert_eq!(
        store
            .readBase64Chunk(path.clone(), 1024 * 1024, 1024 * 1024)
            .unwrap(),
        Some(STANDARD.encode([0x5a; 29]))
    );
    assert_eq!(
        store
            .readBase64Chunk(path.clone(), content.len() as i64, 1024)
            .unwrap(),
        Some(String::new())
    );
    assert_eq!(
        store
            .readBase64Chunk(format!("{path}.missing"), 0, 1024)
            .unwrap(),
        None
    );
    for (length, chunks) in [
        (100, vec![vec![1; 99]]),
        (1, vec![vec![1; 2]]),
        (1024 * 1024 + 1, vec![vec![1; 1024 * 1024 + 1]]),
        (-1, vec![]),
        (256 * 1024 * 1024 + 1, vec![]),
    ] {
        assert!(upload(&store, &path, length, chunks).await.is_err());
        assert_eq!(
            host.readBytes(&path).unwrap(),
            content,
            "failed upload must preserve the previous font"
        );
    }
    assert!(store.readBase64Chunk(path.clone(), -1, 1).is_err());
    assert!(store.readBase64Chunk(path, 0, 1024 * 1024 + 1).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
