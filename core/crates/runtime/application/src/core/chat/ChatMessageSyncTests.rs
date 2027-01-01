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
async fn replica() -> (Arc<AppDatabase>, SqlChatSyncStore, RuntimeFileSyncStore) {
    let root = std::env::temp_dir().join(format!("operit-chat-sync-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let paths = RuntimeStorePaths::default();
    let db = AppDatabase::getDatabaseWithStorage(host.clone(), paths.clone()).await.unwrap();
    let store = SqlChatSyncStore::newWithStorage(host.clone(), paths, &db).await.unwrap();
    (db, store, RuntimeFileSyncStore::new(host, "runtime/sync"))
}

/// Checks every visible checkpoint, including a lost export and a completed reply.
#[tokio::test]
async fn live_chat_revisions_round_trip_through_sql_and_blob_transport() {
    let (db, source, files) = replica().await;
    let (peer, target, blobs) = replica().await;
    let (sender, receiver) = (ChatMessageSync::default(), ChatMessageSync::default());
    db.chatDao().insertChat(ChatEntity::new("chat".into(), "Live".into(), 1)).await.unwrap();
    let mut msg = ChatMessage::new_with_markdown_timestamp("ai".into(), String::new(), 42);
    msg.pluginExtensions.insert("host.chat.identity".into(), json!({"title":"Operit","avatarUri":null}));
    db.messageDao().insertMessage(MessageEntity::fromChatMessage("chat".into(), msg, 0, 0)).await.unwrap();
    let identity: String = db.store().queryScalar("SELECT pluginExtensions FROM messages WHERE timestamp=42", vec![]).await.unwrap();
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
        db.messagePartDao().replaceParts("chat", 42, 0, rows.clone()).await.unwrap();
        if n == 12 {
            db.store().execute("UPDATE messages SET completedAt=123", vec![]).await.unwrap();
        }
        source.recordMessageSnapshot("chat", 42).await.unwrap();
        let receipt = target.receipt().await.unwrap();
        let mut clock = json!({});
        receiver.advertise(&receipt, &mut clock);
        let original = source.operationsSince(&receipt, &[], 10).await.unwrap().pop().unwrap();
        let export = sender.export(original.clone(), &receipt, &sender.peerBases(&clock)).unwrap();
        if n == 4 {
            continue;
        }
        assert_eq!(export.payload.get("partDelta").is_some(), n > 0);
        assert_eq!(sender.export(original.clone(), &receipt, &[]).unwrap(), original);
        full += serde_json::to_vec(&original).unwrap().len();
        let wire = files.prepareTransactionForTransport(export).await.unwrap();
        sent += serde_json::to_vec(&wire).unwrap().len() + serde_json::to_vec(&clock).unwrap().len();
        if let Some(reference) = RuntimeFileSyncStore::requiredBlob(&wire).unwrap() {
            assert_eq!(n, 0);
            let bytes = files.readBlob(&reference).await.unwrap();
            sent += bytes.len();
            blobs.writeBlob(&reference, bytes).await.unwrap();
        }
        let incoming = blobs.hydrateTransaction(wire).await.unwrap();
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
            assert_eq!(target.receipt().await.unwrap(), receipt);
        }
        for _ in 0..2 {
            let restored = receiver.restore(incoming.clone()).unwrap();
            assert_eq!(restored, original);
            target.applyOperation(&restored).await.unwrap();
            receiver.committed(std::iter::once(&restored));
        }
        assert_eq!(peer.messagePartDao().getPartsForMessage("chat", 42, 0).await.unwrap(), rows);
        let local = source.syncManifest().await.unwrap();
        let remote = target.syncManifest().await.unwrap();
        assert_eq!(local.revision, remote.revision);
        assert_eq!(local.contentBytes, remote.contentBytes);
        assert_eq!(local.digest, remote.digest, "unexpected full correction at checkpoint {n}");
    }
    eprintln!("12 live revisions: full={full} sent={sent}");
    assert!(sent * 5 < full);
    let mut idle = json!({});
    receiver.advertise(&target.receipt().await.unwrap(), &mut idle);
    assert_eq!(idle, json!({}));
    assert_eq!(peer.messageDao().getMessageByTimestamp("chat", 42).await.unwrap().unwrap().completedAt, 123);
    assert!(source.operationsSince(&target.receipt().await.unwrap(), &[], 10).await.unwrap().is_empty());
}

/// Builds synthetic streaming rows without reading an existing chat or host root.
fn streamingRevision(entity: &str, sequence: i64, count: usize, part_bytes: usize) -> SyncOperation {
    let mut op = SyncOperation {
        opId: format!("author:{sequence}"),
        originDeviceId: "author".into(),
        sequence,
        domain: "chat".into(),
        entityType: "message".into(),
        entityId: entity.into(),
        operation: "upsert".into(),
        semantics: SyncOperationSemantics::EntityState,
        payload: json!({
            "messageRows": [{"sender": "ai", "completedAt": 0}],
            "partRows": (0..count).map(|index| json!({
                "id": format!("{entity}:{index}"),
                "partIndex": index,
                "content": "x".repeat(part_bytes),
            })).collect::<Vec<_>>(),
        }),
        createdAt: sequence,
        schemaVersion: 1,
    };
    op.payload.sort_all_objects();
    op
}

/// Reuses unchanged parts even when two full 170-part revisions would exceed the budget.
#[test]
fn large_streaming_revisions_share_parts_and_advance_acknowledged_bases() {
    let (sender, receiver) = (ChatMessageSync::default(), ChatMessageSync::default());
    let mut receipt = SyncReceipt::default();
    let mut original = streamingRevision("large", 1, 170, 26 * 1024);
    let mut clock = json!({});
    for sequence in 1..=3 {
        original.sequence = sequence;
        original.opId = format!("author:{sequence}");
        let Value::String(text) = &mut original.payload["partRows"][169]["content"] else { panic!() };
        text.push_str("tail");
        let exported = sender.export(original.clone(), &receipt, &sender.peerBases(&clock)).unwrap();
        if sequence > 1 {
            assert_eq!(exported.payload["partDelta"]["base"], clock["chatMessageBases"][0]);
            assert!(exported.payload["partRows"][0].is_null());
            assert_eq!(exported.payload["partRows"][169], "tail");
            assert!(serde_json::to_vec(&exported).unwrap().len() < 4096);
        }
        let restored = receiver.restore(exported).unwrap();
        assert_eq!(restored, original);
        receiver.committed(std::iter::once(&restored));
        receipt.observe(&restored.originDeviceId, restored.sequence);
        receiver.advertise(&receipt, &mut clock);
        assert_eq!(clock["chatMessageBases"], json!([digest(&original).unwrap()]));
        for sync in [&sender, &receiver] {
            let recent = sync.recent.load();
            assert!(retainedPartBytes(&recent) <= MAX_CACHED_PART_BYTES);
            if sequence > 1 { assert!(Arc::ptr_eq(&recent[0].parts[0], &recent[1].parts[0])); }
        }
    }
}

/// Rejects an unfit replacement rather than immediately evicting the acknowledged base.
#[test]
fn cache_budget_keeps_large_in_use_base_when_replacement_cannot_fit() {
    let (sender, receiver) = (ChatMessageSync::default(), ChatMessageSync::default());
    let first = streamingRevision("single", 1, 1, 5 * 1024 * 1024);
    let full = sender.export(first.clone(), &SyncReceipt::default(), &[]).unwrap();
    let restored = receiver.restore(full).unwrap();
    receiver.committed(std::iter::once(&restored));
    let mut receipt = SyncReceipt::default();
    receipt.observe("author", 1);
    let mut clock = json!({});
    receiver.advertise(&receipt, &mut clock);
    let mut replacement = first.clone();
    replacement.sequence = 2;
    replacement.opId = "author:2".into();
    replacement.payload["partRows"][0]["content"] = json!("z".repeat(5 * 1024 * 1024));
    let full = sender.export(replacement.clone(), &receipt, &sender.peerBases(&clock)).unwrap();
    assert!(full.payload.get("partDelta").is_none());
    assert_eq!(receiver.restore(full).unwrap(), replacement);
    receiver.committed(std::iter::once(&replacement));
    receipt.observe("author", 2);
    let mut retained_clock = json!({});
    receiver.advertise(&receipt, &mut retained_clock);
    assert_eq!(retained_clock, clock);
    assert_eq!(sender.peerBases(&clock).len(), 1);

    let mut appended = first.clone();
    appended.sequence = 3;
    appended.opId = "author:3".into();
    let Value::String(text) = &mut appended.payload["partRows"][0]["content"] else { panic!() };
    text.push_str("tail");
    let delta = sender.export(appended.clone(), &receipt, &sender.peerBases(&clock)).unwrap();
    assert_eq!(delta.payload["partRows"][0], json!("tail"));
    let restored = receiver.restore(delta).unwrap();
    assert_eq!(restored, appended);
    receiver.committed(std::iter::once(&restored));

    let oversized = streamingRevision("oversized", 4, 1, MAX_CACHED_PART_BYTES + 1);
    sender.export(oversized.clone(), &receipt, &[]).unwrap();
    receiver.committed(std::iter::once(&oversized));
    for sync in [&sender, &receiver] {
        let recent = sync.recent.load();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].hash, digest(&first).unwrap());
        assert!(retainedPartBytes(&recent) <= MAX_CACHED_PART_BYTES);
    }
}
