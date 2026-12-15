use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::{
    ChatEntity::ChatEntity, ChatMessage::ChatMessage, MessageEntity::MessageEntity, MessagePart::MessagePart,
    MessagePartEntity::MessagePartEntity,
};
use operit_store::{
    db::AppDatabase::AppDatabase, sync::SqlChatSyncStore::SqlChatSyncStore,
    CoreNodeIdentityStore::CoreNodeIdentityStore, RuntimeFileSyncStore::RuntimeFileSyncStore,
    RuntimeStorePaths::RuntimeStorePaths,
};

/// Opens independent host roots for each side of the live exchange.
fn replica() -> (Arc<AppDatabase>, SqlChatSyncStore, RuntimeFileSyncStore) {
    let root = std::env::temp_dir().join(format!("operit-chat-sync-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    CoreNodeIdentityStore::new(host.clone()).initialize().unwrap();
    let paths = RuntimeStorePaths::default();
    let db = AppDatabase::getDatabaseWithStorage(host.clone(), paths.clone()).unwrap();
    let store = SqlChatSyncStore::newWithStorage(host.clone(), paths, &db).unwrap();
    (db, store, RuntimeFileSyncStore::new(host, "runtime/sync"))
}

/// Checks every visible checkpoint, including a lost export and a completed reply.
#[test]
fn live_chat_revisions_round_trip_through_sql_and_blob_transport() {
    let (db, source, files) = replica();
    let (peer, target, blobs) = replica();
    let (sender, receiver) = (ChatMessageSync::default(), ChatMessageSync::default());
    db.chatDao().insertChat(ChatEntity::new("chat".into(), "Live".into(), 1)).unwrap();
    let mut msg = ChatMessage::new_with_markdown_timestamp("ai".into(), String::new(), 42);
    msg.pluginExtensions.insert("host.chat.identity".into(), json!({"title":"Operit","avatarUri":null}));
    db.messageDao().insertMessage(MessageEntity::fromChatMessage("chat".into(), msg, 0, 0)).unwrap();
    let identity: String = db.store().queryScalar("SELECT pluginExtensions FROM messages WHERE timestamp=42", vec![]).unwrap();
    assert_eq!(identity, r#"{"host.chat.identity":{"avatarUri":null,"title":"Operit"}}"#);
    let (mut full, mut sent) = (0usize, 0usize);
    for n in 0..=12 {
        let mut parts = vec![MessagePart::thinking("reason".into(), 0, "想💡".repeat(4800 + 200 * n.min(8)))];
        if n >= 8 {
            parts.push(MessagePart::toolCall(
                "call".into(),
                1,
                "id".into(),
                "name".into(),
                std::collections::BTreeMap::from([("key".into(), format!("参数{}", n.min(9)))]),
            ));
            parts.push(MessagePart::markdown("text".into(), 2, "正文\n".repeat(200 * (n - 7))));
        }
        let rows = parts
            .into_iter()
            .map(|part| MessagePartEntity::fromMessagePart("chat".into(), 42, 0, part))
            .collect::<Vec<_>>();
        db.messagePartDao().replaceParts("chat", 42, 0, rows.clone()).unwrap();
        if n == 12 {
            db.store().execute("UPDATE messages SET completedAt=123", vec![]).unwrap();
        }
        source.recordMessageSnapshot("chat", 42).unwrap();
        let receipt = target.receipt().unwrap();
        let mut clock = json!({});
        receiver.advertise(&receipt, &mut clock);
        let original = source.operationsSince(&receipt, &[], 10).unwrap().pop().unwrap();
        let export = sender.export(original.clone(), &receipt, &sender.peerBases(&clock)).unwrap();
        if n == 4 {
            continue;
        }
        assert_eq!(export.payload.get("partDelta").is_some(), n > 0);
        assert_eq!(sender.export(original.clone(), &receipt, &[]).unwrap(), original);
        full += serde_json::to_vec(&original).unwrap().len();
        let wire = files.prepareTransactionForTransport(export).unwrap();
        sent += serde_json::to_vec(&wire).unwrap().len() + serde_json::to_vec(&clock).unwrap().len();
        if let Some(reference) = RuntimeFileSyncStore::requiredBlob(&wire).unwrap() {
            assert_eq!(n, 0);
            let bytes = files.readBlob(&reference).unwrap();
            sent += bytes.len();
            blobs.writeBlob(&reference, &bytes).unwrap();
        }
        let incoming = blobs.hydrateTransaction(wire).unwrap();
        if n == 5 {
            let bases = sender.peerBases(&clock);
            assert_eq!(sender.export(original.clone(), &SyncReceipt::default(), &bases).unwrap(), original);
            let mut other = original.clone();
            other.entityId = "other:42".into();
            assert_eq!(sender.export(other.clone(), &receipt, &bases).unwrap(), other);
            let mut edited = original.clone();
            edited.payload["partRows"][0]["content"] = json!("替换正文");
            assert_eq!(sender.export(edited.clone(), &receipt, &bases).unwrap(), edited);
            assert!(ChatMessageSync::default().restore(incoming.clone()).is_err());
            let mut invalid = incoming.clone();
            invalid.payload["partRows"][0] = json!("wrong");
            assert!(receiver.restore(invalid).is_err());
            assert_eq!(target.receipt().unwrap(), receipt);
        }
        for _ in 0..2 {
            let restored = receiver.restore(incoming.clone()).unwrap();
            assert_eq!(restored, original);
            target.applyOperation(&restored).unwrap();
            receiver.committed(std::iter::once(&restored));
        }
        assert_eq!(peer.messagePartDao().getPartsForMessage("chat", 42, 0).unwrap(), rows);
        let local = source.syncManifest().unwrap();
        let remote = target.syncManifest().unwrap();
        assert_eq!(local.revision, remote.revision);
        assert_eq!(local.contentBytes, remote.contentBytes);
        assert_eq!(local.digest, remote.digest, "unexpected full correction at checkpoint {n}");
    }
    eprintln!("12 live revisions: full={full} sent={sent}");
    assert!(sent * 5 < full);
    let mut idle = json!({});
    receiver.advertise(&target.receipt().unwrap(), &mut idle);
    assert_eq!(idle, json!({}));
    assert_eq!(peer.messageDao().getMessageByTimestamp("chat", 42).unwrap().unwrap().completedAt, 123);
    assert!(source.operationsSince(&target.receipt().unwrap(), &[], 10).unwrap().is_empty());
}
