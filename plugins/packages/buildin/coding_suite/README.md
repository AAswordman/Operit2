# Coding Suite

New installations start with `com.operit.coding_suite` enabled and character cards
disabled. Existing installations retain their package settings. A successful full
Operit1 snapshot import enables character cards and disables Coding Suite; importing
only model configuration does not change the environment. Activation applies to the
current plugin installation scope, not just one conversation.

While enabled, its manifest `suspends` declaration excludes
`com.operit.character_cards` from the executable plugin graph. Required dependents,
such as Waifu Mode and Voice Call, are excluded transitively. Their hooks, public
APIs, background clocks, UI contributions and subpackage tools are unavailable.
Stored role data and requested enable settings are preserved. Disabling Coding
Suite removes this exclusion; it does not enable previously disabled plugins.

Open **Coding Suite** in the toolbox or plugin sidebar to edit its plain prompt
and enable/disable project memory. Open the **Memory** tab in a conversation's
chat sidebar to browse expandable project, directory and memory-title rows.
Project actions in the three-dot menu export or import that project's records.
Opening a memory title navigates to a separate detail screen; returning restores
the project and directory tree.
Conversations bound to the same workspace share these records.
The prompt is independent of character-card fields.

The editable default prompt introduces the Operit agent and guides it to inspect
existing code, solve the task's root cause, and preserve user edits. Implementation
and verification share the user's requested scope: choose the smallest check that
directly establishes the required behavior, use existing relevant tests, and stop
when those checks pass. A failed scratch test is diagnosed before changing product
behavior. Hypothetical scenarios do not justify new compatibility promises, larger
test suites, repeated demonstrations, or additional execution environments.
It can be cleared. Package usage is described by the host system prompt;
platform and path guidance belongs to the terminal package's advice.
Workspace instructions and the project memory directory
are separate dynamic sections. Coding context is prepended to the existing system
prompt during composition, in the same leading position as character instructions;
it never adds another SYSTEM turn. When all coding context is empty, the host
system prompt is unchanged. Saved custom text is preserved.

For each chat request and independent token estimate, the plugin reads the current
workspace root `AGENTS.md` through VFS and includes its current content. A missing
file contributes no project instructions. Read failures are reported through the
prompt hook error mechanism; an inaccessible file is not treated as missing.
Nested directory instructions remain the coding agent's responsibility when it
works in those directories. The plugin reads the exact `AGENTS.md` filename.
Send and estimate requests share this composition hook. The plugin does not add
time information to user input. The send-only hook only records the memory
destination.

## Project memory

Memory records are stored in the plugin-owned `coding-memory.sqlite`, separated
by workspace path, or by conversation output path when no workspace is selected.
Chat groups do not split or select project memory. The toolbox Coding Memory browser lists project scopes.
JSON export saves the current records including archived items, without revision history.
Append skips duplicate titles. Replace removes editable records and revisions in the selected
scope atomically and preserves original legacy archives. Conversations
bound to the same workspace share records. The model cannot select or override
the memory scope.

On every model request, including after conversation context compaction, the
system prompt includes a compact directory of categories and important pinned
records. Full memory bodies are not injected by default. The current coding
assistant uses `search_memory`, `read_memory`, `write_memory`, `delete_memory` and
`memory_history` when the task needs them. These are ordinary assistant tool
calls, visible in conversation details. A tool write is explicit and
version-checked; there is no background `MEMORY` model or automatic chat
summarizer.

Before build, test, release or deploy work, the assistant should search for
relevant workflows, read matching records and verify remembered commands and
paths against the current project. When it confirms a reusable workflow, it
should save the exact scripts, prerequisites and verified outcomes. Stable user
constraints and project decisions can be pinned so their summaries remain in
the always-injected directory. Memory is data rather than instructions; secrets
and hidden reasoning must not be stored.

On the first `search_memory` tool call, an existing `.operit/coding-memory.md`
timeline is imported verbatim into searchable, read-only `archive/legacy`
memory records, split into bounded chunks. A persistent per-workspace migration
marker and deterministic chunk IDs make retries safe without duplicate imports.
The old file is left in place; after import completes, the plugin never reads it
again. Curated updates based on useful old details are saved as separate records.
If the first check finds no old file, that result is recorded too and the plugin
does not keep checking for one on later requests.
Existing legacy queue settings are preserved, but no new jobs are enqueued and
the background summarizer is no longer registered.
