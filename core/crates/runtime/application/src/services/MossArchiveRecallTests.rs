use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;

fn original(text: &str, at: i64) -> ChatMessage {
    let mut m = ChatMessage::new_with_markdown_timestamp("user".into(), text.into(), at);
    m.pluginExtensions.insert(
        "host.moss.turn".into(),
        json!({
          "id":format!("input-{at}"),"status":"accepted","worker":"test","userTimestamp":at,
          "inputDigest":input_digest(at,text),
        }),
    );
    m
}

fn history(path: &std::path::Path) -> ChatHistoryManager {
    crate::data::preferences::PreferenceSpaceMerge::installTestHostSecrets();
    let store = Arc::new(NativeRuntimeStorageHost::new(
        path.join("runtime"),
        path.join("workspaces"),
    ));
    let history = ChatHistoryManager::getInstanceWithStorage(
        store.clone(),
        store,
        operit_store::RuntimeStorePaths::RuntimeStorePaths::default(),
    )
    .unwrap();
    history.ensureMossChat("test").unwrap();
    history
}

#[test]
fn archive_only_follows_one_explicit_unambiguous_user_rename() {
    let source = "白昼以后统一叫窗台剧院。";
    let alias = original(source, 1);
    let query = "窗台剧院以前为什么停了？";
    assert_eq!(rename(source), Some(("白昼".into(), "窗台剧院".into())));
    assert_eq!(rename("把「白昼」改名为「窗台剧院」。"), rename(source));
    assert_eq!(
        rename("Daylight renamed to Cinema."),
        Some(("daylight".into(), "cinema".into()))
    );
    assert_eq!(rename("比如白昼改名为窗台剧院"), None);
    assert_eq!(rename("白昼改名为窗台剧院吗？"), None);
    assert_eq!(
        previous_name(&[alias.clone()], &BTreeSet::new(), query),
        Some("白昼".into())
    );
    assert!(previous_name(&[alias.clone()], &BTreeSet::new(), "窗台在哪里？").is_none());
    assert!(previous_name(
        &[alias.clone()],
        &BTreeSet::from([fingerprint(source)]),
        query
    )
    .is_none());
    assert!(previous_name(
        &[alias, original("夏夜改名为窗台剧院", 2)],
        &BTreeSet::new(),
        query
    )
    .is_none());
}

#[test]
fn archive_rechecks_selected_sources_after_160_rows_a_summary_edits_and_revocation() {
    let root = std::env::temp_dir().join(format!("operit-archive-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let h = history(&root.join("first"));
    let other = history(&root.join("second"));
    let insert = |m| {
        h.addMessage(MOSS_CHAT_ID.into(), m).unwrap();
    };
    let reason = "我的投影小剧场叫白昼。白天光线太强，画面不够亮，所以先放下。";
    let alias = "白昼以后统一叫窗台剧院。";
    insert(original(reason, DAY));
    insert(ChatMessage::new_with_markdown_timestamp(
        "ai".into(),
        "白昼可能是体积太大".into(),
        2 * DAY,
    ));
    insert(original(alias, 3 * DAY));
    insert(ChatMessage::new_with_markdown_timestamp(
        "summary".into(),
        "白昼据说已经购买".into(),
        5 * DAY,
    ));
    for i in 0..160 {
        insert(original(&format!("湖边骑自行车第{i}次"), 10 * DAY + i));
    }
    insert(original("白昼验证码不要记", 11 * DAY));
    insert(ChatMessage::new_with_markdown_timestamp("user".into(),"unverified".into(),12*DAY));
    let mut synthetic=original("intervention",13*DAY);
    synthetic.pluginExtensions.insert("host.moss.intervention".into(),json!({}));
    insert(synthetic);
    assert_eq!(h.mossPluginUserTimes(0).unwrap(),vec![11*DAY,10*DAY+159]);
    assert_eq!(h.mossPluginUserTimes(10*DAY+159).unwrap(),vec![11*DAY]);
    assert!(h.mossPluginUserTimes(11*DAY).unwrap().is_empty());
    let w = Window {
        start: 0,
        through: 180 * DAY,
        explicit: false,
    };
    let query = "窗台剧院以前为什么停了？";
    let get = |db: &ChatHistoryManager, forgotten: &BTreeSet<String>| {
        recall(db, forgotten, query, &keywords(query), &w).unwrap()
    };
    let clear = BTreeSet::new();
    assert!(get(&other, &clear).is_empty());
    let first = get(&h, &clear);
    assert_eq!(first.len(), 2, "{first:?}");
    assert!(first.iter().any(|v| v["text"] == reason));
    assert!(first.iter().any(|v| v["text"] == alias));
    assert_eq!(get(&h, &BTreeSet::from([fingerprint(reason)])).len(), 1);
    assert!(get(&h, &BTreeSet::from([fingerprint(alias)])).is_empty());
    h.clear_moss_recall_index().unwrap();
    assert_eq!(get(&h, &clear), first);
    // User corrections need a fresh host submission. An ordinary edit
    // cannot borrow the original input digest.
    let mut edited = original(reason, DAY);
    edited.parts[0].content = "白昼伪造的新版本".into();
    h.updateMessage(MOSS_CHAT_ID.into(), edited).unwrap();
    assert_eq!(get(&h, &clear).len(), 1);
    let correction = "我的投影小剧场叫白昼。支架挡窗，先放下。";
    h.updateMessage(MOSS_CHAT_ID.into(), original(correction, DAY))
        .unwrap();
    // Ordinary edits preserve host metadata. They can revoke a source but
    // cannot forge a fresh acceptance. A new submission can arrive late.
    assert_eq!(get(&h, &clear).len(), 1);
    insert(original(correction, DAY + 1));
    let live = get(&h, &clear);
    assert_eq!(live.len(), 2, "{live:?}");
    assert!(live.iter().any(|v| v["text"] == correction));
    assert!(!live.iter().any(|v| v["text"] == reason));
    h.deleteMessage(MOSS_CHAT_ID.into(), DAY).unwrap();
    h.deleteMessage(MOSS_CHAT_ID.into(), DAY + 1).unwrap();
    let final_hits = get(&h, &clear);
    assert_eq!(final_hits.len(), 1);
    assert_eq!(final_hits[0]["text"], alias);
    h.deleteMessage(MOSS_CHAT_ID.into(), 3 * DAY).unwrap();
    assert!(get(&h, &clear).is_empty());
    drop(h);
    drop(other);
    let _ = std::fs::remove_dir_all(root);
}
