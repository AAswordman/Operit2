use crate::SqliteStore::{SqliteStore, SqliteStoreError, SqliteTransaction};
use arc_swap::{ArcSwap, Guard};
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Tracks active generations and exclusive idle operations for one database.
#[derive(Default)]
pub(crate) struct ChatExecutionLeases {
    state: ArcSwap<ChatExecutionLeaseState>,
}

#[derive(Clone, Default)]
struct ChatExecutionLeaseState {
    nextId: u64,
    active: BTreeMap<String, ActiveExecution>,
    settling: BTreeMap<(String, u64), ActiveExecution>,
    operation: Option<DatabaseOperation>,
}

/// Online snapshots allow conversations, while replacement and maintenance require an idle database.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DatabaseOperation {
    Backup,
    Idle,
}

/// Identifies one running generation and the exact message revisions it protects.
#[derive(Clone)]
struct ActiveExecution {
    id: u64,
    dirtyRevisions: BTreeSet<(i64, i32)>,
}

impl ChatExecutionLeases {
    /// Publishes a replayable edit and returns the result from the winning snapshot.
    fn edit<T>(
        &self,
        mut edit: impl FnMut(&mut ChatExecutionLeaseState) -> Result<T, SqliteStoreError>,
    ) -> Result<T, SqliteStoreError> {
        let mut previous = self.state.load_full();
        loop {
            let mut next = (*previous).clone();
            let result = edit(&mut next)?;
            let current = self.state.compare_and_swap(&previous, Arc::new(next));
            if Arc::ptr_eq(&previous, &current) {
                return Ok(result);
            }
            previous = Guard::into_inner(current);
        }
    }

    /// Rejects admission while an idle operation or another generation owns the conversation.
    pub(crate) fn checkAdmission(&self, chatId: &str) -> Result<(), SqliteStoreError> {
        self.state.load().checkAdmission(chatId)
    }

    /// Publishes a validated conversation's new generation while the database record is current.
    pub(crate) fn admit(self: &Arc<Self>, chatId: &str) -> Result<ChatExecutionLease, SqliteStoreError> {
        let id = self.edit(|state| {
            state.checkAdmission(chatId)?;
            let id = state.nextId.checked_add(1).ok_or_else(|| {
                SqliteStoreError::Message("Chat execution lease id overflow".into())
            })?;
            state.nextId = id;
            state.active.insert(chatId.to_string(), ActiveExecution {
                id,
                dirtyRevisions: BTreeSet::new(),
            });
            Ok(id)
        })?;
        Ok(ChatExecutionLease {
            inner: Arc::new(ExecutionLeaseOwner { leases: self.clone(), chatId: chatId.to_string(), id }),
        })
    }

    /// Excludes database replacement during a snapshot while allowing chat admission.
    pub(crate) fn reserve(&self, operation: DatabaseOperation) -> Result<DatabaseReservation<'_>, SqliteStoreError> {
        self.edit(|state| {
            if operation == DatabaseOperation::Idle && (!state.active.is_empty() || !state.settling.is_empty()) {
                return Err(SqliteStoreError::Message("Stop running conversations before restoring a chat snapshot".into()));
            }
            if state.operation.is_some() {
                return Err(SqliteStoreError::Message("A chat database backup or idle operation is already running".into()));
            }
            state.operation = Some(operation);
            Ok(())
        })?;
        Ok(DatabaseReservation(self))
    }
}

impl ChatExecutionLeaseState {
    /// Checks whether this snapshot can admit the given conversation.
    fn checkAdmission(&self, chatId: &str) -> Result<(), SqliteStoreError> {
        if self.active.contains_key(chatId) {
            return Err(SqliteStoreError::Message(format!("Conversation is executing: {chatId}")));
        }
        if self.operation == Some(DatabaseOperation::Idle) {
            return Err(SqliteStoreError::Message("Chat database is reserved for an idle operation".into()));
        }
        Ok(())
    }
}

/// Releases the operation on success, error and unwinding.
pub(crate) struct DatabaseReservation<'a>(&'a ChatExecutionLeases);

impl Drop for DatabaseReservation<'_> {
    /// Clears only the reservation this guard owns.
    fn drop(&mut self) {
        self.0.state.rcu(|state| ChatExecutionLeaseState { operation: None, ..(**state).clone() });
    }
}

/// Shares one idempotently releasable lease across the awaited request and streaming completion lifecycle.
#[derive(Clone)]
pub struct ChatExecutionLease {
    inner: Arc<ExecutionLeaseOwner>,
}

/// Releases only its own generation when the last request or runtime owner disappears.
struct ExecutionLeaseOwner {
    leases: Arc<ChatExecutionLeases>,
    chatId: String,
    id: u64,
}

impl std::fmt::Debug for ChatExecutionLease {
    /// Formats generic lease identity without exposing stored extension values.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChatExecutionLease")
            .field("chatId", &self.inner.chatId)
            .field("id", &self.inner.id)
            .finish()
    }
}

impl ExecutionLeaseOwner {
    /// Removes only this generation and never clears a newer execution lease for the same conversation.
    fn release(&self) {
        self.leases.state.rcu(|state| {
            let key = (self.chatId.clone(), self.id);
            let active = state.active.get(&self.chatId).is_some_and(|execution| execution.id == self.id);
            if !active && !state.settling.contains_key(&key) { return state.clone(); }
            let mut next = (**state).clone();
            if active { next.active.remove(&self.chatId); }
            next.settling.remove(&key);
            Arc::new(next)
        });
    }
}

impl Drop for ExecutionLeaseOwner {
    /// Guarantees failed requests and cancelled futures release their generation ownership.
    fn drop(&mut self) {
        self.release();
    }
}

impl ChatExecutionLease {
    /// Give up the foreground slot while still protecting the old, exact
    /// revisions. The original collector owns the lease until its final commit.
    pub fn settleMossTurn(&self) -> Result<(), SqliteStoreError> {
        let key = &self.inner.chatId;
        self.inner.leases.edit(|state| {
            if key != crate::repository::ChatHistoryManager::MOSS_CHAT_ID
                || !state.active.get(key).is_some_and(|execution| execution.id == self.inner.id)
            {
                return Err(SqliteStoreError::Message("Only the active Moss turn can yield the foreground".into()));
            }
            let execution = state.active.remove(key).expect("validated in this generation");
            state.settling.insert((key.clone(), self.inner.id), execution);
            Ok(())
        })
    }

    /// Publishes admission state before a new turn can claim the conversation.
    pub fn whileActive(&self, publish: impl FnOnce()) {
        let current = self.inner.leases.state.load();
        if current.active.get(&self.inner.chatId)
            .is_some_and(|execution| execution.id == self.inner.id) {
            publish();
        }
    }

    /// Arms cleanup for awaited request failures until ownership is handed to the streaming runtime.
    pub fn requestGuard(&self) -> ChatExecutionRequestGuard {
        ChatExecutionRequestGuard {
            lease: Some(self.clone()),
        }
    }

    /// Freezes one exact revision snapshot until this generation finishes or is cancelled.
    pub fn protectRevision(
        &self,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> Result<(), SqliteStoreError> {
        if variantIndex < 0 {
            return Err(SqliteStoreError::Message(
                "Dirty revision index must be nonnegative".to_string(),
            ));
        }
        self.inner.leases.edit(|state| {
            // Settling turns retain their existing revisions until release.
            // Only the foreground generation may claim another revision.
            let execution = state.active.get_mut(&self.inner.chatId)
                .filter(|execution| execution.id == self.inner.id)
                .ok_or_else(|| SqliteStoreError::Message("Chat execution lease is no longer active".into()))?;
            execution.dirtyRevisions.insert((messageTimestamp, variantIndex));
            Ok(())
        })
    }

    /// Ends this execution explicitly while allowing stale callback clones to drop safely.
    pub fn release(&self) -> Result<(), SqliteStoreError> {
        self.inner.release();
        Ok(())
    }
}

impl SqliteStore {
    /// Keeps a database-wide restore exclusive with execution admission and maintenance.
    pub fn withIdleConversations<T>(&self, action: impl FnOnce() -> Result<T, SqliteStoreError>) -> Result<T, SqliteStoreError> {
        let _reservation = self.executionLeases.reserve(DatabaseOperation::Idle)?;
        action()
    }

    /// Checks protection inside the write transaction so later reads see any mutation already admitted.
    pub(crate) fn withPluginExtensionMutation<T>(
        &self,
        target: &PluginExtensionTarget,
        action: impl FnOnce(&mut SqliteTransaction<'_>) -> Result<T, SqliteStoreError>,
    ) -> Result<T, SqliteStoreError> {
        self.transaction(|transaction| {
            if let PluginExtensionTarget::Message { chatId, messageTimestamp, variantIndex } = target {
                let state = self.executionLeases.state.load();
                if state.active.get(chatId).into_iter().chain(
                    state.settling.iter().filter(|((key, _), _)| key == chatId).map(|(_, value)| value)
                ).any(|execution| {
                    execution.dirtyRevisions.contains(&(*messageTimestamp, *variantIndex))
                }) {
                    return Err(SqliteStoreError::Message(format!("Cannot mutate a dirty message revision: {target:?}")));
                }
            }
            action(transaction)
        })
    }
}

/// Releases execution protection on every early error even when a runtime clone retains the lease.
pub struct ChatExecutionRequestGuard {
    lease: Option<ChatExecutionLease>,
}

impl ChatExecutionRequestGuard {
    /// Transfers successful request ownership to the already-installed streaming runtime.
    pub fn handoff(&mut self) {
        self.lease = None;
    }
}

impl Drop for ChatExecutionRequestGuard {
    /// Releases a failed or cancelled awaited request without unlocking any newer generation.
    fn drop(&mut self) {
        if let Some(lease) = self.lease.take() {
            lease.inner.release();
        }
    }
}
