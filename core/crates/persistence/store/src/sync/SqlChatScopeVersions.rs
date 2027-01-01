//! Business clocks travel with SQL snapshots, including empty scopes left by range deletions.
use super::*;
use crate::Transaction::Revision;

// Expand the deletion scopes once, not once per message. The comparison is
// written from the write's perspective in both the lookup and the dirty trigger.
macro_rules! deletion_scopes {
    ($(($write:literal, $delete:literal $(, $op:literal)?)),+ $(,)?) => {
        const DELETION_SCOPES: &[(&str, &str, &str)] = &[$(($write, $delete, concat!($($op)?))),+];
        const ACCEPTS_SQL: &str = concat!("SELECT createdAt,origin,sequence FROM sync_sql_versions
            WHERE chatId=?1 AND kind IN (?2,'delete:'||?2) AND timestamp=?3 AND variantIndex=?4 AND (?5 OR kind!=?2)",
            $(" UNION ALL SELECT createdAt,origin,sequence FROM sync_sql_versions WHERE ?2='", $write,
              "' AND chatId=?1 AND kind='", $delete, "'" $(, " AND ?3", $op, "timestamp")?),+);
    };
}
deletion_scopes! {
    ("messages", "delete:messages_for_chat"),
    ("message_variants", "delete:messages_for_chat"),
    ("messages", "delete:messages_from", ">="),
    ("message_variants", "delete:messages_from", ">="),
    ("message_variants", "delete:messages", "="),
    ("message_variants", "delete:message_variants_for_chat"),
    ("message_variants", "delete:message_variants_from", ">="),
    ("message_variants", "delete:message_variants_for_message", "="),
}

/// Tests the same exact and broader scope boundaries for an in-memory SQL snapshot.
pub(crate) fn deletion_covers(kind: &str, time: i64, index: i64, deletion: &str, from: i64, variant: i64) -> bool {
    if !matches!(kind, "chats" | "messages" | "message_variants") { return false; }
    if deletion.strip_prefix("delete:") == Some(kind) && time == from && index == variant { return true; }
    DELETION_SCOPES.iter().any(|(write, scope, comparison)| *write == kind && *scope == deletion && match *comparison {
        "=" => time == from,
        ">=" => time >= from,
        _ => true,
    })
}

/// Excludes only write clocks superseded by a deletion accepted by the existing scope ordering.
pub(crate) fn content_visible(tx: &mut SqliteTransaction<'_>, kind: &str, chat: &str, time: i64, index: i64, revision: &Revision) -> Result<bool, SqliteStoreError> {
    if !matches!(kind, "chats" | "messages" | "message_variants") { return Ok(true); }
    // A deleted conversation ID cannot be reused, even by a later writer.
    if chatDeletedInTransaction(tx, chat)? { return Ok(false); }
    for row in tx.queryRows(ACCEPTS_SQL, sqliteParams![chat, kind, time, index, false])? {
        let deletion = Revision { createdAt: row.get(0)?, originDeviceId: row.get(1)?, sequence: row.get(2)? };
        if crate::Transaction::newer(&deletion, revision) { return Ok(false); }
    }
    Ok(true)
}

/// Marks only indexed write keys covered by a changed tombstone, including its old scope on update.
pub(crate) fn content_dirty_sql(qualifier: &str) -> String {
    let mut sql = format!("INSERT INTO _operit_state_dirty SELECT 'sync_sql_versions',json_array(kind,chatId,timestamp,variantIndex)
        FROM sync_sql_versions WHERE {qualifier}kind='delete:chats' AND chatId={qualifier}chatId
        AND kind IN ('chats','messages','message_variants') ON CONFLICT(name,key) DO NOTHING;");
    for kind in ["messages", "message_variants"] {
        sql.push_str(&format!("INSERT INTO _operit_state_dirty SELECT 'sync_sql_versions',json_array(kind,chatId,timestamp,variantIndex)
            FROM sync_sql_versions WHERE {qualifier}kind='delete:{kind}' AND chatId={qualifier}chatId AND kind='{kind}'
            AND timestamp={qualifier}timestamp AND variantIndex={qualifier}variantIndex ON CONFLICT(name,key) DO NOTHING;"));
    }
    for (write, deletion, comparison) in DELETION_SCOPES {
        let boundary = if comparison.is_empty() { String::new() } else { format!(" AND timestamp{comparison}{qualifier}timestamp") };
        sql.push_str(&format!("INSERT INTO _operit_state_dirty SELECT 'sync_sql_versions',json_array(kind,chatId,timestamp,variantIndex)
            FROM sync_sql_versions WHERE {qualifier}kind='{deletion}' AND chatId={qualifier}chatId AND kind='{write}'{boundary}
            ON CONFLICT(name,key) DO NOTHING;"));
    }
    sql
}

/// Prepares scope metadata and lookup indices for both existing and new databases.
pub(super) async fn prepare(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    store.runTransaction(|tx| {
        tx.execute("CREATE TABLE IF NOT EXISTS _operit_chat_reclaim(
            opId TEXT NOT NULL PRIMARY KEY REFERENCES sync_sql_operations(opId) ON DELETE CASCADE)", vec![])?;
        // Only this view exposes replayable bodies. Receipts still include retired identities.
        tx.execute("CREATE VIEW IF NOT EXISTS _operit_chat_live AS
            SELECT * FROM sync_sql_operations WHERE opId NOT IN _operit_chat_reclaim", vec![])?;
        tx.execute("CREATE INDEX IF NOT EXISTS sync_sql_operations_entity ON sync_sql_operations(entityId)", vec![])?;
        tx.execute("CREATE INDEX IF NOT EXISTS sync_sql_operations_entity_state ON sync_sql_operations(originDeviceId,domain,entityType,entityId,sequence) WHERE semantics='entity_state'", vec![])?;
        let existing = tx.queryOne("SELECT 1 FROM sqlite_master WHERE type='table' AND name='sync_sql_versions'", vec![])?.is_some();
        tx.execute("CREATE TABLE IF NOT EXISTS sync_sql_versions (kind TEXT NOT NULL,chatId TEXT NOT NULL,timestamp INTEGER NOT NULL,variantIndex INTEGER NOT NULL,createdAt INTEGER NOT NULL,origin TEXT NOT NULL,sequence INTEGER NOT NULL,PRIMARY KEY(kind,chatId,timestamp,variantIndex))", vec![])?;
        tx.execute("CREATE INDEX IF NOT EXISTS sync_sql_versions_chat ON sync_sql_versions(chatId,kind,timestamp,variantIndex)", vec![])?;
        if existing { return Ok(()); }
        // One-time import of the scope clocks retained by the previous SQL journal.
        for row in tx.queryRows("SELECT * FROM _operit_chat_live ORDER BY createdAt,originDeviceId,sequence", vec![])? {
            let operation = mapOperationMetadata(&row)?;
            let payload = readPayload(&mut |sql, params| tx.queryRows(sql, params), &operation.opId)?;
            observe_payload(tx, &operation, &payload)?;
        }
        Ok(())
    }).await
}

/// Records one revision clock after the corresponding rows have been accepted.
pub(super) fn save(tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, kind: &str, chat: &str, timestamp: Option<i64>, index: Option<i32>) -> Result<(), SqliteStoreError> {
    tx.execute("INSERT INTO sync_sql_versions VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(kind,chatId,timestamp,variantIndex) DO UPDATE SET createdAt=excluded.createdAt,origin=excluded.origin,sequence=excluded.sequence WHERE (excluded.origin=sync_sql_versions.origin AND excluded.sequence>sync_sql_versions.sequence) OR (excluded.origin!=sync_sql_versions.origin AND (excluded.createdAt,excluded.origin,excluded.sequence) > (sync_sql_versions.createdAt,sync_sql_versions.origin,sync_sql_versions.sequence))",
        sqliteParams![kind, chat, timestamp.unwrap_or(-1), index.unwrap_or(-1), operation.createdAt, operation.originDeviceId, operation.sequence])?;
    Ok(())
}

pub(super) fn observe_payload(tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, payload: &ChatSyncPayload) -> Result<(), SqliteStoreError> {
    for chat in &payload.chatRows { save(tx, operation, DELETE_CHAT, &chat.id, None, None)?; }
    for message in &payload.messageRows { save(tx, operation, DELETE_MESSAGE, &message.chatId, Some(message.timestamp), None)?; }
    for variant in &payload.variantRows { save(tx, operation, DELETE_VARIANT, &variant.chatId, Some(variant.messageTimestamp), Some(variant.variantIndex))?; }
    let parts = payload.partRows.iter().map(|part| (&part.chatId, part.messageTimestamp, part.variantIndex))
        .collect::<BTreeSet<_>>();
    for (chat, timestamp, variant) in parts {
        let (kind, index) = if variant == 0 { (DELETE_MESSAGE, None) } else { (DELETE_VARIANT, Some(variant)) };
        save(tx, operation, kind, chat, Some(timestamp), index)?;
    }
    for deletion in &payload.deletions { save(tx, operation, &format!("delete:{}", deletion.tableName), &deletion.chatId, deletion.messageTimestamp, deletion.variantIndex)?; }
    Ok(())
}

/// Checks both writes and tombstones before applying a business row.
pub(super) fn accepts(tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, kind: &str, chat: &str, timestamp: Option<i64>, index: Option<i32>) -> Result<bool, SqliteStoreError> {
    accepts_revision(tx, operation, kind, chat, timestamp, index, true)
}

/// Part-only writes share a business clock with metadata but cannot retire its independent scope.
fn accepts_revision(tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, kind: &str, chat: &str, timestamp: Option<i64>, index: Option<i32>, include_writes: bool) -> Result<bool, SqliteStoreError> {
    let latest = tx.queryRows(
        ACCEPTS_SQL,
        sqliteParams![chat, kind, timestamp.unwrap_or(-1), index.unwrap_or(-1), include_writes],
    )?;
    for row in latest {
        let revision = Revision { createdAt: row.get(0)?, originDeviceId: row.get(1)?, sequence: row.get(2)? };
        if crate::Transaction::newer(&revision,&Revision::fromOperation(operation)) { return Ok(false); }
    }
    Ok(true)
}

/// Encodes the same independent metadata and part keys used by the original coverage index.
fn add_revision(keys: &mut BTreeSet<String>, chat: &str, time: i64, variant: i32, metadata: bool) -> Result<(), SqliteStoreError> {
    let error = |e: serde_json::Error| SqliteStoreError::Message(e.to_string());
    if metadata {
        keys.insert(if variant == 0 { serde_json::to_string(&("message", chat, time)) }
            else { serde_json::to_string(&("variant", chat, time, variant)) }.map_err(error)?);
    }
    keys.insert(serde_json::to_string(&("parts", chat, time, variant)).map_err(error)?);
    Ok(())
}

/// Late snapshots cannot pin effects already covered by a committed deletion.
pub(super) fn assignments(tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, payload: &ChatSyncPayload,
    streamed: &[(String, i64, i32)]) -> Result<Option<BTreeSet<String>>, SqliteStoreError> {
    let mut keys = BTreeSet::new();
    for row in &payload.chatRows {
        if accepts(tx, operation, DELETE_CHAT, &row.id, None, None)? {
            keys.insert(format!("chat:{}", row.id));
        }
    }
    let mut revisions = BTreeMap::new();
    for row in &payload.messageRows { revisions.insert((&row.chatId, row.timestamp, 0), true); }
    for row in &payload.variantRows { revisions.insert((&row.chatId, row.messageTimestamp, row.variantIndex), true); }
    for row in &payload.partRows { revisions.entry((&row.chatId, row.messageTimestamp, row.variantIndex)).or_insert(false); }
    for (chat, time, variant) in streamed { revisions.entry((chat, *time, *variant)).or_insert(false); }
    if revisions.is_empty() && payload.chatRows.is_empty() { return Ok(None); }
    for ((chat, time, variant), metadata) in revisions {
        let (kind, index) = if variant == 0 { (DELETE_MESSAGE, None) } else { (DELETE_VARIANT, Some(variant)) };
        if accepts_revision(tx, operation, kind, chat, Some(time), index, false)? {
            add_revision(&mut keys, chat, time, variant, metadata)?;
        }
    }
    Ok(Some(keys))
}

/// Enumerates only indexed revisions inside an explicit tombstone, even after their business rows are gone.
pub(super) fn deleted_keys(tx: &mut SqliteTransaction<'_>, deletions: &[ChatSyncDeletion]) -> Result<BTreeSet<String>, SqliteStoreError> {
    let mut keys = BTreeSet::new();
    for deletion in deletions {
        let chat = &deletion.chatId;
        let kind = deletion.tableName.as_str();
        let variants_only = match kind {
            DELETE_CHAT => { keys.insert(format!("chat:{chat}")); false }
            DELETE_MESSAGE | DELETE_MESSAGES_FROM | DELETE_MESSAGES_FOR_CHAT => false,
            DELETE_VARIANT | DELETE_VARIANTS_FOR_MESSAGE | DELETE_VARIANTS_FROM | DELETE_VARIANTS_FOR_CHAT => true,
            _ => return Err(SqliteStoreError::Message(format!("Unknown chat deletion: {kind}"))),
        };
        let mut params = sqliteParams![chat];
        let mut sql = String::from("SELECT timestamp, CASE WHEN kind='messages' THEN 0 ELSE variantIndex END FROM sync_sql_versions WHERE chatId=?1 AND ");
        sql.push_str(if variants_only { "kind='message_variants'" } else { "kind IN ('messages','message_variants')" });
        if !matches!(kind, DELETE_CHAT | DELETE_MESSAGES_FOR_CHAT | DELETE_VARIANTS_FOR_CHAT) {
            sql.push_str(if matches!(kind, DELETE_MESSAGES_FROM | DELETE_VARIANTS_FROM) { " AND timestamp>=?2" } else { " AND timestamp=?2" });
            params.push(SqliteValue::Integer(requiredTimestamp(deletion)?));
        }
        if kind == DELETE_VARIANT {
            sql.push_str(" AND variantIndex=?3");
            params.push(SqliteValue::Integer(requiredVariantIndex(deletion)?.into()));
        }
        for row in tx.queryRows(&sql, params)? {
            add_revision(&mut keys, chat, row.get(0)?, row.get(1)?, true)?;
        }
    }
    Ok(keys)
}

pub(super) fn delete(tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, deletion: &ChatSyncDeletion, bootstrap: bool) -> Result<(), SqliteStoreError> {
    if bootstrap || deletion.tableName == DELETE_CHAT { return applyDeletion(tx, deletion); }
    match deletion.tableName.as_str() {
        DELETE_MESSAGE | DELETE_VARIANT => {
            if accepts(tx, operation, &deletion.tableName, &deletion.chatId, deletion.messageTimestamp, deletion.variantIndex)? { applyDeletion(tx, deletion)?; }
        }
        DELETE_MESSAGES_FROM | DELETE_MESSAGES_FOR_CHAT => {
            let from = if deletion.tableName == DELETE_MESSAGES_FROM { Some(requiredTimestamp(deletion)?) } else { None };
            for row in tx.queryRows("SELECT timestamp FROM messages WHERE chatId=?1 AND (?2 IS NULL OR timestamp>=?2)", sqliteParams![deletion.chatId, from])? {
                let timestamp = row.get(0)?;
                if accepts(tx, operation, DELETE_MESSAGE, &deletion.chatId, Some(timestamp), None)? {
                    applyDeletion(tx, &ChatSyncDeletion { tableName: DELETE_MESSAGE.into(), chatId: deletion.chatId.clone(), messageTimestamp: Some(timestamp), variantIndex: None })?;
                }
            }
        }
        DELETE_VARIANTS_FROM | DELETE_VARIANTS_FOR_MESSAGE | DELETE_VARIANTS_FOR_CHAT => {
            let exact = deletion.tableName == DELETE_VARIANTS_FOR_MESSAGE;
            let from = if deletion.tableName == DELETE_VARIANTS_FOR_CHAT { None } else { Some(requiredTimestamp(deletion)?) };
            for row in tx.queryRows("SELECT messageTimestamp,variantIndex FROM message_variants WHERE chatId=?1 AND (?2 IS NULL OR (CASE WHEN ?3 THEN messageTimestamp=?2 ELSE messageTimestamp>=?2 END))", sqliteParams![deletion.chatId, from, exact])? {
                let timestamp = row.get(0)?;
                let index = row.get(1)?;
                if accepts(tx, operation, DELETE_VARIANT, &deletion.chatId, Some(timestamp), Some(index))? {
                    applyDeletion(tx, &ChatSyncDeletion { tableName: DELETE_VARIANT.into(), chatId: deletion.chatId.clone(), messageTimestamp: Some(timestamp), variantIndex: Some(index) })?;
                }
            }
        }
        _ => applyDeletion(tx, deletion)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ACCEPTS_SQL;
    use rusqlite::{Connection, params, StatementStatus};

    /// Measures actual SQLite work on a long conversation rather than depending on wall-clock speed.
    #[test]
    fn long_chat_scope_lookups_do_not_scan_unrelated_messages() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE TABLE sync_sql_versions(kind TEXT,chatId TEXT,timestamp INTEGER,variantIndex INTEGER,createdAt INTEGER,origin TEXT,sequence INTEGER,PRIMARY KEY(kind,chatId,timestamp,variantIndex));
            CREATE INDEX sync_sql_versions_chat ON sync_sql_versions(chatId,kind,timestamp,variantIndex);
            WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<30000)
            INSERT INTO sync_sql_versions SELECT 'messages','long-chat',i,-1,i,'phone',i FROM n;
            INSERT INTO sync_sql_versions VALUES('delete:messages_from','long-chat',29999,-1,40000,'phone',40000);").unwrap();
        for kind in ["chats", "messages", "message_variants"] {
            let mut statement = connection.prepare(ACCEPTS_SQL).unwrap();
            let revisions = statement.query_map(params!["long-chat",kind,30000,-1,true], |row| row.get::<_,i64>(0))
                .unwrap().collect::<Result<Vec<_>,_>>().unwrap();
            if kind != "chats" { assert!(revisions.contains(&40000)); }
            assert!(statement.get_status(StatementStatus::VmStep) < 1000, "{kind} scanned unrelated scope rows");
        }
    }

    /// Keeps every exact, range and chat-wide deletion scope equivalent to the previous predicate.
    #[test]
    fn indexed_scope_queries_preserve_deletion_boundaries() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE TABLE sync_sql_versions(kind TEXT,chatId TEXT,timestamp INTEGER,variantIndex INTEGER,createdAt INTEGER,origin TEXT,sequence INTEGER,PRIMARY KEY(kind,chatId,timestamp,variantIndex));").unwrap();
        let mut sequence = 0i64;
        for kind in ["chats","messages","message_variants","delete:chats","delete:messages","delete:message_variants","delete:messages_for_chat","delete:messages_from","delete:message_variants_for_chat","delete:message_variants_from","delete:message_variants_for_message"] {
            for timestamp in [-1,99,100,101] {
                for index in [-1,0,2] {
                    sequence += 1;
                    connection.execute("INSERT INTO sync_sql_versions VALUES(?1,'chat',?2,?3,?4,'phone',?4)",params![kind,timestamp,index,sequence]).unwrap();
                }
            }
        }
        let legacy = "SELECT createdAt,origin,sequence FROM sync_sql_versions WHERE chatId=?1 AND (?5 OR kind!=?2) AND (
            (kind IN (?2,'delete:'||?2) AND timestamp=?3 AND variantIndex=?4)
            OR (?2 IN ('messages','message_variants') AND (kind='delete:messages_for_chat' OR (kind='delete:messages_from' AND timestamp<=?3)))
            OR (?2='message_variants' AND ((kind='delete:messages' AND timestamp=?3) OR kind='delete:message_variants_for_chat' OR (kind='delete:message_variants_from' AND timestamp<=?3) OR (kind='delete:message_variants_for_message' AND timestamp=?3))))";
        for chat in ["chat","other-chat"] {
            for kind in ["chats","messages","message_variants"] {
                for timestamp in [-1,98,99,100,101,102] {
                    for index in [-1,0,1,2] {
                        for include_writes in [true, false] {
                            let results = [legacy,ACCEPTS_SQL].map(|sql| {
                            connection.prepare(sql).unwrap().query_map(params![chat,kind,timestamp,index,include_writes], |row| row.get::<_,i64>(0))
                                .unwrap().collect::<Result<std::collections::BTreeSet<_>,_>>().unwrap()
                            });
                            assert_eq!(results[0],results[1],"{chat}/{kind}/{timestamp}/{index}");
                        }
                    }
                }
            }
        }
    }
}
