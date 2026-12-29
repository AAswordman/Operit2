use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ChatMessage::ChatMessage;

fn sample(role: &'static str, at: i64) -> Event {
    Event {
        at,
        role,
        id: format!("sample-{at}"),
        message_at: at,
        text: match role {
            "user" => "我喜欢薄荷绿".into(),
            _ => "先核对输入数量，完成后逐项核验输出数量和类型。".into(),
        },
        tools: vec![],
        success: (role == "schedule").then_some(true),
        runs: Vec::new(),
        verified_steps: (role == "schedule").then_some(3),
    }
}

fn proposal(path: &str, events: &[Event], ids: &[usize]) -> Proposal {
    Proposal {
        path: path.into(),
        text: events[ids[0]].text.clone(),
        evidence: ids.to_vec(),
    }
}

#[test]
fn learning_scope_keeps_verified_project_candidates_without_a_personal_preference() {
    let m: MossExtensions::Modules = serde_json::from_value(json!({"learning":{
        "personal":{"mode":"off","since":0,"revision":1},
        "projects":{"mode":"on","since":0,"revision":1}
    }}))
    .unwrap();
    let policy = m.learning_session();
    let batch = vec![
        sample("user", DAY),
        sample("schedule", DAY + 2),
        sample("schedule", DAY + 10),
        sample("schedule", 2 * DAY),
    ];
    assert!(!allowed_event(policy, &batch[0]));
    assert!(batch[1..].iter().all(|e| allowed_event(policy, e)));
    let mut notes = vec![
        proposal("preferences/color", &batch, &[0]),
        proposal("skills/checks", &batch, &[1, 2, 3]),
        proposal("experiences/invalid", &batch, &[0]),
        proposal("preferences/forged", &batch, &[1]),
        proposal("skills/invalid", &batch, &[1, 7]),
    ];
    notes.retain(|n| allowed_note(policy, &batch, n));
    assert_eq!(notes.len(), 1);
    let path = "skills/checks";
    assert_eq!(notes[0].path, path);
    let mut data = Preferences::default();
    apply_notes(&mut data, &State::default(), &batch, notes, 3 * DAY, false).unwrap();
    let candidate = get(&data, path).unwrap().unwrap();
    assert!(!candidate.confirmed);
    assert!(ready(&candidate, 3 * DAY));
    assert!(get(&data, "preferences/color").unwrap().is_none());
}

#[test]
fn learning_scope_blocks_stale_runs_and_resumed_personal_writes() {
    crate::data::preferences::PreferenceSpaceMerge::installTestHostSecrets();
    let path = std::env::temp_dir().join(format!("operit-learning-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&path).unwrap();
    let s = NativeRuntimeStorageHost::new(path.join("runtime"), path.join("workspaces"));
    let m: MossExtensions::Modules = serde_json::from_value(json!({"learning":{
        "personal":{"mode":"on","since":8*DAY,"revision":2},
        "projects":{"mode":"on","since":4*DAY,"revision":2}
    }}))
    .unwrap();
    let policy = m.learning_session();
    let mut summary = sample("experience", 9 * DAY);
    summary
        .runs
        .push(sample("schedule", 3 * DAY).observation(true));
    assert!(!allowed_event(policy, &summary));
    assert!(!allowed_event(policy, &sample("user", 3 * DAY)));
    assert!(allowed_event(policy, &sample("user", 9 * DAY)));
    assert!(allowed_event(policy, &sample("assistant", 5 * DAY)));
    let user =
        ChatMessage::new_with_markdown_timestamp("user".into(), "我喜欢薄荷绿".into(), 3 * DAY);
    assert!(!policy.allows("preferences", user.timestamp));
    s.writeBytesAtomically(
        "runtime/moss/extensions.json",
        &serde_json::to_vec(&json!({
            "revision":"test","visual":"plain","bindings":{},"modules":m
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(!providers::learns_at(&s, 8 * DAY).unwrap());
    assert!(providers::learns_at(&s, 8 * DAY + 1).unwrap());
    std::fs::remove_dir_all(path).unwrap();
}
