# Daily database file backups and recovery

Clients select an external backup folder through the platform's local-directory
selector and register it through `FileSelectionService.mountDirectory`. All backup
I/O uses that VFS mount and the existing filesystem Host on every platform.

Onboarding presents startup mode, permissions, and then the backup directory,
before model setup, import, recovery, or device-space setup. Deferring the backup
directory continues the chosen branch; back navigation follows that same order.

## File copying

A backup is a direct copy of the complete application SQLite database file.
The shared store closes its SQLite connection, copies the file through VFS, and
reopens the connection. Closing SQLite writes committed WAL contents back to the
main database before copying. Other users of the same store wait on its connection
mutex during the copy. Browser SQLite already persists its database image after
writes; the same close/copy/open sequence uses the browser filesystem Host.

The backup copy does not export chat tables, filter records, run VACUUM, check
integrity or foreign keys, hash contents, stage a database, or read the copy back.
All tables and their contents remain as they are in the source database. Separate
preferences, attachment files, workspaces and other external files are not copied.
The filename is `operit-chats-<identity>-<date>-<timestamp>.sqlite`; older manual
copies include `manual-` before the date. Existing backup filenames are not overwritten.
A failed backup copy removes its incomplete destination.

## Recovery

The restore list reads filenames and their embedded timestamps only. It never
opens, copies, validates or counts records in a backup to display the list.
Files from previous installations and older `before-restore` filenames are listed.

After confirmation, the service copies the selected file beside the live database.
The store closes its connection, renames that sibling over the database, and reopens
it. Publication uses the local Host's same-filesystem rename, so a failed source copy
does not truncate the live database. The sibling is not another data conversion or
validation pass. Normal schema migrations and store invalidation run afterward.
The same shared store and its DAO readers keep using the reopened connection. Running conversations must
finish before replacement. The source backup remains in the external folder.
Recovery replaces every table in the database, including synchronization state
and usage data. It does not create a safety backup or restore records through the
synchronization correction transaction.
The current conversation selection is retained only if it exists in the restored
database; otherwise, the service clears it.

## Restored synchronization baseline

After replacement, `SqlChatSyncStore.establishRestoreBaseline` writes only a new
authority marker and resets conflict metadata. It does not scan conversation rows,
serialize records, compare contents or build a sync snapshot during restoration.
The next synchronization export materializes the initializer once through the
existing sync mechanism. A persistent restore lineage is carried in that initializer,
its metadata and consistency manifests.
This explicit lineage outranks ordinary content size and business revisions, so a
smaller restored database can correct a larger peer.

The restore event has its own covered receipt. A peer must receive its initializer
even when it already knows every historical operation from the backup. Previously
retained and subsequently redelivered operations from an earlier lineage are sealed
without being applied. New operations use a fresh origin derived from the current
restore lineage; rolling database sequence counters back cannot reuse an old
operation identity. Peers that have adopted the baseline can exchange new edits
normally. Older initializers cannot replace a newer restore lineage.

The unified peer protocol requires both endpoints to understand this authority
rule. Incompatible endpoints are refused during connection negotiation; routed
synchronization checks the same protocol on its final target before operation exchange.

## Scheduling and retention

Checks run after onboarding, on foreground resume, and every five minutes while
the main application is active. Lifecycle checks enforce one automatic backup per
local calendar date for the current identity in the selected folder. Existing
filenames, including older `manual-` files, count toward that date without reading
database contents. Restarting the process does not reset the limit. When no backup
exists for today, the service copies the database once. The settings backup button
always creates a new copy, even when today's backup already exists. Manual copies
use the same filename format and retention policy, and the latest copy's timestamp
remains visible after reopening settings or restarting the process. A manual request
waits for an active backup check before creating its own copy.

Every successful backup or daily check retains the latest ten files for the current identity,
ordered by their filename date and numeric timestamp, including older `manual-`
files. Cleanup also runs when today's backup already exists, so an excess or a
previously failed deletion is handled on the next check. A failed new copy does
not prune existing backups. Files belonging to other identities and unrelated
files remain untouched. Empty databases are copied in the same way as databases
containing chats.

## External directory lifetime

The machine-local bootstrap field `chatBackupDirectory` stores the mount path and
its display label. Users select storage outside the removable app container, such
as an independent iCloud Drive folder on iOS. After reinstalling, they select the
original external folder again to regain access. Missing folders are reported
without being recreated. Accessibility checks list the folder, write a uniquely
named `.operit-backup-probe-*` file, read it back to verify its contents, and delete
it. All steps must succeed before saving a selected destination. Cleanup is also
attempted for a probe left by a failed write or read; a cleanup failure rejects
the directory. These checks run on selection, startup, foreground resume and every
five minutes while the application is active, even when today's backup exists.
Actual copy failures report filesystem errors and recheck directory usability.
Directory selection and access failures show guidance in onboarding and data
settings to create and select a new directory inside an accessible folder, such
as Documents or Downloads. Failed selection keeps the previous backup destination.

## Directory selection and existing mounts

`OperitFolderAccess.pickLocalDirectory` is a generic platform selection capability,
not a separate backup filesystem. Android uses the in-application Material 3
browser in `operit_folder_access`, presented by `LocalDirectoryPickerHost`.
`AndroidPlatformChannel` reuses `AndroidStorageAccess` to obtain shared-storage
authorization and dispatches volume listing, directory enumeration and folder
creation to `AndroidLocalDirectoryAccess` on a Host worker. Every filesystem
operation checks the actual grant and resolves the path inside an available
shared-storage volume, including canonical-path validation. Android 10 uses the
legacy shared-storage model with read/write permissions; Android 11 and later
use all-files access.

The Android local selector never launches `ACTION_OPEN_DOCUMENT_TREE`, DocumentsUI,
or a vendor's safe file picker. It returns a `native` mount source. It supports
volume selection, breadcrumbs, parent navigation, filtering current folders,
folder creation, read-only state and cancellation. The final backup probe still
verifies actual creation, readback and deletion before saving the destination.
Other platforms keep their registered native/security-scoped directory selector.
Android's workspace document-provider picker remains available as its own capability.

Existing `chatBackupDirectory` records and mount catalog entries are not rewritten.
In particular, existing `android_documents` mounts continue to use their persisted
SAF grants. Merely opening onboarding or installing an update does not replace a
mount or require a new selection. A deliberate successful selection saves the new
mount path; cancellation, authorization denial and failed validation preserve the
old destination. Old mounts are not removed, since other features may reference
them. Backup files already present in the selected physical directory are recognized
by the existing filename rules without copying or migrating them.

In this checkout Web's generic picker returns no selection and OpenHarmony's
picker is unimplemented; those shared capabilities still need implementation.

## Data settings layout

The data and backup page fills the settings detail pane, with the same 16-pixel
horizontal padding as other settings pages. It has no separate maximum width.
Section headings use `SettingsControlStyles.sectionTitleTextStyle`; action and
status labels use `bodyMedium`, while descriptions, directory labels, timestamps,
and runtime values use `bodySmall`. Action buttons use the shared settings section
button sizing. These theme text roles follow the application's text scaling.

## Checks

Coverage includes direct-file capture of committed WAL rows, preservation of all
database tables and message variants, reopened shared readers, access after a
failed copy, filename-only daily checks and listings, restoration without an extra
backup, retention ownership, missing-directory handling, restored baseline priority
over larger peers, retirement of old history, and new edits after baseline adoption.
Device I/O throughput and external provider behavior require device verification.
Flutter widget coverage exercises Android's local adapter without invoking the
document-tree selector, navigation, filtering, creation and traversal rejection,
read-only targets, authorization denial, failed enumeration and retry, cancellation,
multiple volumes, large text, and light/dark Material 3 layouts. Native Android
permission behavior and OEM firmware still require device verification.
