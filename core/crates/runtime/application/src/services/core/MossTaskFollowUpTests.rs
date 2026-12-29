use super::*;
use operit_model::MessagePart::MessagePart;
use std::collections::BTreeMap;

fn receipt() -> ChatMessage {
    let mut message = ChatMessage::new_with_markdown("ai".into(), "文字中提到的不是执行目标。".into());
    message.pluginExtensions.insert("host.moss.turn".into(), json!({
        "id":"turn", "worker":"phone", "userTimestamp":10, "status":"completed"
    }));
    message.pluginExtensions.insert("host.moss.receipt".into(), json!({
        "worker":"desk", "id":"report", "dueAt":42, "status":"running",
        "title":"报告", "revision":"historical"
    }));
    message
}

#[test]
fn original_worker_is_independent_of_chat_owner_and_completion_stays_distinct() {
    let active = receipt();
    assert_eq!(preceding_target(&[active.clone()]), Some(json!({
        "activeReceipt":{"worker":"desk", "id":"report", "dueAt":42}
    })));
    let mut result = ChatMessage::new_with_markdown("ai".into(), "报告".into());
    result.pluginExtensions.insert("host.moss.schedule".into(), json!({
        "taskId":"report","worker":"desk","dueAt":42,"revision":"done","succeeded":true
    }));
    assert_eq!(preceding_target(&[active.clone(), result]), Some(json!({
        "id":"report","worker":"desk","dueAt":42,"revision":"done"
    })));
    let quoted = ChatMessage::new_with_markdown("ai".into(),
        active.pluginExtensions["host.moss.receipt"].to_string());
    assert!(preceding_target(&[active, quoted]).is_none());
}

#[test]
fn untrusted_inactive_or_conflicting_receipts_cannot_select_an_older_run() {
    let reject = |last| assert!(preceding_target(&[receipt(), last]).is_none());
    for (key, value) in [
        ("id",json!(" ")), ("dueAt",json!("42")), ("worker",json!(null)),
        ("status",json!("waiting_approval")), ("status",json!("completed")),
        ("status",json!("waiting_user")), ("status",json!("waiting_external")),
        ("externalAgent",json!("remote")), ("snapshot",json!(true)),
        ("group",json!({"key":"step"})), ("plan",json!(true)),
    ] {
        let mut last = receipt();
        last.pluginExtensions.get_mut("host.moss.receipt").unwrap()[key] = value;
        reject(last);
    }
    for key in ["host.moss.schedule", "host.moss.intervention"] {
        let mut last = receipt();
        last.pluginExtensions.insert(key.into(), json!({}));
        reject(last);
    }
    let mut last = receipt();
    last.sender = "user".into();
    reject(last);
    let mut last = receipt();
    last.selectedVariantIndex = 1;
    reject(last);
    let mut last = receipt();
    last.pluginExtensions.remove("host.moss.turn");
    reject(last);
}

#[test]
fn a_tool_receipt_must_match_one_actual_successful_operation() {
    let mut message = receipt();
    let call = MessagePart::toolCall("p".into(), 0, "c".into(), MOSS_SCHEDULE_TOOL_NAME.into(),
        BTreeMap::from([("command".into(), json!({"kind":"run_now","id":"report"}).to_string())]));
    let row = &message.pluginExtensions["host.moss.receipt"];
    let result = MessagePart::toolResult("r".into(), 1, Some("c".into()), MOSS_SCHEDULE_TOOL_NAME.into(),
        "success".into(), json!({"schedules":[row]}).to_string());
    message.parts.insert(0, call.clone());
    assert!(preceding_target(&[message.clone()]).is_none());
    message.parts.insert(1, result);
    assert!(preceding_target(&[message.clone()]).is_some());
    let mut orphan = message.clone();
    orphan.parts.remove(0);
    assert!(preceding_target(&[orphan]).is_none());
    let mut mismatch = message.clone();
    mismatch.pluginExtensions.get_mut("host.moss.receipt").unwrap()["dueAt"] = json!(43);
    assert!(preceding_target(&[mismatch]).is_none());
    message.parts.push(call);
    assert!(preceding_target(&[message]).is_none());
}

#[test]
fn bound_updates_require_the_native_revision_and_accepted_input() {
    let mut message = receipt();
    let mut row = message.pluginExtensions["host.moss.receipt"].clone();
    row["pendingInput"] = json!(true);
    message.parts = vec![
        MessagePart::toolCall("p".into(),0,"c".into(),MOSS_SCHEDULE_TOOL_NAME.into(),
            BTreeMap::from([("command".into(),json!({"kind":"append_current","text":"update"}).to_string())])),
        MessagePart::toolResult("r".into(),1,Some("c".into()),MOSS_SCHEDULE_TOOL_NAME.into(),
            "success".into(),json!({"schedules":[row]}).to_string()),
    ];
    assert!(preceding_target(&[message.clone()]).is_some());
    row["revision"] = json!("different");
    message.parts[1].content = json!({"schedules":[row]}).to_string();
    assert!(preceding_target(&[message.clone()]).is_none());
    row["revision"] = json!("historical");
    row["pendingInput"] = json!(false);
    message.parts[1].content = json!({"schedules":[row]}).to_string();
    assert!(preceding_target(&[message]).is_none());
}

#[test]
fn handoff_receipts_stay_bound_to_the_original_foreground_turn() {
    let mut message = receipt();
    message.timestamp = 17;
    message.pluginExtensions.get_mut("host.moss.turn").unwrap()["status"] = json!("background");
    assert!(preceding_target(&[message.clone()]).is_none());
    message.pluginExtensions.insert("host.moss.receipt".into(), json!({
        "id":"turn-17","worker":"phone","dueAt":10,"title":"对话续办","status":"running"
    }));
    for status in ["settling", "background"] {
        message.pluginExtensions.get_mut("host.moss.turn").unwrap()["status"] = json!(status);
        assert_eq!(preceding_target(&[message.clone()]), Some(json!({
            "activeReceipt":{"worker":"phone","id":"turn-17","dueAt":10}
        })));
    }
    message.pluginExtensions.get_mut("host.moss.turn").unwrap()["userTimestamp"] = json!(11);
    assert!(preceding_target(&[message]).is_none());
}
