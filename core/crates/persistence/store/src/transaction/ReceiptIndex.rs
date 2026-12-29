//! Exact local receipt intervals. Moving an original to the compaction ledger preserves its identity.
use operit_host_api::{HostResult, RuntimeSqliteTransaction};

pub(super) const RANGES: &str = "SELECT origin,first,last FROM _operit_receipt_ranges ORDER BY origin,first";

/// Index the union once, then merge and split intervals in the original writer's transaction.
/// Only fixed store schema identifiers are supplied by the three callers.
pub(crate) fn install(tx: &mut dyn RuntimeSqliteTransaction, table: &str, origin: &str, id: Option<&str>) -> HostResult<()> {
    if !tx.query("SELECT 1 FROM sqlite_master WHERE type='table' AND name='_operit_receipt_ranges'", vec![])?.is_empty() {
        return Ok(());
    }
    tx.execute("CREATE TABLE _operit_receipt_ranges(origin TEXT NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL,
        PRIMARY KEY(origin,first)) WITHOUT ROWID", vec![])?;
    tx.execute("CREATE INDEX _operit_receipt_end ON _operit_receipt_ranges(origin,last)", vec![])?;
    let mut sources = Vec::new();
    let mut exceptions = Vec::new();
    for (name, author, key) in [(table, origin, id), ("_operit_compacted", "origin", Some("id"))] {
        // A noncanonical ID must remain verbatim in snapshot coverage. Journal receipts only need sequences.
        let irregular = |prefix: &str| match key {
            Some(key) if table != "originals" => format!("{prefix}{key} <> {prefix}{author} || ':' || {prefix}sequence OR {prefix}sequence <= 0"),
            _ => "0".into(),
        };
        let predicate = irregular("");
        if let Some(key) = key.filter(|_| table != "originals") {
            tx.execute(&format!("CREATE INDEX _operit_irregular_{name} ON {name}({key}) WHERE {predicate}"), vec![])?;
            exceptions.push(format!("SELECT {key} AS id,{author} AS origin,sequence FROM {name} WHERE {predicate}"));
        }
        sources.push(format!("SELECT {author} AS origin,sequence FROM {name} WHERE NOT ({predicate})"));
        let new = format!("NEW.{author}");
        let old = format!("OLD.{author}");
        tx.execute(&format!("CREATE TRIGGER _operit_receipt_add_{name} AFTER INSERT ON {name}
            WHEN NOT ({}) AND NOT EXISTS (SELECT 1 FROM _operit_receipt_ranges
                WHERE origin={new} AND first<=NEW.sequence AND last>=NEW.sequence)
            BEGIN
                INSERT INTO _operit_receipt_ranges VALUES({new},
                    COALESCE((SELECT first FROM _operit_receipt_ranges WHERE origin={new} AND last=NEW.sequence-1),NEW.sequence),
                    COALESCE((SELECT last FROM _operit_receipt_ranges WHERE origin={new} AND first=NEW.sequence+1),NEW.sequence))
                ON CONFLICT(origin,first) DO UPDATE SET last=excluded.last;
                DELETE FROM _operit_receipt_ranges WHERE origin={new} AND first=NEW.sequence+1;
            END", irregular("NEW.")), vec![])?;
        tx.execute(&format!("CREATE TRIGGER _operit_receipt_remove_{name} AFTER DELETE ON {name}
            WHEN NOT ({}) AND NOT EXISTS (SELECT 1 FROM _operit_receipt_sources WHERE origin={old} AND sequence=OLD.sequence)
            BEGIN
                INSERT INTO _operit_receipt_ranges SELECT origin,OLD.sequence+1,last FROM _operit_receipt_ranges
                    WHERE origin={old} AND first<=OLD.sequence AND last>OLD.sequence;
                DELETE FROM _operit_receipt_ranges WHERE origin={old} AND first=OLD.sequence;
                UPDATE _operit_receipt_ranges SET last=OLD.sequence-1
                    WHERE origin={old} AND first<OLD.sequence AND last>=OLD.sequence;
            END", irregular("OLD.")), vec![])?;
    }
    tx.execute(&format!("CREATE VIEW _operit_receipt_sources AS {}", sources.join(" UNION ALL ")), vec![])?;
    if !exceptions.is_empty() {
        tx.execute(&format!("CREATE VIEW _operit_receipt_exceptions AS {}", exceptions.join(" UNION ALL ")), vec![])?;
    }
    // Consecutive sequences share the same difference from their dense rank, even across duplicate sources.
    tx.execute("INSERT INTO _operit_receipt_ranges SELECT origin,min(sequence),max(sequence) FROM (
        SELECT origin,sequence,sequence-dense_rank() OVER (PARTITION BY origin ORDER BY sequence) AS run
        FROM _operit_receipt_sources) GROUP BY origin,run", vec![])?;
    if table == "originals" {
        let mut sealed = crate::SyncOperationStore::SyncReceipt::default();
        tx.visitRows("SELECT id FROM _operit_initialization_coverage", vec![], &mut |row| {
            super::compaction::observe_id(&mut sealed, &row.valueAt(0)?.asString()?);
            Ok(())
        })?;
        extend_journal_coverage(tx, sealed)?;
    }
    Ok(())
}

/// Journal replay needs exact preference IDs. Merge their receipt ranges only when sealing new IDs.
pub(super) fn extend_journal_coverage(tx: &mut dyn RuntimeSqliteTransaction, mut sealed: crate::SyncOperationStore::SyncReceipt) -> HostResult<()> {
    use operit_host_api::SqliteValue::{Integer, Text};
    if sealed.ranges.is_empty() { return Ok(()); }
    tx.visitRows("SELECT origin,first,last FROM _operit_initialization_coverage_ranges", vec![], &mut |row| {
        sealed.observeRange(&row.valueAt(0)?.asString()?, row.valueAt(1)?.asI64()?, row.valueAt(2)?.asI64()?);
        Ok(())
    })?;
    tx.execute("DELETE FROM _operit_initialization_coverage_ranges", vec![])?;
    for (origin, ranges) in sealed.ranges {
        for [first, last] in ranges {
            tx.execute("INSERT INTO _operit_initialization_coverage_ranges VALUES(?1,?2,?3)",
                vec![Text(origin.clone()), Integer(first), Integer(last)])?;
        }
    }
    Ok(())
}

/// Read the intervals and the initialization in the same SQLite snapshot.
#[cfg(feature = "full")]
pub(crate) fn read(store: &crate::SqliteStore::SqliteStore) -> Result<crate::SyncOperationStore::SyncReceipt, crate::SqliteStore::SqliteStoreError> {
    use crate::SyncOperationStore::SyncReceipt;
    let mut receipt = SyncReceipt::default();
    store.visitRows("SELECT origin,first,last FROM _operit_receipt_ranges
        UNION ALL SELECT origin,sequence,sequence FROM _operit_receipt_exceptions
        UNION ALL SELECT origin,sequence,sequence FROM _operit_transaction_initialization
        UNION ALL SELECT origin,first,last FROM _operit_initialization_coverage_ranges
        UNION ALL SELECT id,0,0 FROM _operit_initialization_coverage", vec![], &mut |row| {
        let origin = row.valueAt(0)?.asString()?;
        let first = row.valueAt(1)?.asI64()?;
        if first == 0 { super::compaction::observe_id(&mut receipt, &origin); }
        else { receipt.observeRange(&origin, first, row.valueAt(2)?.asI64()?); }
        Ok(())
    })?;
    Ok(receipt)
}
