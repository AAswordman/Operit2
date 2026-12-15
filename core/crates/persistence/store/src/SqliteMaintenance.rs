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
