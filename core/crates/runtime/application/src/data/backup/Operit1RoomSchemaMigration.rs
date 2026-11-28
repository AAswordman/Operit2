use operit_host_api::RuntimeSqliteConnection;

/// The last shared database schema version before Operit1 and Operit2 diverged.
const OPERIT1_ROOM_SCHEMA_DIVERGENCE_VERSION: i32 = 20;

/// Identifies the exact Operit1 Room source schema projected into the current chat archive.
/// Target SQLite migrations belong to the store and do not select the source reader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Operit1RoomSchemaVersion {
    V10,
    V20,
    V21,
}

/// Validates the source schema before projecting Room rows into a typed chat archive.
pub(crate) fn prepareOperit1RoomImport(
    connection: &mut dyn RuntimeSqliteConnection,
) -> Result<Operit1RoomSchemaVersion, String> {
    match readOperit1RoomSchemaVersion(connection)? {
        10 => Ok(Operit1RoomSchemaVersion::V10),
        20 => Ok(Operit1RoomSchemaVersion::V20),
        21 => Ok(Operit1RoomSchemaVersion::V21),
        version => Err(format!(
            "Unsupported Operit1 Room schema version {version}; Operit1 and Operit2 first diverge at schema version {OPERIT1_ROOM_SCHEMA_DIVERGENCE_VERSION}, and explicit archive bridges exist for schemas 10, 20, and 21.",
        )),
    }
}

/// Reads the SQLite user version written by Operit1 Room.
fn readOperit1RoomSchemaVersion(
    connection: &mut dyn RuntimeSqliteConnection,
) -> Result<i32, String> {
    let rows = connection
        .query("PRAGMA user_version", Vec::new())
        .map_err(|error| error.to_string())?;
    let row = rows
        .first()
        .ok_or_else(|| "Operit1 Room schema version query returned no row".to_string())?;
    let version = row
        .valueAt(0)
        .map_err(|error| error.to_string())?
        .asI64()
        .map_err(|error| format!("Operit1 Room schema version: {error}"))?;
    i32::try_from(version)
        .map_err(|_| format!("Operit1 Room schema version does not fit i32: {version}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use operit_host_api::{
        HostError, HostResult, RuntimeSqliteTransaction, SqliteRow, SqliteValue,
    };
    use rusqlite::types::Value as RusqliteValue;

    /// Adapts an in-memory rusqlite database to the runtime SQLite connection contract.
    pub(crate) struct TestSqliteConnection {
        connection: rusqlite::Connection,
    }

    impl TestSqliteConnection {
        /// Creates an empty in-memory SQLite connection for one migration test.
        pub(crate) fn new() -> Self {
            Self {
                connection: rusqlite::Connection::open_in_memory()
                    .expect("test SQLite connection must open"),
            }
        }

        /// Opens an actual staged source database for archive source and target projection tests.
        pub(crate) fn open(path: &std::path::Path) -> Self {
            Self {
                connection: rusqlite::Connection::open(path)
                    .expect("staged legacy SQLite database must open"),
            }
        }

        /// Executes test setup SQL directly against the in-memory SQLite connection.
        pub(crate) fn executeBatch(&mut self, sql: &str) {
            self.connection
                .execute_batch(sql)
                .expect("test SQLite setup SQL must execute");
        }
    }

    impl RuntimeSqliteConnection for TestSqliteConnection {
        /// Executes a batch through the test SQLite connection.
        fn executeBatch(&mut self, sql: &str) -> HostResult<()> {
            self.connection
                .execute_batch(sql)
                .map_err(|error| HostError::new(error.to_string()))
        }

        /// Executes one parameterized statement through the test SQLite connection.
        fn execute(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<usize> {
            self.connection
                .execute(
                    sql,
                    rusqlite::params_from_iter(params.into_iter().map(toRusqliteValue)),
                )
                .map_err(|error| HostError::new(error.to_string()))
        }

        /// Queries rows through the test SQLite connection.
        fn query(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<Vec<SqliteRow>> {
            let mut statement = self
                .connection
                .prepare(sql)
                .map_err(|error| HostError::new(error.to_string()))?;
            let columns = statement
                .column_names()
                .into_iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            let mut rows = statement
                .query(rusqlite::params_from_iter(
                    params.into_iter().map(toRusqliteValue),
                ))
                .map_err(|error| HostError::new(error.to_string()))?;
            let mut result = Vec::new();
            while let Some(row) = rows
                .next()
                .map_err(|error| HostError::new(error.to_string()))?
            {
                let values = (0..columns.len())
                    .map(|index| {
                        row.get::<_, RusqliteValue>(index)
                            .map(fromRusqliteValue)
                            .map_err(|error| HostError::new(error.to_string()))
                    })
                    .collect::<HostResult<Vec<_>>>()?;
                result.push(SqliteRow {
                    columns: columns.clone(),
                    values,
                });
            }
            Ok(result)
        }

        /// Returns the last row identifier assigned by the test SQLite connection.
        fn lastInsertRowId(&self) -> HostResult<i64> {
            Ok(self.connection.last_insert_rowid())
        }

        /// Declares transactions unavailable because these migration tests use batch execution.
        fn beginTransaction(&mut self) -> HostResult<Box<dyn RuntimeSqliteTransaction + '_>> {
            Err(HostError::new(
                "Test SQLite migration adapter does not use transactions",
            ))
        }
    }

    /// Converts one runtime SQLite parameter to the rusqlite representation.
    fn toRusqliteValue(value: SqliteValue) -> RusqliteValue {
        match value {
            SqliteValue::Null => RusqliteValue::Null,
            SqliteValue::Integer(value) => RusqliteValue::Integer(value),
            SqliteValue::Real(value) => RusqliteValue::Real(value),
            SqliteValue::Text(value) => RusqliteValue::Text(value),
            SqliteValue::Blob(value) => RusqliteValue::Blob(value),
        }
    }

    /// Converts one rusqlite query value to the runtime SQLite representation.
    fn fromRusqliteValue(value: RusqliteValue) -> SqliteValue {
        match value {
            RusqliteValue::Null => SqliteValue::Null,
            RusqliteValue::Integer(value) => SqliteValue::Integer(value),
            RusqliteValue::Real(value) => SqliteValue::Real(value),
            RusqliteValue::Text(value) => SqliteValue::Text(value),
            RusqliteValue::Blob(value) => SqliteValue::Blob(value),
        }
    }

    /// Selects the version-10 source reader without rewriting its database.
    #[test]
    fn accepts_operit1_room_10() {
        let mut connection = TestSqliteConnection::new();
        connection.executeBatch(
            r#"
            CREATE TABLE chats (
                id TEXT NOT NULL PRIMARY KEY,
                title TEXT NOT NULL,
                createdAt INTEGER NOT NULL,
                updatedAt INTEGER NOT NULL,
                inputTokens INTEGER NOT NULL,
                outputTokens INTEGER NOT NULL,
                currentWindowSize INTEGER NOT NULL,
                "group" TEXT,
                displayOrder INTEGER NOT NULL,
                workspace TEXT,
                parentChatId TEXT,
                characterCardName TEXT,
                locked INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE messages (
                messageId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
                chatId TEXT NOT NULL,
                sender TEXT NOT NULL,
                content TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                orderIndex INTEGER NOT NULL,
                roleName TEXT NOT NULL,
                provider TEXT NOT NULL DEFAULT '',
                modelName TEXT NOT NULL DEFAULT ''
            );
            PRAGMA user_version = 10;
            "#,
        );

        let sourceSchema = prepareOperit1RoomImport(&mut connection)
            .expect("Operit1 schema 10 must resolve its source reader");

        assert_eq!(sourceSchema, Operit1RoomSchemaVersion::V10);
        assert_eq!(
            readOperit1RoomSchemaVersion(&mut connection).expect("schema version must be readable"),
            10
        );
    }

    /// Selects the version-20 source reader without rewriting its database.
    #[test]
    fn accepts_operit1_room_20() {
        let mut connection = TestSqliteConnection::new();
        connection.executeBatch(
            "CREATE TABLE chats (id TEXT NOT NULL PRIMARY KEY, pinned INTEGER NOT NULL DEFAULT 0); PRAGMA user_version = 20;",
        );

        let sourceSchema = prepareOperit1RoomImport(&mut connection)
            .expect("Operit1 schema 20 must resolve its source reader");

        assert_eq!(sourceSchema, Operit1RoomSchemaVersion::V20);
        assert_eq!(
            readOperit1RoomSchemaVersion(&mut connection).expect("schema version must be readable"),
            20
        );
    }

    /// Rejects an Operit1 source schema outside the explicit archive bridges.
    #[test]
    fn rejects_unsupported_operit1_room_schema_version() {
        for version in [0, 19, 22, 30, 32, i32::MAX] {
            let mut connection = TestSqliteConnection::new();
            connection.executeBatch(&format!("PRAGMA user_version = {version};"));

            let error = prepareOperit1RoomImport(&mut connection)
                .expect_err("unsupported Operit1 schemas must not enter an archive bridge");

            assert_eq!(
                error,
                format!("Unsupported Operit1 Room schema version {version}; Operit1 and Operit2 first diverge at schema version 20, and explicit archive bridges exist for schemas 10, 20, and 21.")
            );
            assert_eq!(readOperit1RoomSchemaVersion(&mut connection).unwrap(), version);
        }
    }

    /// Selects the version-21 source reader without depending on the target SQLite version.
    #[test]
    fn accepts_operit1_room_21() {
        let mut connection = TestSqliteConnection::new();
        connection.executeBatch(
            "CREATE TABLE chats (id TEXT NOT NULL PRIMARY KEY, pinned INTEGER NOT NULL DEFAULT 0); PRAGMA user_version = 21;",
        );

        let sourceSchema = prepareOperit1RoomImport(&mut connection)
            .expect("Operit1 schema 21 must resolve its source reader");

        assert_eq!(sourceSchema, Operit1RoomSchemaVersion::V21);
        assert_eq!(
            readOperit1RoomSchemaVersion(&mut connection).expect("schema version must be readable"),
            21
        );
    }
}
