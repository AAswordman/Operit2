# Operit1 snapshot import

Operit1 snapshots contain a Room database whose SQLite `user_version` selects an
explicit source reader. Supported source versions are 10, 20, and 21. Other source
versions are rejected before reading chat rows; the importer does not rewrite the
source database version or apply Operit2 database migrations to it. Only Room
version 21 provides the legacy token ledger imported by `importTokenStatistics`.

The selected reader projects chats, messages, revisions, and workspace bindings
into `OperitChatArchive` using its current format version. The archive then passes
through `ChatHistoryManager.importChatArchiveWithProgress`, which validates the
archive format and writes through the current store. The store owns the target
SQLite schema and its migrations. Room source versions, chat archive format
versions, and target SQLite schema versions are separate contracts.

An earlier source selector required target SQLite schema 30. This blocked even
snapshot preview after the store advanced to schema 32. Target migrations 30 to 31
and 31 to 32 modify usage statistics, so they require no change to the legacy chat
readers. Source selection now depends only on the Room source version. Future
changes to chat records must update the archive projection and its tests alongside
the archive model and store writer.

Both onboarding and Data & Backup use the same staging, selection, progress and
result page. Users can select all sections or choose model settings, speech,
preferences, resources, characters and memory, chats, and usage statistics.
`sections: null` selects all sections; an empty or unknown selection is rejected
before writes. Each selected section runs independently and reports failures.

Invalid DataStore payloads and model entries are excluded during inspection and
reported in `issues`. Missing model settings or an unreadable Room database no
longer prevent previewing the other sections. Resource files, preference files,
usage rows and chats are processed independently; chat persistence reuses the
store's batch traversal and per-chat transaction. Container identity, manifest
version, duplicate-entry and path validation remain enforced.

Results include actual successful counters, `completedSections`, and `issues`.
“Processed” sections can contain skipped items; the result page retains their
reasons and identifies sections that may have partially written before failing.
Regression coverage includes supported Room versions, damaged model payloads,
section selection, invalid speech followed by healthy resource/chat imports,
and malformed chat workspace paths followed by healthy chats.
