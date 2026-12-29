//! The high water mark locates new rows. Only a matching terminal revision
//! proves we reviewed one. Persist no message bodies in the review ledger.
use super::*;
use operit_model::{
    ChatMessageDisplayMode::ChatMessageDisplayMode,
    ChatMessagePresentation::PRESENTATION_EXTENSION,
};
use operit_store::PreferencesDataStore::PreferencesKey;

const RECHECK: i32 = 8;
const RECENT_PENDING: usize = 2;

fn day(at: i64) -> PreferencesKey {
    stringPreferencesKey(&format!("reviewed/{}", at.div_euclid(DAY)))
}

pub(super) fn occurrence(message: &ChatMessage) -> Option<(i64, String)> {
    if message.sender != "ai" { return None; }
    if !message.pluginExtensions.contains_key("host.moss.schedule") {
        let turn = message.pluginExtensions.get("host.moss.turn")?;
        let at = turn["userTimestamp"].as_i64()?;
        let id = turn["id"].as_str()?;
        let worker = turn["worker"].as_str()?;
        return Some((at, format!("turn-{:x}", Sha256::digest(format!("{worker}\0{id}").as_bytes()))));
    }
    let run = message.pluginExtensions.get("host.moss.schedule")?;
    let due = run["dueAt"].as_i64()?;
    let task = run["taskId"].as_str()?;
    let worker = run["worker"].as_str()?;
    Some((due, format!("run-{:x}", Sha256::digest(format!("{worker}\0{task}\0{due}").as_bytes()))))
}

fn revision(message: &ChatMessage) -> Option<String> {
    if message.contentStream.is_some() || message.isVariantPreview
        || message.displayMode == ChatMessageDisplayMode::HIDDEN_PLACEHOLDER
        || message.pluginExtensions.get(PRESENTATION_EXTENSION).is_some_and(|p| p["pending"] == true)
        || message.parts.iter().any(|part| part.incomplete)
    {
        return None;
    }
    let run = message.pluginExtensions.get("host.moss.schedule");
    if message.sender == "ai" {
        if message.pluginExtensions.get("host.moss.turn").is_some_and(|turn| {
            turn["status"] != "completed" || turn["id"].as_str().is_none_or(str::is_empty)
                || turn["worker"].as_str().is_none_or(str::is_empty) || turn["userTimestamp"].as_i64().is_none()
        })
            || message.pluginExtensions.contains_key("host.moss.receipt")
            || message.pluginExtensions.contains_key("host.moss.intervention") {
            return None;
        }
        if message.completedAt <= 0 || message.parts.iter().any(|part| {
            part.attributes.contains_key("moss_pending_approval")
        }) {
            return None;
        }
        let results = message.parts.iter().filter(|part| part.kind == MessagePartKind::ToolResult)
            .filter_map(|part| part.toolCallId.as_deref()).collect::<BTreeSet<_>>();
        for call in message.parts.iter().filter(|part| part.kind == MessagePartKind::ToolCall) {
            if !call.isValidatedToolCall() || !call.toolCallId.as_deref().is_some_and(|id| results.contains(id)) {
                return None;
            }
        }
        if let Some(run) = run {
            if run["succeeded"].as_bool().is_none() || run["dueAt"].as_i64().is_none()
                || run["taskId"].as_str().is_none_or(str::is_empty)
                || run["revision"].as_str().is_none_or(str::is_empty)
                || run["worker"].as_str().is_none_or(str::is_empty)
            {
                return None;
            }
        }
    } else if message.sender != "user" {
        return None;
    }
    // completedExecutionGeneration is intentionally not serialized by ChatMessage.
    // Include the selected content too. Timings alone cannot distinguish edits.
    let mut hash = Sha256::new();
    hash.update(message.sender.as_bytes());
    hash.update(message.completedAt.to_be_bytes());
    hash.update(message.completedExecutionGeneration.to_be_bytes());
    hash.update(message.selectedVariantIndex.to_be_bytes());
    if let Some(turn) = message.pluginExtensions.get("host.moss.turn") {
        hash.update(json!([turn["id"], turn["worker"], turn["userTimestamp"]]).to_string().as_bytes());
    }
    hash.update([u8::from(message.pluginExtensions.contains_key("host.moss.intervention"))]);
    if let Some(run) = run {
        for field in ["taskId", "dueAt", "worker", "revision", "succeeded", "successfulSteps", "plan"] {
            hash.update(run[field].to_string().as_bytes());
        }
    }
    for part in &message.parts {
        match part.kind {
            MessagePartKind::Markdown => {
                hash.update(b"text");
                hash.update((part.content.len() as u64).to_be_bytes());
                hash.update(part.content.as_bytes());
            }
            MessagePartKind::ToolCall | MessagePartKind::ToolResult => {
                hash.update(json!([part.kind, part.toolCallId, part.toolName, part.attributes.get("status")])
                    .to_string().as_bytes());
            }
            _ => {}
        }
    }
    Some(format!("{:x}", hash.finalize()))
}

pub(super) struct Batch {
    pub messages: Vec<ChatMessage>,
    pub cursor: i64,
    pub awaiting: Vec<i64>,
    versions: Vec<(i64, String)>,
    latest: std::collections::BTreeMap<(i64, String), i64>,
    next_scan: i64,
}

impl Batch {
    fn collect(data: &Preferences, cursor: i64, next_scan: i64, rows: Vec<ChatMessage>) -> Self {
        let mut batch = Self {
            messages: vec![], versions: vec![], latest: Default::default(), cursor, next_scan,
            awaiting: Vec::new(),
        };
        for row in rows {
            let at = row.timestamp;
            let Some(version) = revision(&row) else {
                // Settlement already has a completion timestamp, but is not yet
                // a published answer. Keep it in the fast recheck window.
                let live = row.pluginExtensions.get("host.moss.turn").is_some_and(|turn|
                    matches!(turn["status"].as_str(), Some("streaming" | "settling")));
                if row.sender == "ai" && row.displayMode != ChatMessageDisplayMode::HIDDEN_PLACEHOLDER
                    && !row.pluginExtensions.contains_key("host.moss.receipt")
                    && !row.pluginExtensions.contains_key("host.moss.intervention")
                    && (live || row.completedAt <= 0 || row.contentStream.is_some()
                        || row.pluginExtensions.get(PRESENTATION_EXTENSION).is_some_and(|p| p["pending"] == true))
                {
                    batch.awaiting.push(at);
                }
                continue;
            };
            let stored = data.get(&day(at)).and_then(|d| d.get(at.to_string()));
            // Old boolean markers carry no evidence about the completed version.
            if stored.and_then(Value::as_str) == Some(version.as_str()) { continue; }
            batch.versions.push((at, version));
            if let Some((due, id)) = occurrence(&row) {
                let seen = data.get(&day(due)).and_then(|d| d.get(&id)).and_then(Value::as_i64);
                if seen.is_some_and(|latest| latest > at) { continue; }
                batch.latest.insert((due, id), at);
            }
            batch.messages.push(row);
        }
        // Rows arrive in chronological order. Keep only the newest publication
        // for each task occurrence while acknowledging all observed versions.
        batch.messages.retain(|row| occurrence(row).is_none_or(|key| {
            batch.latest.get(&key) == Some(&row.timestamp)
        }));
        batch.awaiting.reverse();
        batch.awaiting.truncate(RECENT_PENDING);
        batch
    }

    pub fn current(&self, history: &ChatHistoryManager) -> Result<bool, String> {
        let times = self.versions.iter().map(|(at, _)| *at).collect::<Vec<_>>();
        let rows = history.loadMessagesByTimestamp(MOSS_CHAT_ID, &times).map_err(|e| e.to_string())?;
        Ok(rows.len() == times.len() && rows.iter().zip(&self.versions).all(|(row, (at, version))| {
            row.timestamp == *at && revision(row).as_ref() == Some(version)
        }))
    }

    pub fn record(&self, data: &mut Preferences) -> Result<(), String> {
        for (at, version) in &self.versions {
            data.setObjectField(&day(*at), &at.to_string(), json!(version)).map_err(|e| e.to_string())?;
        }
        for ((due, id), at) in &self.latest {
            data.setObjectField(&day(*due), id, json!(at)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn empty(&self) -> bool { self.versions.is_empty() }

    pub fn advance(&self, scan: &mut i64) {
        *scan = self.next_scan;
    }
}

pub(super) fn pending(
    history: &ChatHistoryManager, data: &Preferences, meta: &State, scan: i64,
) -> Result<Batch, String> {
    let boundary = meta.review_from.unwrap_or(meta.cursor);
    let after = scan.max(boundary);
    // Reserve capacity for fresh messages even with a long run of unfinished
    // or revised older rows. The rotating page never crosses the opt-in fence.
    let recent = meta.awaiting.iter().copied()
        .filter(|at| *at > boundary && *at <= meta.cursor)
        .take(RECENT_PENDING).collect::<Vec<_>>();
    let limit = RECHECK - recent.len() as i32;
    let mut times = if after < meta.cursor {
        history.messageTimestampsInRange(MOSS_CHAT_ID, after, meta.cursor, limit)
            .map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };
    let next = match times.last() {
        Some(&at) if times.len() == limit as usize && at < meta.cursor => at,
        _ => boundary,
    };
    // A streaming reply can precede a newer task summary. Watch the newest
    // unfinished rows on the very next tick, even when the scan wraps to day one.
    times.extend(recent);
    times.sort_unstable();
    times.dedup();
    let mut rows = history.loadMessagesByTimestamp(MOSS_CHAT_ID, &times).map_err(|e| e.to_string())?;
    let new = history.loadChatMessagesAscAfter(MOSS_CHAT_ID.into(), meta.cursor, BATCH - rows.len() as i32)
        .map_err(|e| e.to_string())?;
    let cursor = new.last().map_or(meta.cursor, |m| m.timestamp);
    rows.extend(new);
    Ok(Batch::collect(data, cursor, next, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_late_and_edited_replies_share_an_identity_but_never_a_receipt() {
        let mut data = Preferences::default();
        data.setObjectField(&day(11), "11", json!(true)).unwrap();
        let mut reply = ChatMessage::new_with_markdown_timestamp("ai".into(), "initial".into(), 11);
        let newer = ChatMessage::new_with_markdown_timestamp("user".into(), "next".into(), 22);
        let scan = |data: &Preferences, reply: &ChatMessage| {
            Batch::collect(data, 22, 0, vec![reply.clone(), newer.clone()])
        };
        let batch = scan(&data, &reply);
        assert_eq!(batch.messages, [newer.clone()]);
        assert_eq!(batch.awaiting, [11]);
        batch.record(&mut data).unwrap();
        reply.completedAt = 45;
        reply.pluginExtensions.insert(PRESENTATION_EXTENSION.into(), json!({"pending": true}));
        assert!(scan(&data, &reply).messages.is_empty());
        reply.pluginExtensions.clear();
        reply.parts[0].incomplete = true;
        assert!(revision(&reply).is_none());
        reply.parts[0].incomplete = false;
        let late = scan(&data, &reply);
        assert_eq!(late.messages, [reply.clone()]);
        assert!(late.awaiting.is_empty());
        late.record(&mut data).unwrap();
        assert!(scan(&data, &reply).messages.is_empty());
        reply.replace_with_markdown("edited".into());
        let changed = scan(&data, &reply);
        assert_eq!(changed.messages.len(), 1);
        changed.record(&mut data).unwrap();
        reply.selectedVariantIndex = 1;
        assert_eq!(scan(&data, &reply).messages.len(), 1);
        assert!(!data.get(&day(11)).unwrap().to_string().contains("edited"));
    }

    #[test]
    fn settling_foreground_turn_is_rechecked_and_one_turn_gets_one_vote() {
        let mut reply = ChatMessage::new_with_markdown_timestamp("ai".into(), "done".into(), 21);
        reply.completedAt = 42;
        let key = "host.moss.turn";
        reply.pluginExtensions.insert(key.into(), json!({
            "worker":"desk","id":"t1","userTimestamp":20,"status":"settling"
        }));
        let data = Preferences::default();
        let pending = Batch::collect(&data, 21, 0, vec![reply.clone()]);
        assert!(pending.empty());
        assert_eq!(pending.awaiting, [21]);
        reply.pluginExtensions.get_mut(key).unwrap()["status"] = json!("completed");
        let mut copy = reply.clone();
        copy.timestamp = 25;
        let final_rows = Batch::collect(&data, 25, 0, vec![reply, copy.clone()]);
        assert_eq!(final_rows.messages, [copy.clone()]);
        copy.pluginExtensions.get_mut(key).unwrap()["status"] = json!("cancelled");
        assert!(revision(&copy).is_none());
    }

    #[test]
    fn schedule_requires_a_verified_occurrence_and_tracks_revisions() {
        let mut answer = ChatMessage::new_with_markdown_timestamp("ai".into(), "done".into(), 31);
        answer.completedAt = 37;
        let key = "host.moss.schedule";
        answer.pluginExtensions.insert(key.into(), json!({"succeeded":true, "dueAt":10, "taskId":"a"}));
        assert!(revision(&answer).is_none());
        answer.pluginExtensions.insert(key.into(), json!({
            "taskId":"a", "dueAt":10, "succeeded":true, "worker":"x", "revision":"a"
        }));
        let first = revision(&answer).unwrap();
        answer.pluginExtensions.get_mut(key).unwrap()["revision"] = json!("b");
        assert_ne!(first, revision(&answer).unwrap());
        let mut later = answer.clone();
        later.timestamp = 42;
        later.pluginExtensions.get_mut(key).unwrap()["revision"] = json!("c");
        let mut data = Preferences::default();
        let batch = Batch::collect(&data, 42, 0, vec![answer.clone(), later.clone()]);
        assert_eq!(batch.messages, [later]);
        batch.record(&mut data).unwrap();
        answer.timestamp = 30;
        let stale = Batch::collect(&data, 42, 0, vec![answer]);
        assert!(stale.messages.is_empty());
        assert!(!stale.empty(), "the obsolete publication still needs its own receipt");
    }

    #[test]
    fn completion_time_cannot_settle_a_missing_tool_result_or_pending_approval() {
        let call = MessagePart::toolCall("p".into(), 0, "c".into(), "read_file".into(), Default::default());
        let mut reply = ChatMessage::new_with_timestamp("ai".into(), vec![call], 51);
        reply.completedAt = 60;
        assert!(revision(&reply).is_none());
        reply.parts.push(MessagePart::toolResult("r".into(), 1, Some("c".into()),
            "read_file".into(), "ok".into(), "private payload".into()));
        let success = revision(&reply).unwrap();
        reply.parts[1].attributes.insert("moss_pending_approval".into(), "true".into());
        assert!(revision(&reply).is_none());
        reply.parts[1].attributes.remove("moss_pending_approval");
        reply.parts[1].attributes.insert("status".into(), "error".into());
        assert_ne!(revision(&reply).unwrap(), success);
    }
}
