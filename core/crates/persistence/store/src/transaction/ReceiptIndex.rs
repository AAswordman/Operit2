//! Exact local receipt intervals. Moving an original to the compaction ledger preserves its identity.
use operit_host_api::{HostResult, RuntimeSqliteTransaction};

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
    // Existing coverage for other authors is independent of this commit.
    for origin in sealed.ranges.keys().cloned().collect::<Vec<_>>() {
        for row in tx.query("SELECT first,last FROM _operit_initialization_coverage_ranges WHERE origin=?1 ORDER BY first",
            vec![Text(origin.clone())])? {
            sealed.observeRange(&origin, row.valueAt(0)?.asI64()?, row.valueAt(1)?.asI64()?);
        }
        tx.execute("DELETE FROM _operit_initialization_coverage_ranges WHERE origin=?1", vec![Text(origin.clone())])?;
        for batch in sealed.ranges[&origin].chunks(300) {
            let mut params = vec![Text(origin.clone())];
            params.extend(batch.iter().flat_map(|[first,last]| [Integer(*first), Integer(*last)]));
            tx.execute(&format!("INSERT INTO _operit_initialization_coverage_ranges VALUES {}",
                vec!["(?1,?,?)"; batch.len()].join(",")), params)?;
        }
    }
    Ok(())
}

/// Seeks each page using the range table's complete primary key.
#[cfg(feature = "full")]
pub(super) fn visit_ranges(
    tx: &mut dyn RuntimeSqliteTransaction, table: &str,
    mut visit: impl FnMut(&str, i64, i64) -> HostResult<()>,
) -> HostResult<()> {
    use operit_host_api::SqliteValue::{Integer, Text};
    let first_page = format!("SELECT origin,first,last FROM {table} ORDER BY origin,first LIMIT {PAGE}");
    let next_page = format!("SELECT origin,first,last FROM {table}
        WHERE (origin,first)>(?1,?2) ORDER BY origin,first LIMIT {PAGE}");
    let mut cursor: Option<(String, i64)> = None;
    loop {
        let rows = match cursor.take() {
            Some((origin, first)) => tx.query(&next_page, vec![Text(origin), Integer(first)])?,
            None => tx.query(&first_page, vec![])?,
        };
        let count = rows.len();
        for row in rows {
            let origin = row.valueAt(0)?.asString()?;
            let first = row.valueAt(1)?.asI64()?;
            visit(&origin, first, row.valueAt(2)?.asI64()?)?;
            cursor = Some((origin, first));
        }
        if count < PAGE { return Ok(()); }
    }
}

/// Seeks the ID index, retaining the number of equal IDs already visited at the page boundary.
/// The selected columns order distinct rows with the same ID at the page boundary.
#[cfg(feature = "full")]
pub(super) fn visit_ids(
    tx: &mut dyn RuntimeSqliteTransaction, table: &str, columns: &str,
    mut visit: impl FnMut(&str, &operit_host_api::SqliteRow) -> HostResult<()>,
) -> HostResult<()> {
    use operit_host_api::SqliteValue::{Integer, Text};
    let first_page = format!("SELECT {columns} FROM {table} ORDER BY {columns} LIMIT {PAGE}");
    let next_page = format!("SELECT {columns} FROM {table}
        WHERE id>=?1 ORDER BY {columns} LIMIT {PAGE} OFFSET ?2");
    let mut cursor: Option<(String, i64)> = None;
    loop {
        let rows = match &cursor {
            Some((id, seen)) => tx.query(&next_page, vec![Text(id.clone()), Integer(*seen)])?,
            None => tx.query(&first_page, vec![])?,
        };
        let count = rows.len();
        for row in rows {
            let id = row.valueAt(0)?.asString()?;
            visit(&id, &row)?;
            cursor = match cursor {
                Some((previous, seen)) if previous == id => Some((id, seen + 1)),
                _ => Some((id, 1)),
            };
        }
        if count < PAGE { return Ok(()); }
    }
}

#[cfg(feature = "full")]
const PAGE: usize = 512;

/// Read the entire receipt on the host queue with one cancellation-safe read snapshot.
#[cfg(feature = "full")]
pub(crate) async fn read(store: &crate::SqliteStore::SqliteStore) -> Result<crate::SyncOperationStore::SyncReceipt, crate::SqliteStore::SqliteStoreError> {
    use crate::SyncOperationStore::SyncReceipt;
    store.runConnection("sqlite.receipt", |connection| {
        let mut tx = connection.beginReadTransaction()?;
        let mut receipt = SyncReceipt::default();
        let mut observe = |key: &str, first, last| {
            if first == 0 { super::compaction::observe_id(&mut receipt, key); }
            else { receipt.observeRange(key, first, last); }
            Ok(())
        };
        visit_ranges(tx.as_mut(), "_operit_receipt_ranges", &mut observe)?;
        visit_ids(tx.as_mut(), "_operit_receipt_exceptions", "id,origin,sequence", |_, row| {
            let sequence = row.valueAt(2)?.asI64()?;
            observe(&row.valueAt(1)?.asString()?, sequence, sequence)
        })?;
        for row in tx.query("SELECT origin,sequence FROM _operit_transaction_initialization WHERE id=1", vec![])? {
            let sequence = row.valueAt(1)?.asI64()?;
            observe(&row.valueAt(0)?.asString()?, sequence, sequence)?;
        }
        super::compaction::visit_coverage(tx.as_mut(), observe)?;
        tx.rollback()?;
        Ok(receipt)
    }).await
}
