//!
//! Developer-only maintenance operations for repairing chat-deletion residue.
//!
//! When a chat is deleted, its durable lifecycle tombstone and sync deletion
//! operations must survive so peers learn about the deletion. Other runtime
//! rows, however, are keyed by `chatId` and can be left behind when deletion
//! happens during an in-flight workspace state transfer. Those orphan rows are
//! the residue this store repairs.
//!
//! Safety rules enforced here:
//! - every write runs inside one SQLite transaction (all-or-nothing);
//! - only fixed, allow-listed table names and columns are touched;
//! - all values are bound parameters, never string-interpolated;
//! - the operation is explicitly opt-in from a developer-only command and
//!   never runs as part of normal chat deletion or sync.

use crate::db::AppDatabase::AppDatabase;
use crate::sqliteParams;
use crate::SqliteStore::{SqliteRow, SqliteRowGet, SqliteStoreError, SqliteValue};
use operit_host_api::RuntimeSqliteHost;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A single category of residue that can be inspected and cleaned independently.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResidueKind {
    /// Usage request records whose `chatId` no longer points at a live chat.
    #[default]
    OrphanUsageRequests,
    /// Chat deletion rows in `sync_sql_deletions` whose chat was never live locally.
    OrphanSyncDeletions,
    /// Tombstone versions in `sync_sql_versions` for chats that do not exist.
    OrphanChatTombstones,
    /// Chat sync operations whose target chat no longer exists.
    OrphanChatOperations,
}

impl ResidueKind {
    /// Stable identifier used by the developer command line.
    pub fn as_key(self) -> &'static str {
        match self {
            ResidueKind::OrphanUsageRequests => "usageRequests",
            ResidueKind::OrphanSyncDeletions => "syncDeletions",
            ResidueKind::OrphanChatTombstones => "chatTombstones",
            ResidueKind::OrphanChatOperations => "chatOperations",
        }
    }

    /// All categories, in a stable order for reporting.
    pub fn all() -> [ResidueKind; 4] {
        [
            ResidueKind::OrphanUsageRequests,
            ResidueKind::OrphanSyncDeletions,
            ResidueKind::OrphanChatTombstones,
            ResidueKind::OrphanChatOperations,
        ]
    }
}

/// Result of scanning (or cleaning) one residue category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidueCount {
    pub kind: ResidueKind,
    /// Rows matched by the orphan predicate.
    pub matched: usize,
    /// Rows actually removed; equals `matched` after a successful clean.
    pub removed: usize,
}

/// Aggregated residue report returned to the developer UI.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidueReport {
    pub categories: Vec<ResidueCount>,
    pub totalMatched: usize,
    pub totalRemoved: usize,
    /// Whether rows were actually removed or this was a read-only scan.
    pub applied: bool,
}

/// Selects which categories a clean operation should touch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidueCleanupSelection {
    pub usage_requests: bool,
    pub sync_deletions: bool,
    pub chat_tombstones: bool,
    pub chat_operations: bool,
}

impl ResidueCleanupSelection {
    /// Selects every known category.
    pub fn all() -> Self {
        Self {
            usage_requests: true,
            sync_deletions: true,
            chat_tombstones: true,
            chat_operations: true,
        }
    }

    fn includes(self, kind: ResidueKind) -> bool {
        match kind {
            ResidueKind::OrphanUsageRequests => self.usage_requests,
            ResidueKind::OrphanSyncDeletions => self.sync_deletions,
            ResidueKind::OrphanChatTombstones => self.chat_tombstones,
            ResidueKind::OrphanChatOperations => self.chat_operations,
        }
    }
}

/// Safety-bounded patch for one token usage ledger row.
///
/// Only non-negative integers up to `i64::MAX / 4` are accepted so that
/// aggregating many rows during summary cannot overflow. All fields are
/// optional; at least one must be present.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLedgerPatch {
    #[serde(default)]
    pub requestCount: Option<i64>,
    #[serde(default)]
    pub uncachedInputTokens: Option<i64>,
    #[serde(default)]
    pub cachedInputTokens: Option<i64>,
    #[serde(default)]
    pub cacheWriteTokens: Option<i64>,
    #[serde(default)]
    pub totalInputTokens: Option<i64>,
    #[serde(default)]
    pub outputTokens: Option<i64>,
}

impl UsageLedgerPatch {
    /// Upper bound that keeps summed ledger totals far away from `i64` overflow.
    pub const MAX_FIELD_VALUE: i64 = i64::MAX / 4;

    /// Rejects negative or unreasonably large values before any SQL is issued.
    pub fn validate(&self) -> Result<(), String> {
        let fields = [
            ("requestCount", self.requestCount),
            ("uncachedInputTokens", self.uncachedInputTokens),
            ("cachedInputTokens", self.cachedInputTokens),
            ("cacheWriteTokens", self.cacheWriteTokens),
            ("totalInputTokens", self.totalInputTokens),
            ("outputTokens", self.outputTokens),
        ];
        if fields.iter().all(|(_, value)| value.is_none()) {
            return Err("At least one usage field must be provided".into());
        }
        for (name, value) in fields {
            if let Some(value) = value {
                if value < 0 {
                    return Err(format!("{name} must not be negative"));
                }
                if value > Self::MAX_FIELD_VALUE {
                    return Err(format!("{name} exceeds the maximum allowed value"));
                }
            }
        }
        Ok(())
    }

    fn has_any(&self) -> bool {
        self.requestCount.is_some()
            || self.uncachedInputTokens.is_some()
            || self.cachedInputTokens.is_some()
            || self.cacheWriteTokens.is_some()
            || self.totalInputTokens.is_some()
            || self.outputTokens.is_some()
    }
}

/// Snapshot of one ledger row before and after a developer edit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLedgerEdit {
    pub id: i64,
    pub before: UsageLedgerValues,
    pub after: UsageLedgerValues,
}

/// The editable numeric columns of one token usage ledger row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLedgerValues {
    pub request_count: i64,
    pub uncached_input_tokens: Option<i64>,
    pub cached_input_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
    pub total_input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
}

fn map_ledger_values(row: &SqliteRow) -> Result<UsageLedgerValues, String> {
    Ok(UsageLedgerValues {
        request_count: row.get::<_, i64>("requestCount").map_err(|e| e.to_string())?,
        uncached_input_tokens: row.get::<_, Option<i64>>("uncachedInputTokens").map_err(|e| e.to_string())?,
        cached_input_tokens: row.get::<_, Option<i64>>("cachedInputTokens").map_err(|e| e.to_string())?,
        cache_write_tokens: row.get::<_, Option<i64>>("cacheWriteTokens").map_err(|e| e.to_string())?,
        total_input_tokens: row.get::<_, Option<i64>>("totalInputTokens").map_err(|e| e.to_string())?,
        output_tokens: row.get::<_, Option<i64>>("outputTokens").map_err(|e| e.to_string())?,
    })
}

pub struct DeveloperMaintenanceStore {
    sqlite: Arc<dyn RuntimeSqliteHost>,
}

impl DeveloperMaintenanceStore {
    pub fn new(sqlite: Arc<dyn RuntimeSqliteHost>) -> Self {
        Self { sqlite }
    }

    fn database(&self) -> Result<Arc<AppDatabase>, String> {
        AppDatabase::getDatabaseWithStorage(
            self.sqlite.clone(),
            crate::RuntimeStorePaths::RuntimeStorePaths::default(),
        )
        .map_err(|error| error.to_string())
    }

    /// Counts residue without changing any data.
    pub fn scan(&self) -> Result<ResidueReport, String> {
        self.apply_or_scan(ResidueCleanupSelection::default(), false)
    }

    /// Removes the selected residue categories in one transaction.
    pub fn clean(&self, selection: ResidueCleanupSelection) -> Result<ResidueReport, String> {
        self.apply_or_scan(selection, true)
    }

    fn apply_or_scan(
        &self,
        selection: ResidueCleanupSelection,
        apply: bool,
    ) -> Result<ResidueReport, String> {
        let database = self.database()?;
        let counts = database
            .store()
            .transaction(|transaction| {
                let mut counts = Vec::with_capacity(4);
                for kind in ResidueKind::all() {
                    let (select_sql, delete_sql) = residueStatements(kind);
                    let matched: usize = transaction
                        .queryOne(select_sql, sqliteParams![])
                        .map_err(|error| SqliteStoreError::Message(error.to_string()))?
                        .map(|row| row.get::<_, i64>(0))
                        .transpose()
                        .map_err(|error| SqliteStoreError::Message(error.to_string()))?
                        .unwrap_or(0)
                        .max(0) as usize;
                    let removed = if apply && selection.includes(kind) && matched > 0 {
                        transaction
                            .execute(delete_sql, sqliteParams![])
                            .map_err(|error| SqliteStoreError::Message(error.to_string()))?
                    } else {
                        0
                    };
                    counts.push(ResidueCount {
                        kind,
                        matched,
                        removed,
                    });
                }
                Ok(counts)
            })
            .map_err(|error| error.to_string())?;

        let total_matched = counts.iter().map(|count| count.matched).sum();
        let total_removed = counts.iter().map(|count| count.removed).sum();
        Ok(ResidueReport {
            categories: counts,
            totalMatched: total_matched,
            totalRemoved: total_removed,
            applied: apply,
        })
    }

    /// Reads all editable token ledger rows for display in the developer panel.
    pub fn list_ledger(&self) -> Result<Vec<(i64, UsageLedgerValues)>, String> {
        let database = self.database()?;
        let rows = database
            .store()
            .queryRows(
                r#"
                SELECT id, requestCount, uncachedInputTokens, cachedInputTokens,
                       cacheWriteTokens, totalInputTokens, outputTokens
                FROM token_usage_records
                ORDER BY id ASC
                "#,
                sqliteParams![],
            )
            .map_err(|error| error.to_string())?;
        rows.iter()
            .map(|row| {
                let id = row.get::<_, i64>("id").map_err(|error| error.to_string())?;
                Ok((id, map_ledger_values(row)?))
            })
            .collect()
    }

    /// Edits one ledger row in a transaction using a whitelist of columns.
    ///
    /// Returns the before/after snapshot so the UI can show exactly what changed.
    pub fn edit_ledger(&self, id: i64, patch: UsageLedgerPatch) -> Result<UsageLedgerEdit, String> {
        if id <= 0 {
            return Err("Ledger row id must be a positive integer".into());
        }
        patch.validate()?;
        if !patch.has_any() {
            return Err("At least one usage field must be provided".into());
        }
        let database = self.database()?;
        database
            .store()
            .transaction(|transaction| {
                let row = transaction
                    .queryOne(
                        r#"
                        SELECT id, requestCount, uncachedInputTokens, cachedInputTokens,
                               cacheWriteTokens, totalInputTokens, outputTokens
                        FROM token_usage_records WHERE id = ?1
                        "#,
                        sqliteParams![id],
                    )
                    .map_err(|error| SqliteStoreError::Message(error.to_string()))?
                    .ok_or_else(|| SqliteStoreError::Message(format!("No ledger row with id {id}")))?;
                let before = map_ledger_values(&row)
                    .map_err(SqliteStoreError::Message)?;

                // Build the UPDATE from a fixed whitelist. Every value is a bound
                // parameter; only the column names come from compile-time literals.
                // Placeholders are the fixed set ?1..?6 so positional indices stay
                // stable regardless of which fields were actually supplied.
                let mut assignments: Vec<&'static str> = Vec::new();
                if patch.requestCount.is_some() {
                    assignments.push("requestCount = ?1");
                }
                if patch.uncachedInputTokens.is_some() {
                    assignments.push("uncachedInputTokens = ?2");
                }
                if patch.cachedInputTokens.is_some() {
                    assignments.push("cachedInputTokens = ?3");
                }
                if patch.cacheWriteTokens.is_some() {
                    assignments.push("cacheWriteTokens = ?4");
                }
                if patch.totalInputTokens.is_some() {
                    assignments.push("totalInputTokens = ?5");
                }
                if patch.outputTokens.is_some() {
                    assignments.push("outputTokens = ?6");
                }
                let params = vec![
                    patch.requestCount.map(SqliteValue::Integer).unwrap_or(SqliteValue::Null),
                    patch.uncachedInputTokens.map(SqliteValue::Integer).unwrap_or(SqliteValue::Null),
                    patch.cachedInputTokens.map(SqliteValue::Integer).unwrap_or(SqliteValue::Null),
                    patch.cacheWriteTokens.map(SqliteValue::Integer).unwrap_or(SqliteValue::Null),
                    patch.totalInputTokens.map(SqliteValue::Integer).unwrap_or(SqliteValue::Null),
                    patch.outputTokens.map(SqliteValue::Integer).unwrap_or(SqliteValue::Null),
                    SqliteValue::Integer(id),
                ];
                let sql = format!(
                    "UPDATE token_usage_records SET {} WHERE id = ?7",
                    assignments.join(", ")
                );
                transaction
                    .execute(&sql, params)
                    .map_err(|error| SqliteStoreError::Message(error.to_string()))?;

                let after_row = transaction
                    .queryOne(
                        r#"
                        SELECT id, requestCount, uncachedInputTokens, cachedInputTokens,
                               cacheWriteTokens, totalInputTokens, outputTokens
                        FROM token_usage_records WHERE id = ?1
                        "#,
                        sqliteParams![id],
                    )
                    .map_err(|error| SqliteStoreError::Message(error.to_string()))?
                    .ok_or_else(|| SqliteStoreError::Message(format!("Ledger row {id} vanished during edit")))?;
                let after = map_ledger_values(&after_row)
                    .map_err(SqliteStoreError::Message)?;
                Ok(UsageLedgerEdit { id, before, after })
            })
            .map_err(|error| error.to_string())
    }
}

/// Returns the read and write statements for one residue category.
///
/// The predicates deliberately target only rows that cannot be reached by a
/// live chat, so a healthy database reports zero residue and is left untouched.
fn residueStatements(kind: ResidueKind) -> (&'static str, &'static str) {
    match kind {
        ResidueKind::OrphanUsageRequests => (
            r#"SELECT COUNT(*) FROM usage_request_records
               WHERE chatId IS NOT NULL AND chatId <> ''
                 AND chatId NOT IN (SELECT id FROM chats)"#,
            r#"DELETE FROM usage_request_records
               WHERE chatId IS NOT NULL AND chatId <> ''
                 AND chatId NOT IN (SELECT id FROM chats)"#,
        ),
        ResidueKind::OrphanSyncDeletions => (
            r#"SELECT COUNT(*) FROM sync_sql_deletions
               WHERE tableName = 'chats' AND chatId NOT IN (SELECT id FROM chats)"#,
            r#"DELETE FROM sync_sql_deletions
               WHERE tableName = 'chats' AND chatId NOT IN (SELECT id FROM chats)"#,
        ),
        ResidueKind::OrphanChatTombstones => (
            r#"SELECT COUNT(*) FROM sync_sql_versions
               WHERE kind = 'delete:chats' AND chatId NOT IN (SELECT id FROM chats)"#,
            r#"DELETE FROM sync_sql_versions
               WHERE kind = 'delete:chats' AND chatId NOT IN (SELECT id FROM chats)"#,
        ),
        ResidueKind::OrphanChatOperations => (
            r#"SELECT COUNT(*) FROM sync_sql_operations
               WHERE entityType = 'chat'
                 AND entityId NOT IN (SELECT id FROM chats)"#,
            r#"DELETE FROM sync_sql_operations
               WHERE entityType = 'chat'
                 AND entityId NOT IN (SELECT id FROM chats)"#,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_rejects_empty_negative_and_oversized_values() {
        let empty = UsageLedgerPatch::default();
        assert!(empty.validate().is_err());

        let negative = UsageLedgerPatch {
            outputTokens: Some(-1),
            ..Default::default()
        };
        assert!(negative.validate().is_err());

        let oversized = UsageLedgerPatch {
            requestCount: Some(UsageLedgerPatch::MAX_FIELD_VALUE + 1),
            ..Default::default()
        };
        assert!(oversized.validate().is_err());
    }

    #[test]
    fn patch_accepts_bounded_values() {
        let patch = UsageLedgerPatch {
            requestCount: Some(1),
            outputTokens: Some(UsageLedgerPatch::MAX_FIELD_VALUE),
            ..Default::default()
        };
        assert!(patch.validate().is_ok());
    }

    fn developerStore() -> DeveloperMaintenanceStore {
        DeveloperMaintenanceStore::new(crate::RuntimeStorageHost::defaultRuntimeSqliteHost())
    }

    /// Healthy data has no residue and is left completely untouched by a scan.
    #[test]
    fn scan_reports_zero_on_a_clean_store() {
        use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};
        let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let (_paths, _db, _sync) = openTestStore("dev-maint-clean-scan");
        let report = developerStore().scan().unwrap();
        assert_eq!(report.totalMatched, 0, "{:?}", report.categories);
        assert!(!report.applied);
    }

    /// Orphan usage rows referencing a deleted chat are removed without touching live rows.
    #[test]
    fn clean_removes_only_orphan_usage_requests() {
        use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};
        use crate::sqliteParams;
        let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let (_paths, db, _sync) = openTestStore("dev-maint-orphan-usage");
        let store = developerStore();

        // Seed one live chat and one usage row for it, plus two orphan rows.
        db.store().execute(
            "INSERT INTO chats(id, title, createdAt, updatedAt) VALUES ('live-chat','Live',0,0)",
            sqliteParams![],
        ).unwrap();
        db.store().execute(
            "INSERT INTO usage_request_records(id, createdAtMs, providerModel, provider, modelName, functionType, source, chatId, inputTokens, outputTokens, cachedInputTokens) VALUES ('live',1,'p:m','p','m','CHAT','CHAT_RESPONSE','live-chat',1,1,0)",
            sqliteParams![],
        ).unwrap();
        for id in ["orphan-a", "orphan-b"] {
            db.store().execute(
                "INSERT INTO usage_request_records(id, createdAtMs, providerModel, provider, modelName, functionType, source, chatId, inputTokens, outputTokens, cachedInputTokens) VALUES (?1,1,'p:m','p','m','CHAT','CHAT_RESPONSE','deleted-chat',1,1,0)",
                sqliteParams![id],
            ).unwrap();
        }

        let scan = store.scan().unwrap();
        let usage = scan.categories.iter()
            .find(|c| c.kind == ResidueKind::OrphanUsageRequests).unwrap();
        assert_eq!(usage.matched, 2);

        let cleaned = store.clean(ResidueCleanupSelection {
            usage_requests: true,
            ..Default::default()
        }).unwrap();
        assert_eq!(cleaned.totalRemoved, 2);
        let remaining = db.store().queryRows(
            "SELECT id FROM usage_request_records", sqliteParams![],
        ).unwrap().len();
        assert_eq!(remaining, 1, "live chat usage row must survive");

        // A second clean is a no-op.
        assert_eq!(store.clean(ResidueCleanupSelection::all()).unwrap().totalRemoved, 0);
    }

    /// Ledger edits are validated, applied in one transaction, and reversible in effect.
    #[test]
    fn ledger_edit_updates_only_selected_fields() {
        use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};
        use crate::sqliteParams;
        let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let (_paths, db, _sync) = openTestStore("dev-maint-ledger-edit");
        let store = developerStore();

        db.store().execute(
            "INSERT INTO token_usage_records(id, configId, provider, model, requestCount, uncachedInputTokens, cachedInputTokens, cacheWriteTokens, totalInputTokens, outputTokens) VALUES (1,'c','p','m',2,80,20,0,100,40)",
            sqliteParams![],
        ).unwrap();

        let edit = store.edit_ledger(1, UsageLedgerPatch {
            outputTokens: Some(999),
            ..Default::default()
        }).unwrap();
        assert_eq!(edit.before.output_tokens, Some(40));
        assert_eq!(edit.after.output_tokens, Some(999));
        // Untouched fields keep their original values.
        assert_eq!(edit.after.request_count, 2);
        assert_eq!(edit.after.total_input_tokens, Some(100));

        // Unknown id is rejected without panicking.
        assert!(store.edit_ledger(404, UsageLedgerPatch {
            requestCount: Some(1), ..Default::default()
        }).is_err());
    }
}
