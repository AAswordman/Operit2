//! Page reclamation shared by the transaction journal and the chat database.
use operit_host_api::{HostResult, RuntimeSqliteConnection};

/// New files can opt in before their first table. Existing NONE files need a pointer-map rebuild.
pub(crate) fn enable_incremental(db: &mut dyn RuntimeSqliteConnection) -> HostResult<()> {
    db.executeBatch("PRAGMA auto_vacuum=INCREMENTAL;")?;
    if db.query("PRAGMA auto_vacuum", vec![])?[0].valueAt(0)?.asI64()? == 0 {
        db.executeBatch("VACUUM")?;
    }
    Ok(())
}

/// Defer legacy rebuilds until there is space to release; subsequent passes return at most four MiB.
pub(crate) fn reclaim(db: &mut dyn RuntimeSqliteConnection) -> HostResult<()> {
    let free = db.query("PRAGMA freelist_count", vec![])?[0].valueAt(0)?.asI64()?;
    let page_size = db.query("PRAGMA page_size", vec![])?[0].valueAt(0)?.asI64()?;
    if free * page_size < 256 * 1024 { return Ok(()); }
    if db.query("PRAGMA auto_vacuum", vec![])?[0].valueAt(0)?.asI64()? != 2 {
        enable_incremental(db)?;
    }
    // SQLite yields one row per returned page. Executing only the first step leaks the rest of the budget.
    let pages = (4 * 1024 * 1024 / page_size).max(1);
    db.visitRows(&format!("PRAGMA incremental_vacuum({pages})"), vec![], &mut |_| Ok(()))?;
    Ok(())
}

/// Delete only retired chat bodies. Keep the parent and its durable queue entry until
/// every child table is empty, even when one snapshot spans multiple idle passes.
#[cfg(feature = "full")]
fn remove_chat_rows(tx: &mut dyn operit_host_api::RuntimeSqliteTransaction) -> HostResult<()> {
    const HEAD: &str = "SELECT opId FROM _operit_chat_reclaim ORDER BY rowid LIMIT 128";
    let removed = tx.execute(&format!("DELETE FROM sync_sql_state_parts WHERE rowid IN (
        SELECT p.rowid FROM ({HEAD}) q CROSS JOIN sync_sql_part_sets s ON s.opId=q.opId
        CROSS JOIN sync_sql_state_parts p ON p.setId=s.setId LIMIT 1024)"), vec![])?;
    let mut remaining = 1024usize - removed;
    if remaining == 0 { return Ok(()); }
    for table in ["sync_sql_message_part_rows", "sync_sql_message_variant_rows",
                  "sync_sql_message_rows", "sync_sql_chat_rows", "sync_sql_deletions"] {
        // Drive indexed lookups from the queue even when most of the journal is live.
        let sql = format!("DELETE FROM {table} WHERE rowid IN (
            SELECT d.rowid FROM ({HEAD}) q CROSS JOIN {table} d ON d.opId=q.opId LIMIT {remaining})");
        remaining -= tx.execute(&sql, vec![])?;
        if remaining == 0 { return Ok(()); }
    }
    tx.execute(&format!("DELETE FROM sync_sql_operations WHERE opId IN ({HEAD})"), vec![])?;
    Ok(())
}

/// One committed slice is independently restartable. Page vacuum runs on a separate pass.
#[cfg(feature = "full")]
pub(crate) fn reclaim_chat_batch(db: &mut dyn RuntimeSqliteConnection) -> Result<bool, crate::SqliteStore::SqliteStoreError> {
    use crate::SqliteStore::SqliteTransaction;
    if db.query("SELECT 1 FROM _operit_chat_reclaim LIMIT 1", vec![])?.is_empty() { return Ok(false); }
    SqliteTransaction::run(db, |tx| Ok(remove_chat_rows(tx.raw())?))?;
    Ok(true)
}
