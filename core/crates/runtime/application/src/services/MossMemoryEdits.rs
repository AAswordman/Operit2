//! Manual changes use the same Space preference transaction as the active
//! entry. An editor consumes only the heads it has actually compared. Concurrent
//! saves therefore remain distinguishable even after Space orders entry/path.
use super::*;

const HEAD: &str = "head/";
const DRAFT: &str = "proposal/persona";
pub(super) const CONFLICT: &str = "Multiple edits to this memory. Compare them in Memory before saving.";

fn heads<'a>(data: &'a Preferences, path: &'a str) -> impl Iterator<Item = (&'a str, &'a Value)> {
    data.iterEntries().filter(move |(key, value)| key.starts_with(HEAD) && value["path"] == path)
}

pub(super) fn clear(data: &mut Preferences, path: &str) {
    let keys = heads(data, path).map(|(name, _)| stringPreferencesKey(name)).collect::<Vec<_>>();
    for key in keys { data.remove(&key); }
    if path == "persona" { data.remove(&stringPreferencesKey(DRAFT)); }
}

pub(super) fn publish(data: &mut Preferences, entry: &Entry) {
    // One compact head per unsuperseded edit. Never copy history, evidence
    // or draft contents into the editor comparison or the local Git repo.
    clear(data, &entry.path);
    data.set(&stringPreferencesKey(&format!("{HEAD}{}", entry.version)), json!({
        "path": entry.path, "version": entry.version, "source": entry.source,
        "text": entry.text, "updatedAt": entry.updated_at, "shared": entry.shared,
        "expiresAt": entry.expires_at, "confirmed": entry.confirmed,
    }));
}

pub(super) fn conflicts(data: &Preferences) -> BTreeSet<&str> {
    let mut conflicts = BTreeSet::new();
    for (name, value) in data.iterEntries() {
        if !name.starts_with(HEAD) { continue; }
        let Some(path) = value["path"].as_str() else { continue; };
        if is_forgotten(data, path) { continue; }
        if let Some(active) = data.get(&key(path)) {
            if value["version"] != active["version"] && ["text", "shared", "expiresAt", "confirmed"]
                .iter().any(|&field| value[field] != active[field])
            {
                conflicts.insert(path);
            }
        }
    }
    conflicts
}

pub(super) fn alternatives(data: &Preferences, item: &Entry) -> Vec<Value> {
    let mut other = heads(data, &item.path).filter(|(_, head)| {
        head["version"] != item.version && (head["text"] != item.text
            || head["shared"] != item.shared || head["confirmed"] != item.confirmed
            || head["expiresAt"].as_i64() != item.expires_at)
    })
        .map(|(_, head)| head.clone()).collect::<Vec<_>>();
    other.sort_by_key(|head| head["version"].as_u64());
    other
}

pub(super) fn check(
    data: &Preferences, path: &str, editor: bool, compared: Option<&[u64]>,
) -> Result<(), String> {
    if !editor && matches!(path, ASSISTANT_NAME | GREETING) {
        return Err("Edit the assistant name and greeting in Working together.".into());
    }
    let versions = if let Some(entry) = get(data, path)? {
        alternatives(data, &entry).iter().filter_map(|head| head["version"].as_u64()).collect::<Vec<_>>()
    } else {
        vec![]
    };
    if (!editor && compared.is_some()) || compared.unwrap_or_default() != versions.as_slice() {
        return Err(CONFLICT.into());
    }
    Ok(())
}

pub(super) fn draft(data: &Preferences) -> Option<&Value> {
    if is_forgotten(data, "persona") { return None; }
    data.get(&stringPreferencesKey(DRAFT))
}

pub(super) fn propose(
    data: &mut Preferences, version: u64, text: &str, now: i64,
) -> Result<Value, String> {
    validate("persona", text)?;
    if is_forgotten(data, "persona") {
        return Err("Persona was forgotten. Only the user can recreate it in Working together.".into());
    }
    check(data, "persona", false, None)?;
    let prior = get(data, "persona")?;
    if prior.as_ref().map_or(0, |item| item.version) != version {
        return Err("Persona changed. Compare the latest version before proposing an edit.".into());
    }
    if prior.as_ref().is_some_and(|item| item.text == text) {
        return Ok(json!({"saved":"persona", "version":version, "shared":false, "unchanged":true}));
    }
    let token = match draft(data) {
        Some(old) if old["text"] == text && old["baseVersion"] == version => old["version"].clone(),
        Some(_) => return Err("A persona edit is already waiting for review in Working together.".into()),
        None => {
            let token = new_version();
            data.set(&stringPreferencesKey(DRAFT), json!({
                "text":text, "version":token, "baseVersion":version, "updatedAt":now, "source":"moss",
            }));
            json!(token)
        }
    };
    Ok(json!({"saved":false, "pendingConfirmation":true, "path":"persona", "shared":false,
        "draftVersion":token, "baseVersion":version, "reviewIn":"Moss > Working together",
        "message":"Draft only. Ask the user to compare and confirm it in Working together. It is not active."}))
}

pub(super) fn review_draft(
    data: &mut Preferences, token: Option<u64>, editing_persona: bool,
) -> Result<(), String> {
    let current = draft(data);
    if token.is_some() {
        if current.and_then(|value| value["version"].as_u64()) != token {
            return Err("The proposed persona changed. Reopen Working together to compare.".into());
        }
        data.remove(&stringPreferencesKey(DRAFT));
    } else if editing_persona && current.is_some() {
        return Err("Review or dismiss the pending persona in Working together first.".into());
    }
    Ok(())
}

pub(super) fn feedback(
    data: &mut Preferences, path: &str, version: u64, helpful: bool, now: i64,
) -> Result<Value, String> {
    check(data, path, true, None)?;
    let old = get(data, path)?.ok_or("This memory was removed.")?;
    if !matches!(root(path), "skills" | "experiences") || !old.visible(true, now) || old.version != version {
        return Err("Only a current, confirmed skill or lesson can receive feedback. Refresh Memory.".into());
    }
    let mut updated = old.clone();
    updated.feedback = Some(Feedback { version, at: now, helpful });
    updated.confirmed = helpful;
    if updated.source == Origin::Learned { updated.source = Origin::Approved; }
    updated.updated_at = now;
    let next = save(data, updated, Some(&old))?;
    Ok(json!({"version": next, "helpful": helpful, "active":helpful}))
}

fn set_preferences(meta: &mut State, settings: SetupSettings, boundary: i64) -> Result<(), String> {
    if settings.revision != meta.revision {
        return Err("Memory settings changed. Refresh and try again.".into());
    }
    if settings.learning != meta.learning {
        meta.cursor = meta.cursor.max(boundary);
        meta.review_from = Some(meta.cursor);
        meta.awaiting.clear();
        meta.review_requested = false;
        meta.review_error = None;
        meta.retry_at = 0;
    }
    meta.learning = settings.learning;
    meta.sharing = settings.sharing;
    Ok(())
}

/// The editor and chat tool share version checks inside the preference transaction.
pub(super) fn apply(
    data: &mut Preferences, meta: &mut State, change: Command, editor: bool, boundary: i64, now: i64,
) -> Result<Value, String> {
    match change {
        Command::Setup {
            persona, draft_version, name, collaboration, versions, assistant_name, greeting, settings, ..
        } if editor => {
            if let Some(settings) = settings {
                set_preferences(meta, settings, boundary)?;
            }
            if draft_version.is_some() && persona.as_deref().is_some_and(|text| text.trim().is_empty()) {
                return Err("A blank proposal cannot delete the current persona. Dismiss the proposal instead.".into());
            }
            review_draft(data, draft_version, persona.is_some())?;
            for (path, value) in [("persona", persona), ("human/name", name),
                (ASSISTANT_NAME, assistant_name), (GREETING, greeting),
                ("preferences/collaboration", collaboration)] {
                let Some(value) = value else { continue };
                check(data, path, editor, None)?;
                let prior = get(data, path)?;
                if versions.get(path).copied() != Some(prior.as_ref().map_or(0, |item| item.version)) {
                    return Err("其他设备更新了设置，请重新打开后再保存。".into());
                }
                let text = value.trim();
                if text.is_empty() {
                    if let Some(item) = prior { forget(data, meta, &item); }
                    continue;
                }
                validate(path, text)?;
                if prompt_directive(text) {
                    return Err("Remove prompt overrides and tool calls from your profile.".into());
                }
                meta.forgotten.remove(&fingerprint(path));
                meta.forgotten.remove(&fingerprint(text));
                let item = Entry {
                    path: path.into(), text: text.into(), shared: false, confirmed: true,
                    source: if path == "persona" && draft_version.is_some() {
                        Origin::Approved
                    } else { Origin::User },
                    updated_at: now, version: 0, expires_at: None,
                    evidence: vec![], supporting: vec![], history: vec![],
                    observations: vec![], feedback: None,
                };
                save(data, item, prior.as_ref())?;
            }
            meta.setup_done = true;
            Ok(json!({"done":true}))
        }
        Command::Save {
            path,
            text,
            version,
            shared,
            expires_at,
            resolve_versions,
        } => {
            let text = text.trim().to_string();
            validate(&path, &text)?;
            if !editor && prompt_directive(&text) {
                return Err("Memory cannot contain a prompt override or tool invocation.".into());
            }
            if path == "persona" && !editor {
                if expires_at.is_some() || resolve_versions.is_some() {
                    return Err("Persona proposals have no expiry or conflict resolution.".into());
                }
                return propose(data, version, &text, now);
            }
            if !editor && (is_forgotten(data, &path) || meta.forgotten.contains(&fingerprint(&text))) {
                return Err("This memory was forgotten. Ask the user to recreate it in Memory.".into());
            }
            check(data, &path, editor, resolve_versions.as_deref())?;
            if path == "persona" { review_draft(data, None, true)?; }
            let prior = get(data, &path)?;
            let shared = shared
                .unwrap_or_else(|| prior.as_ref().map_or_else(|| default_shared(&path), |old| old.shared));
            if !editor && shared && (root(&path) == "skills" || prior.as_ref().is_some_and(|old| !old.shared)) {
                return Err("Only the user can publish this note or skill from Memory.".into());
            }
            if shared && !shareable(&path) {
                return Err(
                    "Only preferences, experiences, skills and routes can be used in ordinary chats."
                        .into(),
                );
            }
            if expires_at.is_some_and(|end| end <= now || end > 8_640_000_000_000_000) {
                return Err("Choose a future expiry time.".into());
            }
            if path.starts_with("routes/observed/") {
                return Err("Automatic measurements can be removed but not edited.".into());
            }
            if !editor && prior.as_ref().is_some_and(|old| !old.confirmed) {
                return Err("A candidate or paused entry needs confirmation in Memory.".into());
            }
            if let Some(old) = prior.as_ref().filter(|old| {
                old.text == text
                    && old.shared == shared
                    && old.expires_at == expires_at
                    && old.confirmed
                    && resolve_versions.is_none()
            }) {
                return Ok(json!({"saved": path, "version":old.version, "shared":shared, "unchanged":true}));
            }
            if prior.as_ref().map_or(0, |old| old.version) != version {
                return Err("Memory changed. Read the latest version before editing.".into());
            }
            meta.forgotten.remove(&fingerprint(&path));
            meta.forgotten.remove(&fingerprint(&text));
            let adopted = prior.as_ref().filter(|old| editor && old.text == text && !old.confirmed);
            let entry = Entry {
                path: path.clone(),
                text,
                shared,
                confirmed: true,
                updated_at: now,
                source: if adopted.is_some() { Origin::Approved }
                    else if editor { Origin::User } else { Origin::Moss },
                version: 0,
                expires_at,
                evidence: adopted.map_or_else(|| if editor { vec![] } else { vec![boundary] },
                    |old| old.evidence.clone()),
                supporting: adopted.map_or_else(Vec::new, |old| old.supporting.clone()),
                observations: adopted.map_or_else(Vec::new, |old| old.observations.clone()),
                feedback: None,
                history: Vec::new(),
            };
            let version = save(data, entry, prior.as_ref())?;
            Ok(json!({"saved": path, "version": version, "shared": shared}))
        }
        Command::Feedback { path, version, helpful } if editor => {
            feedback(data, &path, version, helpful, now)
        }
        Command::Forget { path, version, resolve_versions } => {
            if path == "persona" && !editor {
                return Err("Confirm removing the persona in Memory.".into());
            }
            check(data, &path, editor, resolve_versions.as_deref())?;
            let Some(old) = get(data, &path)? else {
                return Ok(json!({"forgotten": path}));
            };
            if version != old.version {
                return Err("Memory changed. Read the latest version before deleting.".into());
            }
            forget(data, meta, &old);
            Ok(json!({"forgotten": path}))
        }
        Command::Settings {
            learning,
            sharing,
            revision,
        } if editor => {
            set_preferences(meta, SetupSettings { revision, learning, sharing }, boundary)?;
            Ok(json!({"updated": true}))
        }
        Command::Review if editor && meta.learning => {
            meta.review_requested = true;
            meta.review_error = None;
            meta.retry_at = 0;
            Ok(json!({"queued": true}))
        }
        _ => Err("Use the Moss memory editor for this change.".into()),
    }
}
