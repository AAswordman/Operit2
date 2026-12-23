//! Reuse acknowledged assistant message parts across live revisions of the same message.
use arc_swap::ArcSwap;
use operit_store::SyncOperationStore::{
    SyncOperation, SyncOperationKnowledge, SyncOperationSemantics, SyncReceipt,
};
use operit_store::Transaction::digest;
use serde_json::{json, Value};
use std::{collections::HashSet, sync::Arc};

#[cfg(test)]
#[path = "ChatMessageSyncTests.rs"]
mod tests;

const MAX_BASES: usize = 16;
const MAX_ADVERTISED: usize = 4;
const MAX_CACHED_PART_BYTES: usize = MAX_BASES * 512 * 1024;

#[derive(Default)]
pub(crate) struct ChatMessageSync {
    recent: ArcSwap<Vec<Base>>,
}

#[derive(Clone)]
pub(crate) struct Base {
    origin: String,
    entity: String,
    sequence: i64,
    hash: String,
    parts: Arc<Vec<Arc<Part>>>,
    received: bool,
    active: bool,
}

struct Part {
    row: Value,
    bytes: usize,
}

/// Counts shared rows once while charging each retained revision for its array.
fn retainedPartBytes(bases: &[Base]) -> usize {
    let mut seen = HashSet::new();
    bases.iter().map(|base| {
        base.parts.len() + 1 + base.parts.iter()
            .filter(|part| seen.insert(Arc::as_ptr(part)))
            .map(|part| part.bytes)
            .sum::<usize>()
    }).sum()
}

/// Limits reuse to one author's earlier revision of this exact assistant message.
fn matchesMessage(base: &Base, op: &SyncOperation) -> bool {
    base.origin == op.originDeviceId && base.entity == op.entityId && base.sequence < op.sequence
}

/// Excludes chat snapshots, deletions, initializations and other SQL operations.
fn assistantMessage(op: &SyncOperation) -> bool {
    op.entityType == "message"
        && op.operation == "upsert"
        && op.semantics == SyncOperationSemantics::EntityState
        && op.payload["messageRows"][0]["sender"] == "ai"
}

impl ChatMessageSync {
    /// Shares unchanged rows within one total budget without replacing an in-use base.
    fn remember(&self, op: &SyncOperation, hash: String, received: bool, protected: &[Base]) {
        let Some(parts) = op.payload["partRows"].as_array() else { return };
        if parts.is_empty() || parts.len() > 1024 {
            return;
        }
        let Ok(sizes) = parts.iter()
            .map(|part| serde_json::to_vec(part).map(|bytes| bytes.len()))
            .collect::<Result<Vec<_>, _>>() else { return };
        if sizes.iter().sum::<usize>() + parts.len() + 1 > MAX_CACHED_PART_BYTES {
            return;
        }
        self.recent.rcu(|old| {
            if old.iter().any(|b| b.hash == hash && (b.received || !received)) {
                return old.clone();
            }
            let same_message = |b: &&Base| b.origin == op.originDeviceId && b.entity == op.entityId;
            // Keep the preceding revision available for repeated, in-flight deliveries too.
            let previous = old.iter().find(same_message);
            let parts = parts.iter().zip(&sizes).enumerate().map(|(index, (row, bytes))| {
                let shared = old.iter().filter(same_message)
                    .filter_map(|base| base.parts.get(index))
                    .find(|part| part.row == *row);
                match shared {
                    Some(part) => part.clone(),
                    None => Arc::new(Part { row: row.clone(), bytes: *bytes }),
                }
            }).collect();
            let base = Base {
                origin: op.originDeviceId.clone(),
                entity: op.entityId.clone(),
                sequence: op.sequence,
                hash: hash.clone(),
                parts: Arc::new(parts),
                received,
                active: true,
            };
            let mut bases = std::iter::once(base)
                .chain(old.iter().filter(|b| b.hash != hash).cloned())
                .collect::<Vec<_>>();
            while bases.len() > MAX_BASES || retainedPartBytes(&bases) > MAX_CACHED_PART_BYTES {
                let removable = (1..bases.len()).rev().find(|&index| {
                    !previous.is_some_and(|b| b.hash == bases[index].hash)
                        && !protected.iter().any(|b| b.hash == bases[index].hash)
                });
                let Some(index) = removable else { return old.clone() };
                bases.remove(index);
            }
            Arc::new(bases)
        });
    }

    /// Publishes at most one retained, committed revision per active message.
    pub(crate) fn advertise(&self, receipt: &SyncReceipt, clock: &mut Value) {
        let recent = self.recent.load();
        let mut seen = std::collections::BTreeSet::new();
        let hashes = recent
            .iter()
            .filter(|b| {
                b.received
                    && b.active
                    && receipt.containsSequence(&b.origin, b.sequence)
                    && seen.insert((&b.origin, &b.entity))
            })
            .take(MAX_ADVERTISED)
            .map(|b| &b.hash)
            .collect::<Vec<_>>();
        if !hashes.is_empty() {
            clock["chatMessageBases"] = json!(hashes);
        }
    }

    /// Pins matching local revisions for the duration of one peer export page.
    pub(crate) fn peerBases(&self, clock: &Value) -> Vec<Base> {
        let recent = self.recent.load();
        clock["chatMessageBases"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_ADVERTISED)
            .filter_map(|hash| recent.iter().find(|b| hash == &b.hash).cloned())
            .collect()
    }

    /// Sends unchanged rows as null and pure text appends as strings at the same position.
    pub(crate) fn export(
        &self,
        mut op: SyncOperation,
        receipt: &SyncReceipt,
        bases: &[Base],
    ) -> Result<SyncOperation, String> {
        if !assistantMessage(&op) {
            return Ok(op);
        }
        let base =
            bases.iter().find(|b| matchesMessage(b, &op) && receipt.containsSequence(&b.origin, b.sequence));
        let streaming = op.payload["messageRows"][0]["completedAt"] == 0;
        if !streaming && base.is_none() {
            return Ok(op);
        }
        op.payload.sort_all_objects();
        let hash = digest(&op)?;
        if streaming {
            self.remember(&op, hash.clone(), false, bases);
        }
        let Some(base) = base else { return Ok(op) };
        let parts = op.payload["partRows"].as_array_mut().ok_or("Missing assistant message parts")?;
        let mut changed = false;
        for (part, previous) in parts.iter_mut().zip(base.parts.iter()) {
            let previous = &previous.row;
            if part == previous {
                *part = Value::Null;
                changed = true;
            } else if let (Some(text), Some(before)) =
                (part["content"].as_str(), previous["content"].as_str())
            {
                if let Some(append) = text.strip_prefix(before) {
                    if part.as_object().is_some_and(|fields| {
                        fields.len() == previous.as_object().map_or(0, |v| v.len())
                            && fields
                                .iter()
                                .all(|(key, value)| key == "content" || previous.get(key) == Some(value))
                    }) {
                        *part = Value::String(append.into());
                        changed = true;
                    }
                }
            }
        }
        if changed {
            op.payload["partDelta"] = json!({"base":base.hash,"hash":hash});
        }
        Ok(op)
    }

    /// Restores and verifies the complete original before journaling, receipt or notification.
    pub(crate) fn restore(&self, mut op: SyncOperation) -> Result<SyncOperation, String> {
        let delta = op.payload.as_object_mut().and_then(|payload| payload.remove("partDelta"));
        if assistantMessage(&op) {
            op.payload.sort_all_objects();
        }
        let Some(delta) = delta else {
            return Ok(op);
        };
        if !assistantMessage(&op) {
            return Err("Unexpected chat part delta".into());
        }
        let recent = self.recent.load();
        let base = recent
            .iter()
            .find(|b| b.received && delta["base"] == b.hash && matchesMessage(b, &op))
            .ok_or("Chat message base is no longer available")?;
        let parts = op.payload["partRows"].as_array_mut().ok_or("Missing chat part delta rows")?;
        for (index, part) in parts.iter_mut().enumerate() {
            if part.is_object() {
                continue;
            }
            let previous = &base.parts.get(index).ok_or("Missing chat part base")?.row;
            if part.is_null() {
                *part = previous.clone();
            } else {
                let append = part.as_str().ok_or("Invalid chat part append")?;
                let mut row = previous.clone();
                let Value::String(text) = &mut row["content"] else {
                    return Err("Invalid chat part text".into());
                };
                text.push_str(append);
                *part = row;
            }
        }
        if delta["hash"] != digest(&op)? {
            return Err("Chat message delta digest mismatch".into());
        }
        Ok(op)
    }

    /// Only revisions accepted by the SQL owner can be offered to another replica.
    pub(crate) fn committed<'a>(&self, operations: impl Iterator<Item = &'a SyncOperation>) {
        for op in operations.filter(|op| assistantMessage(op)) {
            if op.payload["messageRows"][0]["completedAt"] == 0 {
                self.remember(op, digest(op).expect("JSON operation is serializable"), true, &[]);
            } else if self.recent.load().iter().any(|b| matchesMessage(b, op) && b.received && b.active) {
                // A completion closes advertisements but in-flight repeats still need their base.
                self.recent.rcu(|old| {
                    let mut bases = Vec::clone(old);
                    for base in bases.iter_mut().filter(|b| matchesMessage(b, op)) {
                        base.active = false;
                    }
                    bases
                });
            }
        }
    }
}
