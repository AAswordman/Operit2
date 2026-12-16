use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use arc_swap::ArcSwapOption;

use operit_model::ChatMessage::ChatMessage;
use operit_model::ChatMessageTimestampAllocator::ChatMessageTimestampAllocator;
use operit_model::MessagePart::MessagePart;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_providers::runtime_support::ChatConfigurationResult;
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_store::CoreSpaceStore::CoreSpaceStore;
use serde::{Deserialize, Serialize};

use crate::services::core::ChatHistoryDelegate::ChatHistoryDelegate;

const ENVIRONMENT: &str = "host.chat.environment";
const SWITCH: &str = "host.chat.switch";

#[derive(Serialize, Deserialize, PartialEq)]
struct Snapshot {
    nodeId: String,
    name: Option<String>,
    platform: String,
    prompt: String,
    owner: String,
    participant: String,
}

impl Snapshot {
    /// Keeps conversation roles from inheriting another participant's system prompt.
    fn matches(&self, configuration: &ChatConfigurationResult) -> bool {
        self.owner == configuration.extensionOwner && self.participant == configuration.profile.id
    }

    /// Identifies even two devices with identical display names unambiguously.
    fn device(&self) -> String {
        match &self.name {
            Some(name) => format!("{name} ({})", self.nodeId),
            None => self.nodeId.clone(),
        }
    }

    /// Keeps platform and device identity readable in narrow transcript rows.
    fn label(&self) -> String {
        match &self.name {
            Some(name) if name == &self.platform => name.clone(),
            Some(name) => format!("{name} · {}", self.platform),
            None => format!(
                "{} · {}",
                self.platform,
                self.nodeId
                    .chars()
                    .rev()
                    .take(6)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<String>()
            ),
        }
    }

    /// Records the effective environment only where the conversation baseline changes.
    fn attach(&self, message: &mut ChatMessage) {
        message
            .pluginExtensions
            .insert(ENVIRONMENT.into(), serde_json::json!(self));
    }
}

/// Reads the last effective snapshot in this participant's active summary interval.
fn latest(
    messages: &[ChatMessage],
    configuration: &ChatConfigurationResult,
) -> Result<Option<Snapshot>, String> {
    for message in messages.iter().rev() {
        if let Some(value) = message.pluginExtensions.get(ENVIRONMENT) {
            let snapshot: Snapshot =
                serde_json::from_value(value.clone()).map_err(|error| error.to_string())?;
            if snapshot.matches(configuration) {
                return Ok(Some(snapshot));
            }
        }
        if message.sender == "summary" {
            break;
        }
    }
    Ok(None)
}

/// Retains the device at the checkpoint without replaying compacted switches.
pub(crate) fn checkpoint(
    messages: &[ChatMessage],
    configuration: &ChatConfigurationResult,
    summary: &mut ChatMessage,
) -> Result<(), String> {
    if let Some(index) = messages.iter().rposition(|message| message.sender == "ai") {
        if let Some(snapshot) = latest(&messages[..=index], configuration)? {
            snapshot.attach(summary);
        }
    }
    Ok(())
}

/// Projects a switch as a user instruction with only new or changed paragraphs in target order.
fn instruction(before: &Snapshot, after: &Snapshot) -> PromptTurn {
    let old = before.prompt.replace("\r\n", "\n");
    let new = after.prompt.replace("\r\n", "\n");
    let boundary = regex::Regex::new(r"\n(?:[\t ]*\n)+").expect("valid paragraph boundary");
    let mut seen: HashSet<_> = boundary.split(&old).map(str::trim).collect();
    let delta = boundary
        .split(&new)
        .filter(|paragraph| !paragraph.trim().is_empty() && seen.insert(paragraph.trim()))
        .collect::<Vec<_>>()
        .join("\n\n");
    let changes = if delta.is_empty() {
        "（无新增或变更段落）"
    } else {
        &delta
    };
    PromptTurn::new(PromptTurnKind::SWITCH, format!(
        "已触发执行设备切换：{} → {}。设备类型：{} → {}。\n请延续此前的任务和进度。从这里起，以新设备的环境、路径和可用工具为准，旧设备特有的设置不再适用。以下是提示词差异：\n\n{changes}",
        before.device(), after.device(), before.platform, after.platform,
    ))
}

/// Pins the first source prompt once and replays each transition at its own history position.
pub(crate) fn project(
    message: &ChatMessage,
    configuration: &ChatConfigurationResult,
    turns: &mut Vec<PromptTurn>,
) -> Result<(), String> {
    let read = |key: &str| -> Result<Snapshot, String> {
        let value = message
            .pluginExtensions
            .get(key)
            .ok_or_else(|| format!("Missing {key} on switch {}", message.timestamp))?;
        serde_json::from_value(value.clone()).map_err(|error| error.to_string())
    };
    let before = read(SWITCH)?;
    if !before.matches(configuration) {
        return Ok(());
    }
    let after = read(ENVIRONMENT)?;
    if !turns
        .first()
        .is_some_and(|turn| turn.kind == PromptTurnKind::SYSTEM)
    {
        let mut prefix = PromptTurn::new(PromptTurnKind::SYSTEM, before.prompt.clone());
        prefix.metadata.insert(SWITCH.into(), true.into());
        turns.insert(0, prefix);
    }
    turns.push(instruction(&before, &after));
    Ok(())
}

/// Owns the reserved position immediately before a submitted user turn or a routed continuation.
pub(crate) struct Submission {
    history: ChatHistoryDelegate,
    chatId: String,
    timestamp: i64,
    previous: Option<Snapshot>,
    platform: String,
    owner: String,
    participant: String,
    prepared: AtomicBool,
    baseline: ArcSwapOption<Snapshot>,
    committed: ArcSwapOption<ChatMessage>,
}

impl Submission {
    /// Reserves ordering before allocation of the user and assistant timestamps, without writing anything.
    pub(crate) fn new(
        history: &ChatHistoryDelegate,
        chatId: &str,
        messages: &[ChatMessage],
        configuration: &ChatConfigurationResult,
        platform: String,
    ) -> Result<Self, String> {
        if let Some(last) = messages.last() {
            ChatMessageTimestampAllocator::observe(last.timestamp);
        }
        Ok(Self {
            history: history.clone_for_core(),
            chatId: chatId.into(),
            timestamp: ChatMessageTimestampAllocator::next(),
            previous: latest(messages, configuration)?,
            platform,
            owner: configuration.extensionOwner.clone(),
            participant: configuration.profile.id.clone(),
            prepared: AtomicBool::new(false),
            baseline: ArcSwapOption::empty(),
            committed: ArcSwapOption::empty(),
        })
    }

    /// Compares the executing node only when a real request has finished prompt preparation.
    pub(crate) fn prepare(&self, system: &mut String) -> Result<Option<PromptTurn>, String> {
        if self.prepared.swap(true, Ordering::AcqRel) {
            return Err("Duplicate prompt preparation".into());
        }
        let storage = self.history.chatHistoryManager.storageHost();
        let nodeId = CoreNodeIdentityStore::new(storage.clone())
            .identity()?
            .nodeId;
        let name = CoreSpaceStore::new(storage)
            .deviceProfile(&nodeId)?
            .map(|profile| profile.displayName);
        let current = Snapshot {
            nodeId,
            name,
            platform: self.platform.clone(),
            prompt: system.clone(),
            owner: self.owner.clone(),
            participant: self.participant.clone(),
        };
        let Some(previous) = self
            .previous
            .as_ref()
            .filter(|before| before.nodeId != current.nodeId)
        else {
            if self.previous.as_ref() != Some(&current) {
                self.baseline.store(Some(Arc::new(current)));
            }
            return Ok(None);
        };
        let mut marker = ChatMessage::new_with_timestamp(
            "switch".into(),
            vec![
                MessagePart::markdown("from".into(), 0, previous.label()),
                MessagePart::markdown("direction".into(), 1, " → ".into()),
                MessagePart::markdown("to".into(), 2, current.label()),
            ],
            self.timestamp,
        );
        marker.roleName = "system".into();
        marker
            .pluginExtensions
            .insert(SWITCH.into(), serde_json::json!(previous));
        current.attach(&mut marker);
        let marker = self.history.commitSwitch(&self.chatId, marker)?;
        self.committed.store(Some(Arc::new(marker)));
        system.clone_from(&previous.prompt);
        Ok(Some(instruction(previous, &current)))
    }

    /// Saves new baseline data with the normal assistant commit, never as an extra visible row.
    pub(crate) fn attachBaseline(&self, message: &mut ChatMessage) {
        if let Some(snapshot) = self.baseline.load_full() {
            snapshot.attach(message);
        }
    }

    /// Identifies only the exact marker inserted by this send for summary cache validation.
    pub(crate) fn committedSwitch(&self) -> Option<Arc<ChatMessage>> {
        self.committed.load_full()
    }
}
