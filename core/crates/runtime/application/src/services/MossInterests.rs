//! Local, explicit long-lived interests. This module never starts background
//! work and never sends a notification. A review is a pure read.
use super::{input_digest, private_details, prompt_directive, sensitive, MossExtensions, Storage};
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::{
    ChatMessage::ChatMessage, ChatMessageDisplayMode::ChatMessageDisplayMode,
    MessagePart::MessagePartKind,
};
use operit_store::{
    repository::ChatHistoryManager::ChatHistoryManager,
    MossInterestStore::{
        Condition, Decision, Fact, Interest, InterestStore, Observation, Operator, Status,
        Submission,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "MossInterestReview.rs"]
mod evaluation;
#[path = "MossInterestIntent.rs"]
mod intent;
#[path = "MossInterestPerspective.rs"]
mod perspective;
#[cfg(test)]
#[path = "MossInterestTests.rs"]
mod tests;

const NOT_FOUND: &str = "未找到这条长期关注，请先查看本机列表。";
const INVALID: &str = "请检查长期关注的操作、版本、条件和输入格式。";
const STALE: &str = "关注原文已更改或撤回，不能继续使用旧决定。请检查后重新建立。";
const WRITE_SOURCE: &str = "只可根据当前用户直接提交的原文更新关注，请附上本次原话片段。";
const PAGE: usize = 12;

#[derive(Deserialize, Debug)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Command {
    List {
        query: Option<String>,
        offset: Option<usize>,
    },
    Read {
        id: String,
        offset: Option<usize>,
    },
    Review {
        id: String,
        as_of: Option<i64>,
        overrides: Option<Vec<Condition>>,
    },
    Create {
        id: String,
        title: String,
        reason: String,
        conditions: Vec<Condition>,
    },
    Revise {
        id: String,
        version: u64,
        reason: String,
        conditions: Vec<Condition>,
    },
    Observe {
        id: String,
        version: u64,
        variant: String,
        source: String,
        facts: BTreeMap<String, Fact>,
        observed_at: Option<i64>,
        expires_at: Option<i64>,
    },
    Withdraw {
        id: String,
        version: u64,
        evidence_version: u64,
    },
    Pause {
        id: String,
        version: u64,
    },
    Resume {
        id: String,
        version: u64,
    },
    Cancel {
        id: String,
        version: u64,
    },
    Forget {
        id: String,
        version: u64,
    },
    Offer {
        id: String,
        version: u64,
    },
}

impl Command {
    fn key(&self) -> Option<(&str, u64)> {
        match self {
            Self::List { .. } => None,
            Self::Create { id, .. } | Self::Read { id, .. } | Self::Review { id, .. } => {
                Some((id, 0))
            }
            Self::Revise { id, version, .. }
            | Self::Observe { id, version, .. }
            | Self::Withdraw { id, version, .. }
            | Self::Pause { id, version }
            | Self::Resume { id, version }
            | Self::Cancel { id, version }
            | Self::Forget { id, version }
            | Self::Offer { id, version } => Some((id, *version)),
        }
    }
    fn reads(&self) -> bool {
        matches!(
            self,
            Self::List { .. } | Self::Read { .. } | Self::Review { .. }
        )
    }
}

fn safe(s: &str, len: usize) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= len
        && !s.chars().any(char::is_control)
        && !s.contains(['<', '>'])
        && !sensitive(s)
        && !private_details(s)
        && !prompt_directive(s)
}
fn key(s: &str) -> bool {
    safe(s, 64)
        && s.chars().any(char::is_alphanumeric)
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
}
fn fact(value: &Fact) -> bool {
    !matches!(value,Fact::Text(text) if !safe(text,128))
}
fn validate_rules(reason: &str, conditions: &[Condition]) -> Result<(), String> {
    if !safe(reason, 480) || !(1..=12).contains(&conditions.len()) {
        return Err("请填写简短理由和 1 至 12 个条件，避免敏感信息。".into());
    }
    let mut seen = BTreeSet::new();
    for rule in conditions {
        if !key(&rule.key)
            || !seen.insert(&rule.key)
            || !fact(&rule.value)
            || (rule.op != Operator::Eq && !matches!(rule.value, Fact::Number(_)))
        {
            return Err("条件名必须唯一。大小比较只支持同单位整数，文字与布尔值请用 eq。".into());
        }
    }
    Ok(())
}

fn submitted(message: &ChatMessage) -> Option<Submission> {
    let turn = message.pluginExtensions.get("host.moss.turn")?;
    let [part] = message.parts.as_slice() else {
        return None;
    };
    if message.sender != "user"
        || message.isVariantPreview
        || message.contentStream.is_some()
        || message.selectedVariantIndex != 0
        || message.displayMode == ChatMessageDisplayMode::HIDDEN_PLACEHOLDER
        || part.kind != MessagePartKind::Markdown
        || part.incomplete
        || turn["status"] != "accepted"
        || turn["userTimestamp"].as_i64() != Some(message.timestamp)
        || turn["worker"].as_str().is_none_or(str::is_empty)
        || turn["id"].as_str().is_none_or(str::is_empty)
        || message
            .pluginExtensions
            .contains_key("host.moss.intervention")
        || part.content.contains("<attachment")
        || part.content.contains("<tool_result")
        || sensitive(&part.content)
        || private_details(&part.content)
        || prompt_directive(&part.content)
    {
        return None;
    }
    let digest = input_digest(message.timestamp, &part.content);
    if turn["inputDigest"] != digest {
        return None;
    }
    Some(Submission {
        timestamp: message.timestamp,
        turn: turn["id"].as_str()?.into(),
        digest,
    })
}

fn chat_source(
    history: &ChatHistoryManager,
    quote: Option<&str>,
    cmd: &Command,
) -> Result<Submission, String> {
    let (at, turn) =
        operit_providers::chat::EnhancedAIService::current_moss_submission().ok_or(WRITE_SOURCE)?;
    let rows = history.moss_originals(&[at]).map_err(|e| e.to_string())?;
    let [message] = rows.as_slice() else {
        return Err(WRITE_SOURCE.into());
    };
    let record = submitted(message)
        .filter(|s| s.turn == turn)
        .ok_or(WRITE_SOURCE)?;
    let original = &message.parts[0].content;
    if matches!(cmd, Command::Offer { .. }) {
        if !open_invitation(original) {
            return Err("只在用户主动询问近况或灵感时提出一项建议。".into());
        }
    } else if !quote.is_some_and(|q| intent::accepts(cmd, original, q)) {
        return Err(WRITE_SOURCE.into());
    }
    Ok(record)
}

// Re-read the selected user revisions for every projection, including a
// late tool result. A stale reference never restores a withdrawn quote.
fn valid_sources<'a>(
    history: &ChatHistoryManager,
    items: impl Iterator<Item = &'a Interest>,
) -> Result<BTreeSet<Submission>, String> {
    let mut times = BTreeSet::new();
    for item in items {
        for origin in item
            .decisions
            .iter()
            .filter_map(|d| d.submission.as_ref())
            .chain(
                item.observations
                    .iter()
                    .filter_map(|o| o.submission.as_ref()),
            )
        {
            times.insert(origin.timestamp);
        }
    }
    let mut found = BTreeSet::new();
    for chunk in times.into_iter().collect::<Vec<_>>().chunks(64) {
        let rows = history.moss_originals(chunk).map_err(|e| e.to_string())?;
        found.extend(rows.iter().filter_map(submitted));
    }
    Ok(found)
}

fn insert(
    cmd: Command,
    mut old: Option<Interest>,
    next: u64,
    now: i64,
    source: Option<Submission>,
    current: &BTreeSet<Submission>,
) -> Result<(Option<Interest>, Value), String> {
    if let Command::Create {
        id,
        title,
        reason,
        conditions,
    } = cmd
    {
        if old.is_some() || !safe(&title, 100) {
            return Err(INVALID.into());
        }
        validate_rules(&reason, &conditions)?;
        let item = Interest {
            id,
            title,
            version: next,
            status: Status::Active,
            updated_at: now,
            decisions: vec![Decision {
                version: next,
                at: now,
                reason,
                conditions,
                submission: source,
            }],
            observations: Vec::new(),
            last_offer: None,
        };
        let result = evaluation::review(&item, current, now).output;
        return Ok((Some(item), result));
    }
    let mut item = old.take().ok_or(NOT_FOUND)?;
    if matches!(cmd, Command::Forget { .. }) {
        return Ok((None, json!({"id":item.id,"forgotten":true,"scope":"local"})));
    }
    if item.status == Status::Cancelled {
        return Err("该关注已结束，不能继续更新。".into());
    }
    let before = evaluation::review(&item, current, now);
    if before.state == evaluation::State::SourceChanged
        && !matches!(
            cmd,
            Command::Cancel { .. } | Command::Withdraw { .. } | Command::Pause { .. }
        )
    {
        return Err(STALE.into());
    }
    let active = item.status == Status::Active;
    match cmd {
        Command::Pause { .. } if active => item.status = Status::Paused,
        Command::Resume { .. } if !active => item.status = Status::Active,
        Command::Cancel { .. } => item.status = Status::Cancelled,
        Command::Withdraw {
            evidence_version, ..
        } => {
            let proof = item
                .observations
                .iter_mut()
                .find(|o| o.version == evidence_version && o.withdrawn_at.is_none())
                .ok_or("未找到该版本的证据，可能已经撤回。")?;
            for v in proof.facts.values_mut() {
                *v = None
            }
            proof.withdrawn_at = Some(now);
            proof.submission = None;
        }
        Command::Revise {
            conditions, reason, ..
        } if active => {
            validate_rules(&reason, &conditions)?;
            for rule in &conditions {
                if item
                    .decisions
                    .iter()
                    .flat_map(|d| &d.conditions)
                    .any(|r| r.key == rule.key && !evaluation::compatible(&r.value, &rule.value))
                {
                    return Err("同名条件的数据类型不能改变，请用新名称区分。".into());
                }
            }
            item.decisions.push(Decision {
                version: next,
                at: now,
                reason,
                conditions,
                submission: source,
            });
        }
        Command::Observe {
            variant,
            source: label,
            facts,
            observed_at,
            expires_at,
            ..
        } if active => {
            let observed_at = observed_at.unwrap_or(now);
            if !safe(&variant, 80)
                || !safe(&label, 96)
                || facts.is_empty()
                || observed_at <= 0
                || observed_at > now
                || expires_at.is_some_and(|e| e <= observed_at)
            {
                return Err("请检查资料来源、对象版本与有效期。观测时间不能晚于当前时间。".into());
            }
            let rules = &item.decisions.last().ok_or(INVALID)?.conditions;
            for (name, value) in &facts {
                if !fact(value)
                    || !rules
                        .iter()
                        .any(|r| r.key == *name && evaluation::compatible(&r.value, value))
                {
                    return Err(
                        "证据字段和类型必须与当前条件一致，不能把单件价格当作全套价格。".into(),
                    );
                }
            }
            item.observations.push(Observation {
                version: next,
                at: now,
                observed_at,
                expires_at,
                source: label,
                variant,
                facts: facts.into_iter().map(|(k, v)| (k, Some(v))).collect(),
                submission: source,
                withdrawn_at: None,
            });
        }
        Command::Offer { .. } if active => {
            item.last_offer = Some(
                before
                    .offer
                    .ok_or("这项关注尚未满足条件，或相同结果已提过。")?,
            );
        }
        _ => return Err("该操作与当前关注状态不符。暂停状态请先恢复。".into()),
    }
    item.updated_at = now;
    item.version = next;
    let mut result = evaluation::review(&item, current, now).output;
    result["previousState"] = json!(before.state);
    Ok((Some(item), result))
}

fn open_invitation(input: &str) -> bool {
    let text = input
        .trim()
        .trim_end_matches(['。', '?', '？', '！', '!'])
        .trim()
        .to_lowercase();
    text.chars().count() <= 48
        && !text.contains(['\n', '<', '"', '“', '：', ':'])
        && ![
            "不想",
            "不用",
            "不要",
            "别",
            "只要",
            "只回答",
            "先不",
            "别再",
            "不再",
            "don't",
            "do not",
            "avoid",
            "without",
        ]
        .iter()
        .any(|w| text.contains(w))
        && [
            "有什么好玩",
            "有什么可以折腾",
            "想折腾点",
            "值得再看",
            "有什么想法",
            "有啥新鲜",
            "有什么新鲜",
            "有什么新进展",
            "有什么新变化",
            "以前搁置的",
            "any ideas",
            "what's new",
            "anything worth revisiting",
        ]
        .iter()
        .any(|s| text.contains(s))
}

/// Suggest only a locator. Constructing/estimating a prompt cannot consume an
/// offer. The foreground tool must atomically claim it before mentioning it.
pub(super) fn suggestion(
    storage: Storage,
    history: &ChatHistoryManager,
    query: &str,
    now: i64,
) -> Result<Option<Value>, String> {
    if !open_invitation(query) {
        return Ok(None);
    }
    let modules = MossExtensions::modules(storage.as_ref())?;
    if !modules.interests || !modules.initiative {
        return Ok(None);
    }
    let entries = InterestStore::new(storage).items()?;
    let mut candidates = entries
        .values()
        .filter(|i| i.status == Status::Active && !i.observations.is_empty())
        .collect::<Vec<_>>();
    candidates.sort_by_key(|item| std::cmp::Reverse(item.updated_at));
    for item in candidates {
        let valid = valid_sources(history, std::iter::once(item))?;
        let reviewed = evaluation::review(item, &valid, now);
        if reviewed.offer.is_some() {
            return Ok(Some(json!({"id":item.id,"version":item.version})));
        }
    }
    Ok(None)
}

fn view(item: &Interest, cmd: &Command, valid: &BTreeSet<Submission>, now: i64) -> Value {
    let mut review = evaluation::review(item, valid, now);
    if let Command::Read { offset, .. } = cmd {
        if review.state != evaluation::State::SourceChanged {
            let start = offset.unwrap_or(0);
            let mut records = item
                .decisions
                .iter()
                .map(|d| (d.version, true, evaluation::decision(d, valid)))
                .chain(
                    item.observations
                        .iter()
                        .map(|e| (e.version, false, evaluation::evidence(e, valid, now))),
                )
                .collect::<Vec<_>>();
            records.sort_by_key(|(version, _, _)| std::cmp::Reverse(*version));
            let total = records.len();
            let page = records
                .into_iter()
                .skip(start)
                .take(PAGE)
                .map(|(_, decision, mut v)| {
                    v["kind"] = json!(if decision { "decision" } else { "observation" });
                    v
                })
                .collect::<Vec<_>>();
            let next = start.saturating_add(page.len());
            review.output["history"] = json!(page);
            review.output["totalHistory"] = json!(total);
            review.output["nextOffset"] = json!((next < total).then_some(next));
        }
    }
    review.output
}

/// Required for both the local CLI and an authenticated foreground tool.
/// No client is allowed to provide a timestamp, identity or a source digest
/// for a user submission.
pub(super) fn run(
    storage: Storage,
    history: &ChatHistoryManager,
    mut request: Value,
    local: bool,
) -> Result<Value, String> {
    if request.to_string().len() > 16 * 1024 {
        return Err(INVALID.into());
    }
    let fields = request.as_object_mut().ok_or(INVALID)?;
    if fields.remove("kind") != Some(json!("interest")) {
        return Err(INVALID.into());
    }
    let quote = fields.remove("quote");
    let cmd: Command = serde_json::from_value(request).map_err(|_| INVALID)?;
    let flags = MossExtensions::modules(storage.as_ref())?;
    if !flags.interests
        && !(local
            && matches!(
                cmd,
                Command::List { .. }
                    | Command::Read { .. }
                    | Command::Cancel { .. }
                    | Command::Forget { .. }
            ))
    {
        return Err("本机的长期关注已关闭。请检查 MOSS 的扩展设置。".into());
    }
    let now = currentTimeMillis();
    let store = InterestStore::new(storage.clone());
    let entries = store.items()?;
    if let Command::List { ref query, offset } = cmd {
        if query
            .as_deref()
            .is_some_and(|q| q.chars().count() > 100 || sensitive(q))
        {
            return Err(INVALID.into());
        }
        let query = query.as_deref().unwrap_or("").trim().to_lowercase();
        let mut rows = entries
            .values()
            .filter(|s| local || s.status != Status::Cancelled)
            .collect::<Vec<_>>();
        rows.sort_by_key(|i| std::cmp::Reverse(i.updated_at));
        let valid = valid_sources(history, rows.iter().copied())?;
        let rows=rows.into_iter().filter_map(|item|{
            let eval=evaluation::review(item,&valid,now);
            if eval.state==evaluation::State::SourceChanged && !local{return None}
            let v=&eval.output;
            let title=v["title"].as_str().unwrap_or("");
            if !query.is_empty() && !title.to_lowercase().contains(&query) && !item.id.to_lowercase().contains(&query){return None}
            Some(json!({"id":item.id,"version":item.version,"title":v["title"],"updatedAt":item.updated_at,
              "status":item.status,"state":eval.state,"offerable":flags.interests && flags.initiative && eval.offer.is_some()}))
        }).collect::<Vec<_>>();
        let start = offset.unwrap_or(0);
        let total = rows.len();
        let page = rows.into_iter().skip(start).take(PAGE).collect::<Vec<_>>();
        let next = start.saturating_add(page.len());
        return Ok(
            json!({"scope":"local","items":page,"total":total,"nextOffset":(next<total).then_some(next)}),
        );
    }
    let (id, version) = cmd.key().ok_or(INVALID)?;
    if !key(id) {
        return Err("关注 ID 仅可包含文字、数字、短横线和下划线。".into());
    }
    let item = entries.get(id);
    let mut valid = valid_sources(history, item.into_iter())?;
    if cmd.reads() {
        let item = item.ok_or(NOT_FOUND)?;
        if !local && item.status == Status::Cancelled {
            return Err(NOT_FOUND.into());
        }
        if let Command::Review {
            as_of, overrides, ..
        } = &cmd
        {
            if as_of.is_some() || overrides.is_some() {
                return perspective::project(item, &valid, now, *as_of, overrides.as_deref());
            }
        }
        let mut result = view(item, &cmd, &valid, now);
        if !flags.interests || !flags.initiative {
            result["offerable"] = json!(false);
        }
        return Ok(result);
    }
    if matches!(cmd, Command::Offer { .. }) && !flags.initiative {
        return Err("请先启用重逢时的关心。".into());
    }
    let source = if local {
        if quote.is_some() {
            return Err(INVALID.into());
        }
        None
    } else {
        let user = chat_source(history, quote.as_ref().and_then(Value::as_str), &cmd)?;
        valid.insert(user.clone());
        Some(user)
    };
    let id = id.to_string();
    store.edit(&id, version, |old, next| {
        let fresh = MossExtensions::modules(storage.as_ref())?;
        if fresh.interests != flags.interests
            || (matches!(cmd, Command::Offer { .. }) && !fresh.initiative)
        {
            return Err("扩展设置已变化，请核对后再操作。".into());
        }
        let (item, mut result) = insert(cmd, old, next, now, source, &valid)?;
        if item.is_some() && (!fresh.interests || !fresh.initiative) {
            result["offerable"] = json!(false);
        }
        Ok((item, result))
    })
}
