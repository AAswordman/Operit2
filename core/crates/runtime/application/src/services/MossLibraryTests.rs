use super::*;

fn settings() -> Settings {
    let mut state = Settings::default();
    for id in ["books", "lab", "diary"] {
        state
            .libraries
            .set(id, format!("private-{id}"), "auto".into(), true)
            .unwrap();
    }
    state
        .libraries
        .set_group("paper", &["books".into(), "lab".into()])
        .unwrap();
    state
}

#[test]
fn moss_library_choices_are_explicit_atomic_and_bound_to_their_own_grants() {
    let mut data = settings();
    let books = stamp(&data, "library:books").unwrap().to_string();
    let lab = stamp(&data, "library:lab").unwrap().to_string();
    assert_ne!(books, lab);
    assert_eq!(spec("library:books").unwrap().method, "moss_recall");
    assert!(spec("group:paper").is_err());
    assert!(binding(&data, "group:paper").is_none());
    assert!(spec("library:books+diary").is_err());
    assert!(spec("library:").is_err());
    assert!(data
        .libraries
        .grants(&["books".into(), "books".into()])
        .is_err());
    assert!(data.libraries.grants(&["missing".into()]).is_err());
    let approved = &data.libraries.groups["paper"];
    assert_eq!(approved.grants.len(), 2);
    assert!(!approved.grants.contains_key("diary"));
    assert!(!data.libraries.hints().join("").contains("private-"));
    data.libraries
        .set("diary", "new-owner".into(), "auto".into(), true)
        .unwrap();
    assert!(data.libraries.approved(&data.libraries.groups["paper"]));
    data.libraries
        .set("lab", "moved".into(), "auto".into(), true)
        .unwrap();
    assert!(!data.libraries.approved(&data.libraries.groups["paper"]));
    assert!(!data.libraries.hints().join("").contains("group:paper"));
    assert!(unchanged(&data, "library:books", &books).is_ok());
    assert!(unchanged(&data, "library:lab", &lab).is_err());
    data.libraries
        .set("lab", "private-lab".into(), "auto".into(), true)
        .unwrap();
    assert!(unchanged(&data, "library:lab", &lab).is_err());
    data.libraries
        .set_group("paper", &["books".into(), "lab".into()])
        .unwrap();
    assert!(data.libraries.hints().join("").contains("group:paper"));
    data.libraries
        .set("lab", "".into(), "auto".into(), false)
        .unwrap();
    assert!(stamp(&data, "library:lab").is_err());
    assert!(data
        .libraries
        .set("backup", "private-books".into(), "auto".into(), true)
        .is_ok());
    assert!(data
        .libraries
        .grants(&["books".into(), "backup".into()])
        .is_err());
}

fn hit(node: &str, text: &str) -> Result<Value, &'static str> {
    Ok(json!({"nodeId":node,"revision":"1".repeat(64),"text":text}))
}

#[test]
fn moss_library_receipts_deduplicate_replicas_preserve_empty_and_discard_revoked_payloads() {
    let replies = BTreeMap::from([
        ("books".into(), hit("w", "纸桥 A 承重三枚")),
        ("books_copy".into(), hit("l", "纸桥 A 承重三枚")),
        ("lab".into(), hit("l", "纸桥 B 承重六枚")),
        (
            "other".into(),
            hit("p", r#"{"matches":[],"truncated":false}"#),
        ),
    ]);
    let report = results::collect(replies.clone(), |_, _| true);
    assert_eq!(report["complete"], true);
    assert_eq!(report["coverage"][3]["status"], "empty");
    assert_eq!(report["results"].as_array().unwrap().len(), 2);
    assert_eq!(
        report["results"][0]["libraries"],
        json!(["books", "books_copy"])
    );
    let revoked = results::collect(replies, |id, _| id != "lab");
    assert_eq!(revoked["complete"], false);
    assert_eq!(revoked["coverage"][2]["status"], "grant_changed");
    assert!(!revoked.to_string().contains("六枚"));
    let partial = results::collect(
        BTreeMap::from([
            ("books".into(), hit("w", "A")),
            ("lab".into(), Err("offline")),
            (
                "restricted".into(),
                hit("p", r#"{"matches":[],"truncated":true}"#),
            ),
        ]),
        |_, _| true,
    );
    assert_eq!(partial["complete"], false);
    assert_eq!(partial["coverage"][1]["status"], "offline");
    assert_eq!(partial["coverage"][2]["status"], "truncated");
}
