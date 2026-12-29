use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
    storage: Storage,
}

impl Fixture {
    fn new() -> Self {
        crate::data::preferences::PreferenceSpaceMerge::installTestHostSecrets();
        let root = std::env::temp_dir().join(format!("operit-growth-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        Self { root, storage }
    }

    fn record(&self, path: &str, text: &str, shared: bool, confirmed: bool) -> u64 {
        edit(self.storage.clone(), if confirmed { "user" } else { "learned" }, None, |data, _| {
            let prior = get(data, path)?;
            let entry = Entry {
                path: path.into(), text: text.into(), shared, confirmed,
                updated_at: 100, version: 0, expires_at: None,
                source: if confirmed { Origin::User } else { Origin::Learned },
                evidence: vec![12], supporting: vec![], history: vec![],
                observations: vec![], feedback: None,
            };
            save(data, entry, prior.as_ref())
        }).unwrap()
    }

    fn read(&self, path: &str) -> Option<Entry> {
        get(&store(self.storage.clone()).data().unwrap(), path).unwrap()
    }

    fn change(&self, editor: bool, command: Value) -> Result<Value, String> {
        let change: Command = serde_json::from_value(command).map_err(|err| err.to_string())?;
        edit(self.storage.clone(), if editor { "user" } else { "moss" }, None, |data, state| {
            edits::apply(data, state, change, editor, 90, 300)
        })
    }

    fn head(&self) -> String {
        Repo(self.storage.as_ref()).head().unwrap().unwrap()
    }

    fn repo_path(&self) -> PathBuf { self.root.join("runtime/moss/growth.git") }

    // Growth fixtures own a note store only. Exercise the note provider
    // independently of the conversation-backed episode provider.
    fn notes(&self, moss: bool, task: bool, query: &str) -> String {
        let data = store(self.storage.clone()).data().unwrap();
        render(&data, moss, task, query, currentTimeMillis()).unwrap()
    }

    fn replicate_to(&self, peer: &Self) {
        use operit_store::PreferenceMerge::applyIndependentOperations;
        use operit_store::SyncOperationStore::SyncOperationStore;
        let journal = SyncOperationStore::new(self.storage.clone(), operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
        let operations = journal.preferenceHistory().unwrap();
        assert!(!operations.is_empty());
        let schema = crate::data::preferences::PreferenceSpaceMerge::schema();
        let applied = applyIndependentOperations(peer.storage.clone(), &schema, &[], &operations, |_, _| true);
        for outcome in applied { outcome.result.unwrap(); }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(self.root.parent().unwrap(), std::env::temp_dir());
        assert!(self.root.file_name().unwrap().to_string_lossy().starts_with("operit-growth-"));
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn onboarding_keeps_the_greeting_out_of_prompts_and_the_name_out_of_regular_chats() {
    let f = Fixture::new();
    f.change(true, json!({
        "kind":"setup", "assistantName":"River", "greeting":"Only on screen {助手名}",
        "versions":{"relationship/assistant_name":0, "relationship/greeting":0},
        "settings":{"revision":0,"learning":false,"sharing":true}
    })).unwrap();
    let status = command(f.storage.clone(), None, true, true, json!({"kind":"setup_status"})).unwrap();
    assert_eq!(status["done"], true);
    assert_eq!(status["settings"]["learning"], false);
    assert_eq!(status["settings"]["sharing"], true);
    assert_eq!(status["fields"][GREETING]["text"], "Only on screen {助手名}");
    assert_eq!(status["fields"][ASSISTANT_NAME]["active"], true);
    assert!(command(f.storage.clone(), None, true, false, json!({"kind":"read","path":GREETING})).is_err());
    let list = command(f.storage.clone(), None, true, false, json!({"kind":"list"})).unwrap();
    assert!(!list.to_string().contains("Only on screen"));
    let prompt = f.notes(true, false, "hello");
    assert!(prompt.contains("River"));
    assert!(!prompt.contains(GREETING) && !prompt.contains("Only on screen"));
    assert!(!f.notes(true, true, "Only on screen").contains(GREETING));
    assert!(!f.notes(false, false, "River").contains("River"));
    assert!(!f.read(ASSISTANT_NAME).unwrap().shared);
    let version = f.read(GREETING).unwrap().version;
    assert!(f.change(false, json!({"kind":"forget","path":GREETING,"version":version})).is_err());
    assert!(f.change(false, json!({"kind":"save","path":GREETING,"version":version,"text":"new"})).is_err());
}

#[test]
fn setup_conflicts_reject_the_entire_profile_and_learning_edit() {
    let f = Fixture::new();
    let version = f.record("human/name", "Rae", false, true);
    let before = state(&store(f.storage.clone()).data().unwrap()).unwrap();
    let change = |revision, token| json!({
        "kind":"setup", "assistantName":"Cloud", "name":"Ray", "persona":"Be brief",
        "versions":{"relationship/assistant_name":0,"human/name":token,"persona":0},
        "settings":{"revision":revision,"learning":false,"sharing":false}
    });
    assert!(f.change(true, change(0, version)).is_err());
    assert!(f.change(true, change(before.revision, 0)).is_err());
    assert_eq!(f.read("human/name").unwrap().text, "Rae");
    assert!(f.read("persona").is_none() && f.read(ASSISTANT_NAME).is_none());
    assert!(before == state(&store(f.storage.clone()).data().unwrap()).unwrap());
    assert!(validate(ASSISTANT_NAME, &"字".repeat(21)).is_err());
    assert!(validate(ASSISTANT_NAME, "two\nlines").is_err());
    assert!(validate(GREETING, &"字".repeat(161)).is_err());
    f.change(true, json!({"kind":"setup","versions":{}})).unwrap();
    assert_eq!(f.read("human/name").unwrap().version, version);
}

#[test]
fn explicit_preferences_apply_before_the_prompt_without_creating_git_revisions() {
    let fixture = Fixture::new();
    let now = currentTimeMillis();
    let edit = |text: &str, at| super::super::direct_preference(fixture.storage.clone(), text, at).unwrap();
    edit("以后叫我小陈。", now);
    edit("以后叫我小林。", now + 1);
    edit("以后叫我小陈。", now);
    edit("比如以后叫我阿明", now + 2);
    edit("以后回复简洁一点。", now + 3);
    edit("这次回复详细一点。", now + 4);
    let name = fixture.read("human/name").unwrap();
    assert_eq!(name.text, "小林");
    assert!(name.confirmed && !name.shared);
    let style = fixture.read("preferences/chat_style").unwrap();
    assert_eq!(style.text, "以后回复简洁一点。");
    assert!(style.confirmed);
    assert!(!fixture.repo_path().exists());
}

#[test]
fn explicit_scopes_stay_separate_and_a_late_submission_cannot_recreate_a_forgotten_note() {
    let f = Fixture::new();
    let now = currentTimeMillis();
    let submit = |text: &str, at| direct_preference(f.storage.clone(), text, at);
    submit("以后长内容先提炼要点。", now).unwrap();
    submit("以后调查优先网页或文档。", now + 1).unwrap();
    submit("以后不要无端哈哈附和。", now + 2).unwrap();
    submit("以后用中文回复。", now + 3).unwrap();
    submit("这次调研只给我一段话", now + 4).unwrap();
    submit("以后调查优先报告吗？", now + 5).unwrap();
    for path in ["preferences/long_content", "preferences/tone", "preferences/language"] {
        assert!(f.read(path).is_some(), "{path}");
    }
    let path = "preferences/research_delivery";
    let note = f.read(path).unwrap();
    assert_eq!(note.text, "以后调查优先网页或文档。");
    let prompt = f.notes(true, false, "调查一个问题");
    assert!(prompt.contains(&note.text) && prompt.contains("\"saved\":true"));
    write(f.storage.clone(), |data, state| { forget(data, state, &note); Ok(()) }).unwrap();
    assert!(submit(&note.text, now + 1).is_err());
    assert!(f.read(path).is_none());
}

#[test]
fn draft_is_private_to_the_editor_until_exact_confirmation_and_can_be_dismissed() {
    let f = Fixture::new();
    let version = f.record("persona", "Stay curious.", false, true);
    let tip = f.head();
    let propose = || f.change(false, json!({
        "kind":"save", "path":"persona", "version":version, "text":"Stay curious. Ask why."
    })).unwrap();
    let first = propose();
    assert_eq!(first["saved"], false);
    assert_eq!(first["pendingConfirmation"], true);
    let revision = || state(&store(f.storage.clone()).data().unwrap()).unwrap().revision;
    let saved = revision();
    assert_eq!(propose()["draftVersion"], first["draftVersion"]);
    assert_eq!(revision(), saved);
    assert_eq!(f.head(), tip);
    assert!(!f.notes(true, false, "").contains("Ask why"));
    assert_eq!(preview(&f.storage, &tip, "persona").unwrap()["locked"], true);
    assert!(restore(f.storage.clone(), &tip, "persona", true, version, 301, true).is_err());
    f.change(true, json!({"kind":"setup", "versions":{}})).unwrap();
    assert!(preview(&f.storage, &tip, "persona").unwrap()["locked"] == true);
    f.change(true, json!({"kind":"setup", "draftVersion":first["draftVersion"], "versions":{}})).unwrap();
    assert_eq!(f.read("persona").unwrap().version, version);
    let next = propose();
    let approve = |token: &Value, expected: u64| json!({
        "kind":"setup", "draftVersion":token, "versions":{"persona":expected},
        "persona":"Stay curious. Ask for evidence."
    });
    assert!(f.change(true, approve(&first["draftVersion"], version)).is_err());
    assert!(f.change(false, approve(&next["draftVersion"], version)).is_err());
    assert!(f.change(true, approve(&next["draftVersion"], 0)).is_err());
    assert!(f.change(true, json!({
        "kind":"setup", "draftVersion":next["draftVersion"],
        "versions":{"persona":version}, "persona":" "
    })).is_err());
    assert_eq!(f.read("persona").unwrap().version, version);
    f.change(true, approve(&next["draftVersion"], version)).unwrap();
    assert_eq!(f.read("persona").unwrap().text, "Stay curious. Ask for evidence.");
    assert_eq!(preview(&f.storage, &f.head(), "persona").unwrap()["origin"], "approved");
}

#[test]
fn concurrent_space_edits_require_comparison_and_deletion_survives_late_writes() {
    let a = Fixture::new();
    let b = Fixture::new();
    let c = Fixture::new();
    a.record("persona", "original", false, true);
    a.replicate_to(&b);
    let first = a.record("persona", "left", false, true);
    let second = b.record("persona", "right", false, true);
    a.replicate_to(&b);
    b.replicate_to(&a);
    for node in [&a, &b] {
        let tip = node.head();
        let data = store(node.storage.clone()).data().unwrap();
        let entry = get(&data, "persona").unwrap().unwrap();
        let others = edits::alternatives(&data, &entry);
        assert_eq!(others.len(), 1);
        let other = others[0]["version"].as_u64().unwrap();
        assert_eq!(BTreeSet::from([entry.version, other]), BTreeSet::from([first, second]));
        assert!(edits::check(&data, "persona", true, None).is_err());
        assert!(edits::check(&data, "persona", true, Some(&[entry.version])).is_err());
        assert!(edits::check(&data, "persona", false, Some(&[other])).is_err());
        assert!(edits::check(&data, "persona", true, Some(&[other])).is_ok());
        let payload = render(&data, true, false, "", 500).unwrap();
        assert!(!payload.contains("\"text\":\"left\"") && !payload.contains("\"text\":\"right\""));
        assert_eq!(preview(&node.storage, &tip, "persona").unwrap()["conflict"], true);
        assert_eq!(node.head(), tip, "conflicts must not become Git deletions");
        assert!(restore(node.storage.clone(), &tip, "persona", true, entry.version, 100, true).is_err());
    }
    let current = a.read("persona").unwrap().version;
    let sibling = if current == first { second } else { first };
    let resolve = |other: u64| json!({
        "kind":"save", "path":"persona", "version":current, "text":"merged",
        "resolveVersions":[other], "shared":false
    });
    assert!(a.change(true, resolve(current)).is_err());
    let resolved = a.change(true, resolve(sibling)).unwrap()["version"].as_u64().unwrap();
    a.replicate_to(&b);
    a.replicate_to(&c);
    for node in [&a, &b, &c] {
        let entry = node.read("persona").unwrap();
        assert_eq!(entry.version, resolved);
        for text in ["left", "right"] {
            assert!(entry.history.iter().any(|prior| prior.text == text));
        }
        assert!(edits::conflicts(&store(node.storage.clone()).data().unwrap()).is_empty());
    }
    let merged = a.head();
    assert_eq!(preview(&a.storage, &merged, "persona").unwrap()["before"], "left");
    let reverted = restore(a.storage.clone(), &merged, "persona", true, resolved, 100, true).unwrap();
    a.replicate_to(&b);
    a.replicate_to(&c);
    for node in [&a, &b, &c] {
        let item = node.read("persona").unwrap();
        assert_eq!(item.text, "left");
        assert_eq!(item.version, reverted["version"].as_u64().unwrap());
    }
    b.record("persona", "late edit", false, true);
    a.change(true, json!({"kind":"forget", "path":"persona", "version":reverted["version"]})).unwrap();
    assert!(a.read("persona").is_none());
    b.replicate_to(&a);
    a.replicate_to(&b);
    a.replicate_to(&c);
    for node in [&a, &b, &c] {
        assert!(node.read("persona").is_none());
        assert!(!node.notes(true, false, "").contains("late edit"));
    }
}

#[test]
fn an_absent_preview_cannot_undo_a_later_deletion_on_another_node() {
    let a = Fixture::new();
    let b = Fixture::new();
    let first = a.record("persona", "Curious", false, true);
    let other = a.record("skills/report", "Check totals", true, true);
    a.change(true, json!({"kind":"forget","path":"persona","version":first})).unwrap();
    let old_id = a.head();
    let old = preview(&a.storage, &old_id, "persona").unwrap()["version"].as_u64().unwrap();
    a.replicate_to(&b);
    let next = b.change(true, json!({
        "kind":"save","path":"persona","version":0,"text":"More precise"
    })).unwrap();
    b.change(true, json!({"kind":"forget","path":"persona","version":next["version"]})).unwrap();
    b.replicate_to(&a);
    let fresh = preview(&a.storage, &old_id, "persona").unwrap()["version"].as_u64().unwrap();
    assert_ne!(fresh, old);
    assert!(restore(a.storage.clone(), &old_id, "persona", true, old, 0, true).is_err());
    assert!(restore(a.storage.clone(), &old_id, "persona", true, fresh, 0, false).is_err());
    assert!(a.read("persona").is_none());
    restore(a.storage.clone(), &old_id, "persona", true, fresh, 0, true).unwrap();
    assert_eq!(a.read("persona").unwrap().text, "Curious");
    assert_eq!(a.read("skills/report").unwrap().version, other);
}

#[test]
fn private_skills_and_personal_details_stay_out_of_git_on_both_replicas() {
    let a = Fixture::new();
    let b = Fixture::new();
    let private = a.change(false, json!({
        "kind":"save", "path":"skills/sketch", "text":"Private workflow", "version":0
    })).unwrap();
    assert_eq!(private["shared"], false);
    assert!(a.change(false, json!({
        "kind":"save", "path":"skills/sketch", "text":"Private workflow",
        "version":private["version"], "shared":true
    })).is_err());
    a.record("persona", "Contact me at alex@example.org", false, true);
    a.record("skills/contacts", "手机号：13800000000", true, true);
    a.record("skills/13800000000", "Private contact list", true, true);
    a.replicate_to(&b);
    for node in [&a, &b] {
        assert!(node.read("persona").is_some());
        assert!(!node.read("skills/sketch").unwrap().shared);
        assert_eq!(list(&node.storage, None, None, 0).unwrap()["records"], json!([]));
        assert!(!node.repo_path().exists());
    }
    a.record("persona", "Prefer short answers", false, true);
    let revision = preview(&a.storage, &a.head(), "persona").unwrap();
    assert!(revision["before"].is_null());
    assert!(!revision.to_string().contains("alex@example.org"));
    let blob = git::blob_id("Contact me at alex@example.org");
    assert!(!a.repo_path().join("objects").join(&blob[..2]).join(&blob[2..]).exists());
}

#[test]
fn explicit_negative_feedback_stops_using_the_rated_version_only() {
    let f = Fixture::new();
    let version = f.record("skills/weekly", "Verify totals", true, true);
    let other = f.record("skills/daily", "Compare first", true, true);
    let rate = |helpful: bool| json!({
        "kind":"feedback", "path":"skills/weekly", "version":version, "helpful":helpful
    });
    assert!(f.change(false, rate(false)).is_err());
    assert_eq!(f.change(true, rate(false)).unwrap()["active"], false);
    assert!(f.change(true, rate(true)).is_err());
    let item = f.read("skills/weekly").unwrap();
    assert!(!item.confirmed);
    assert_eq!(item.feedback.unwrap().version, version);
    assert_eq!(f.read("skills/daily").unwrap().version, other);
    assert!(!f.notes(true, false, "weekly").contains("Verify totals"));
}

#[test]
fn moss_git_history_enforces_its_content_boundary() {
    let f = Fixture::new();
    for (path, shared, confirmed) in [
        ("human/name", false, true), ("preferences/style", true, true),
        ("skills/local", false, true), ("skills/pending", true, false),
        ("experiences/past", true, true), ("relationship", false, true),
    ] {
        f.record(path, "private draft", shared, confirmed);
    }
    assert!(list(&f.storage, None, None, 0).unwrap()["records"].as_array().unwrap().is_empty());
    assert!(!f.repo_path().exists());
    f.record("persona", "Be concise.", false, true);
    f.record("skills/pending", "Publish only this version", true, true);
    let tip = f.head();
    f.record("skills/pending", "Publish only this version", true, true);
    assert_eq!(tip, f.head());
    let repo = Repo(f.storage.as_ref());
    let files = repo.files(&repo.commit(&tip).unwrap()).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files["persona"], git::blob_id("Be concise."));
    assert_eq!(files["skills/pending"], git::blob_id("Publish only this version"));
    let private = git::blob_id("private draft");
    assert!(!f.repo_path().join("objects").join(&private[..2]).join(&private[2..]).exists());
    assert!(preview(&f.storage, &tip, "human/name").is_err());
    assert!(preview(&f.storage, &tip, "persona").is_err());
    assert!(preview(&f.storage, "../../HEAD", "persona").is_err());
    assert!(list(&f.storage, Some("skills/../persona"), None, 0).is_err());
    for kind in ["growth", "revision", "restore"] {
        let mut request = json!({"kind":kind});
        if kind != "growth" {
            request["path"] = json!("skills/pending");
            request["id"] = json!(tip);
        }
        if kind == "restore" {
            request["before"] = json!(false);
            request["version"] = json!(0);
        }
        assert!(command(f.storage.clone(), None, false, false, request).is_err());
    }
}

#[test]
fn moss_git_restore_is_path_scoped_version_checked_and_reversible() {
    let f = Fixture::new();
    f.record("persona", "Original", false, true);
    let persona = f.head();
    let updated = f.record("persona", "Updated", false, true);
    let edit_id = f.head();
    let other = f.record("skills/工作/周报", "Compare the two weeks", true, true);
    let rows = list(&f.storage, None, Some("persona"), 0).unwrap();
    assert_eq!(rows["records"].as_array().unwrap().len(), 2);
    assert_eq!(rows["records"][0]["id"], edit_id);
    let detail = preview(&f.storage, &edit_id, "persona").unwrap();
    assert_eq!(detail["before"], "Original");
    assert_eq!(detail["after"], "Updated");
    assert_eq!(detail["version"], updated);
    let result = restore(f.storage.clone(), &edit_id, "persona", true, updated, 70, true).unwrap();
    assert_eq!(f.read("persona").unwrap().text, "Original");
    assert_eq!(f.read("skills/工作/周报").unwrap().version, other);
    let restored = f.head();
    assert_eq!(preview(&f.storage, &restored, "persona").unwrap()["restoredFrom"], edit_id);
    assert!(restore(f.storage.clone(), &edit_id, "persona", false, updated, 71, true).is_err());
    assert_eq!(f.head(), restored);
    let version = result["version"].as_u64().unwrap();
    restore(f.storage.clone(), &persona, "persona", true, version, 72, true).unwrap();
    assert!(f.read("persona").is_none());
    let removal = f.head();
    let removed = preview(&f.storage, &removal, "persona").unwrap()["version"].as_u64().unwrap();
    restore(f.storage.clone(), &removal, "persona", true, removed, 73, true).unwrap();
    assert_ne!(f.head(), removal);
    assert_eq!(preview(&f.storage, &f.head(), "persona").unwrap()["restoredFrom"], removal);
    assert_eq!(f.read("persona").unwrap().text, "Original");
    assert_eq!(f.read("skills/工作/周报").unwrap().version, other);
    let rows = list(&f.storage, Some("persona"), None, 0).unwrap();
    assert_eq!(rows["records"].as_array().unwrap().len(), 5);
}

#[test]
fn moss_git_private_skill_blocks_reactivation_and_hides_current_content() {
    let f = Fixture::new();
    f.record("skills/demo", "Shared", true, true);
    let shared_id = f.head();
    let private = f.record("skills/demo", "Hidden", false, true);
    let detail = preview(&f.storage, &shared_id, "skills/demo").unwrap();
    assert_eq!(detail["locked"], true);
    assert!(!detail.to_string().contains("Hidden"));
    assert!(restore(f.storage.clone(), &shared_id, "skills/demo", false, private, 0, true).is_err());
    assert_eq!(f.read("skills/demo").unwrap().text, "Hidden");
    assert_eq!(preview(&f.storage, &f.head(), "skills/demo").unwrap()["action"], "remove");
}

#[test]
fn moss_git_reconciles_existing_replica_and_rejects_corrupt_objects() {
    let f = Fixture::new();
    write(f.storage.clone(), |data, _| {
        data.set(&key("persona"), json!({
            "path":"persona", "text":"Synced text", "version":3, "shared":false,
            "updatedAt":100, "source":"user","confirmed":true, "evidence":[], "history":[]
        }));
        Ok(())
    }).unwrap();
    let mut seen = None;
    observe(&f.storage, &mut seen).unwrap();
    let tip = f.head();
    let detail = preview(&f.storage, &tip, "persona").unwrap();
    assert_eq!(detail["source"], "replica");
    assert_eq!(detail["origin"], "user");
    assert_eq!(detail["memoryVersion"], 3);
    assert_eq!(detail["authoredAt"], 100);
    // An independent Space entry can change while the merged state revision
    // is unchanged. The observer must still capture that exact payload.
    store(f.storage.clone()).edit(|data| {
        let mut replica = data.get(&key("persona")).unwrap().clone();
        replica["version"] = json!(4);
        replica["text"] = json!("Another device");
        data.set(&key("persona"), replica);
    }).unwrap();
    observe(&f.storage, &mut seen).unwrap();
    let next = f.head();
    assert_ne!(tip, next);
    assert_eq!(preview(&f.storage, &next, "persona").unwrap()["memoryVersion"], 4);
    let blob = git::blob_id("Synced text");
    let file = format!("runtime/moss/growth.git/objects/{}/{}", &blob[..2], &blob[2..]);
    f.storage.writeBytesAtomically(&file, b"corrupted").unwrap();
    assert!(restore(f.storage.clone(), &tip, "persona", false, 4, 10, true).is_err());
    assert_eq!(f.read("persona").unwrap().text, "Another device");
    assert_eq!(f.head(), next);
}

#[test]
#[ignore = "Requires a desktop Git installation with SHA-256 repository support"]
fn moss_git_interoperates_with_standard_git() {
    let f = Fixture::new();
    f.record("persona", "Hello", false, true);
    f.record("skills/docs/write", "Use Markdown", true, true);
    f.record("persona", "你好", false, true);
    let git = |args: &[&str]| {
        let result = std::process::Command::new("git")
            .arg("--git-dir").arg(f.repo_path()).args(args).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        String::from_utf8(result.stdout).unwrap()
    };
    git(&["fsck", "--strict", "--full"]);
    assert_eq!(git(&["show", "HEAD:identity/persona.md"]), "你好");
    assert_eq!(git(&["show", "HEAD^:identity/persona.md"]), "Hello");
    assert_eq!(git(&["show", "HEAD:skills/docs/write/SKILL.md"]), "Use Markdown");
    assert_eq!(git(&["rev-list", "--count", "HEAD"]).trim(), "3");
}
