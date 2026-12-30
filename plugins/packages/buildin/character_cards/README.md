# Character cards and their memories

## Status: extraction in progress, not a production replacement

The package owns character cards and memory in one ToolPkg
(`com.operit.character_cards`). Memory stays inside the character workflow.
The offline Material UI is present, but passing Node or browser tests does **not**
mean the application is connected or the original feature has been fully extracted.

## Character memory (0.2.17)

With global and character recall enabled, each character chat turn reads the
current primary library (private or shared). The system prompt includes the
full text of forced memories and a small directory of ordinary titles. The
input hook retrieves relevant ordinary memories independently, using the
configured limit and per-chat repeat policy. Turning recall off stops both
automatic reads. The automatic organization setting controls background writes.

In the memory editor, open **Advanced options** to toggle **Forced memory**.
Reserve this for confirmed requirements and cautions needed on every turn.
Include the project or other scope in the rule. A library can hold 20 forced
memories, with up to 120 characters per title, 1,200 per body and 6,000 total
including JSON escaping and folder paths. Shorten a rule or unpin obsolete
ones if a save exceeds the limit. If synchronization combines two sets above
the limit, the prompt reports the overflow and how to retrieve it.

The `character_memory` tools accept `always_inject` on `create_memory`,
`update_memory` and `query_memory`. Omission defaults to ordinary on creation,
preserves status on update and searches both kinds on query. Query `*` with
`always_inject=true` to review the forced set. Set the flag to `false` to keep
an entry as ordinary memory. The public API and backups use `alwaysInject`;
older records default to `false`. Automatic extraction only writes ordinary
entries and cannot rewrite or merge a forced rule.

## First installation

Version 0.2.14 publishes the `before_history_truncate` lifecycle handler used by
rollback and edit/resend. It waits for retained group work to stop before Core
changes history; ordinary conversations require no group work or storage access.
Installations using an imported copy of 0.2.13 need the bundled plugin update:
that version also shipped before this handler existed, and equal versions are
not offered as updates.

Before writing business records, initialization saves its versioned payload in
`meta.preferences.json` under `initialization`. The plan fixes the card UUID,
template content and initial memory settings; interrupted attempts reuse those
exact values rather than identifying records by the current default template.
Publishing `state` and removing `initialization` happen in one metadata edit.

Only absent records or exact planned records are accepted while resuming. Existing
USER.md bytes are retained. Configuration or memory records without metadata and
without an initialization plan are rejected, including old default-looking
partial installs; they require explicit data recovery, not automatic adoption.
This is a recoverable multi-owner operation, not a transaction spanning JSON,
SQLite and files. Concurrent edits fail explicitly. The space-owned plan declares
its card references for normal identity remapping during space merges.

## Avatar storage

The character editor offers five animated frames and accepts transparent GIF,
WebP or PNG uploads. A 160 px circular portrait sits at the center of a 200 px
canvas. The inner rim of each built-in frame overlaps the portrait edge, and
its ornaments fit within the circular chat crop. The editor uses the same 4:5
portrait-to-frame ratio. Built-in frames use their package-relative resource
paths in `avatarFrameUri`, so each device opens its own copy of the artwork.

Saving a changed layer writes the composite to `avatarUri`. Animated
frames produce a looping GIF. Static PNG and WebP frames produce a PNG.
`avatarSourceUri` retains the original portrait while `avatarFrameUri` is set.
Clearing the frame restores the source, including the default portrait.

`character.create` and `character.update` accept `userName` and a `userAvatar`
object with `avatarUri`, `avatarFrameUri` and `avatarFrameTransform`. Select a
user portrait before adding a frame. Set `userAvatar.avatarFrameUri` to `null`
to remove it. These display settings apply to chats with this character and
are excluded from shared character exports. An empty name uses the current
identity name. The chat theme stores independent user and AI portrait sizes.
Chat bubbles resolve the current layers by API owner and participant ID. The
portrait keeps its theme size. The frame paints on a transparent canvas at
125% of that size, with the same scale and offsets as the editor. Existing
cards provide both layers directly. Message revisions and single-image
surfaces keep their stored portraits.

The package build uses Cargo with the `wasm32-unknown-unknown` target to build
`vendor/avatar` into `resources/avatar.wasm`. Run `node scripts/build-wasm.mjs`
before running the plugin tests on a fresh checkout.

Selected image bytes are stored under `ToolPkg.getSpaceDataDir()/avatars`, alongside
the shared character records. The generic Files write/copy path publishes their
Space file snapshots. Avatar ownership is independent of whether the plugin itself
is installed in device or Space scope; picker temporary paths are never saved.

On repository startup, avatars referencing the current installation's old
`getConfigDir()/avatars` directory are copied to shared data before their character
references are updated. Original files remain intact. An existing target must have
identical bytes, and concurrent avatar changes reject the migration. Interrupted
reference publication reuses the verified shared copy on the next initialization.
Missing originals retain their saved reference and emit an explicit diagnostic;
their image bytes must be recovered on the device that still has them, restored
from a backup containing the image, or selected again. A diagnostic log cannot
recover missing image bytes.

For an old interrupted installation without a plan, open character management in
the plugin and select **检查初始化数据**. Inspection shows the actual saved card
and does not adopt it automatically. After reviewing the preservation notice,
check the confirmation box and select **修复初始化**. This explicitly retains
the card ID/content, existing owner settings and USER.md, and supplies missing
initial metadata with the documented initial global settings. Recovery supports
exactly one complete card, at most its matching owner, and no other configuration
or memory records; incompatible data is rejected rather than cleared or guessed.
The recovery channel remains available after service initialization fails, and
successful repair revives that same runtime without restarting the application.
An interrupted repair retains its plan and can be continued from the same panel.

## Compose route entries

Each of the nine UI routes has its own default-exported entry at
`src/ui/<route-id>/index.ui.ts`, built as `dist/ui/<route-id>/index.ui.js`.
The main bundle keeps these imports external and does not re-export the screen
functions: the SDK serializes a screen's module path, not its named export, and
root export tagging would otherwise overwrite the independently loaded module
identity. The build includes all nine executable screen modules in the `.toolpkg`
archive alongside the main provider and memory tools.

The route regression tests execute the actual JavaScript registration and Compose
SDK scripts, check the serialized paths and render each entry with explicit input.
Installed module bytes and the Core asset archive are compared against the current
build. The embedded chat sidebar uses native Compose DSL rows, search, group menus
and dialogs; it does not instantiate a WebView. The obsolete browser sidebar source, resource
registration and packaging entry have been removed. Role categories contain their
conversation groups, so this package contributes only the legacy Characters tab;
the native Workspace tab remains owned by Flutter. These are Node/script checks, not a live native-host acceptance result.

## Plugin-owned sidebar indicators

The sidebar's vertical rail is composed in `src/ui-sidebar-native-layout.ts` from
ordinary `Box` nodes, not a host `HistoryRail` widget. The plugin owns its baseline,
indicator sizes, theme colors, corner radius and selected-state projection.
`Box.hoverStyle` supplies partial visual overrides from the enclosing `HoverRegion`
(including an open row menu); `Box.animation` supplies the duration and easing curve.
The host interpolates those generic visual properties without JS callbacks per frame.
Stable node keys and an unchanged wrapper hierarchy preserve in-flight transitions
and ink ripples when chat selection refreshes. Flutter's own Workspace drawer is
independent and may keep using its internal rail widget.

## Host sidebar state and detached windows

The host supplies `chatSidebar.currentChatId` only while its chat route is active;
other destinations supply `null`, clearing the role sidebar's selected row without
changing the actual current conversation or reloading the role catalog.

`chatSidebarCapabilities.openInWindow` is separate host-supplied Compose input.
Only an explicit `true` exposes “在新窗口打开” in the long-press dialog. The action
returns exactly `{ type: "toolpkg.chat.openInWindow", chatId }`; Flutter validates
the live registration and conversation, then uses its existing desktop launcher
and current theme snapshot without activating the chat in the original window.
Missing capability input (including older hosts) keeps this desktop-only action
hidden. The canonical sidebar metadata/catalog contract is unchanged.

## Chat input menu

The `chat_input_menu` entry renders the current character above the native
controls. The `chat_input_menu_sections` entry keeps memory inside the Plugins
tab. Its compact row shows effective recall for the current character. Expand
it for per-character recall and manual extraction, or open memory settings for
global preferences and on-demand queue status. Flutter carries no memory rules.

The character row emits `{type: "toolpkg.ui.present", routeId, input}` to open the existing
registered selector. The host validates the requesting package and route, keeps
opaque input unchanged, and uses its existing chat lifecycle guard and
presentation completion refresh. Character menu fields are drawn by TS.

## Character settings scope

The plugin-menu character settings follow the native settings page immediately
before commit `824dcb7c`: character/group lists; basic, content and binding editor
tabs; model/TTS/memory/tool bindings; and existing import/export operations.
The character page's entire inner title bar (icon, title and refresh action) is
removed; the character/group section titles remain. Character and group editors
retain the independent theme reference picker. Extra group preview/duplicate edit
buttons, member reordering actions and the implementation notice remain removed.
Group rows show member names as their subtitle and only a member-count badge.
Theme references remain editable and are preserved by persistence/interchange.
The picker reads actual named configurations through `Tools.Theme.listConfigs()`
via the main-runtime `listThemeChoices` IPC action. It opens immediately with a
cancellable loading state and explicit retry on failure; an empty directory is
not substituted for a failed request. Selecting stages only the editor's
`themeConfigId`; saving persists it, and activating the character/group applies
the exact configuration through `Tools.Theme.applyConfig(id)`.
Null means keep the current theme, and groups never borrow a member's theme.
Character/group creation, editing and previews are authored once in
`src/ui-entity-native.ts`, including their binding, tag and export subpanels.
Read-only previews use `src/ui-entity-preview.ts` for a continuous reading layout:
portrait and identity, attached tags, opening statement and populated text sections,
with named configuration summaries behind one expandable row. Group previews show
ordered member portraits and descriptions. Edit mode retains the main-style tabs.
Management lists, shared-library controls, USER.md, memory editors, imports,
exports, attachment selection and owner settings are ordinary Compose DSL in
`src/ui-management.ts` and `src/ui-memory-*.ts`. The original sections, separate
owner graph/profile/settings entries, modal forms and graph inspector are retained.
The character and group toolbars each combine creation and import in a compact “添加”
native menu. A shared “绑定对话” action above both sections opens the picker for either
characters or groups. Management reuses the same native entity editor and refreshes
canonical records when a local transaction completes.

Only the memory graph canvas uses an offline WebView. Its display-only bridge has
exactly `load` and `select`; native DSL owns search, folder selection, overflow,
inspector, camera controls and all mutations. Opening an editor/settings form removes
the canvas platform view from the composition. Chat identity previews remain scoped
by `identity.avatarAction`; application/chat title text is display-only.
Browser tests exercise this canvas with
`CHARACTER_CARDS_UI_BROWSER=webkit node --test tests/ui.test.mjs`.

## Current Chat integration review

The send/control contract exposes one non-streaming send, one semantic async iterable, and one
owner/chat cancellation method. The group transport no longer exposes native
execution handles or requires author-owned native finalization. Generic SDK
lifecycle/settings/JSON declarations now match the current role-plugin source.

Strict host/browser no-emit checks, explicit architecture checks and routing checks
pass. The direct group transport tests use controlled native receipts and frozen
message snapshots; they do not establish a live Core execution lease or configured
AI response. The existing group fixture was brought onto the actual two-argument
controller factory and its explicit local planning lifecycle.

The main registration does **not** yet mount `GroupExecutionController` in a chat
input-submit hook. Installed production archives also remain different from
current source until packaging is explicitly performed. Neither gap is described
as completed integration.

## Composer model selection

The host-only `chat.model.selection` API accepts `{ chatId, defaultModelBinding }`
and returns `{ participants: [{ id, name, binding: { providerId, modelId }, followsGlobal }] }`.
It reads the same persisted conversation selection and character model-binding rule
as execution. A null chat ID projects the active draft selection. Conversations
without a role association use the existing ordinary model mode. Invalid stored
bindings remain errors; presentation does not select another model.

Flutter shows the actual bound model and marks fixed roles. Fixed or mixed groups
list every sender's model and direct edits to character settings. The global picker
is available when all senders follow global selection, and checks that rule again
before saving. Thinking controls use the actual single model and are omitted for
groups with different models. Presentation reads no voice, memory or tool catalogs.

## Plugin-owned group prompts and configuration deletion

Group execution adds identity constraints and the saved ordered member names to each
participant's `introPrompt` inside the registered configuration resolver. The same
profile is frozen in the message snapshot, so later provider rounds and historical
execution retain its exact prompt. Single-card execution remains scoped to the
card's own authored prompt. Core no longer carries group-orchestration options or
role-specific prompt builders. The existing functional model slot used by the
planner remains an independent host configuration capability.

The authenticated `chat.configuration.delete` API releases plugin-owned bindings
after Core deletes a conversation and returns an exact completion acknowledgement.
Historical snapshots remain available. Core does not call binding business APIs.
CLI help and dispatch read enabled commands from the existing Core plugin catalog;
role command names and descriptions are supplied only by this package.

## Storage and released-data migration

The request path is:

- UI, commands and public APIs enter `service-runtime.ts`, which opens one lazy service.
- Reads enter `storage/database.ts`. `operations.ts` routes configuration edits to preference snapshots and memory operations to `storage/memory-repository.ts`; HTTP calls hold no repository-wide queue.
- Configuration records live in native JSON preferences; memories and jobs live in `memory.sqlite`. USER.md stays a file.
- `drafts.ts:readCharacter` decodes persisted and imported cards with the same defaults as new cards. It returns a new value and preserves existing content.

There is no startup repair scan, whole-database record validation, or second service
adapter. Missing fields are completed when read and persisted with the next normal
write. A damaged unrelated memory job cannot block reading or editing a character.
Released-data migration uses this same decoder before publishing its records.

The unreleased plugin's former `state.json` format is removed without a compatibility
reader. Released application data takes a distinct migration path: Core's centralized
`data/backup/CharacterPluginMigration.rs` reads old preferences and SQLite records,
uses the production generic Host object store, verifies the copied documents and
resources, resolves saved chat associations, and deletes migrated legacy owners and
the four dedicated preference files. An interrupted migration blocks plugin reads;
completed imports and cleanup have durable markers.

Operit1 snapshot restore uses the same writer directly. It adopts characters,
groups, prompt tags, memory profiles, USER.md, memories, properties, document chunks,
links, pending extraction tasks and declared memory preferences. Source Room schemas
remain explicit; chat name/group bindings resolve to plugin selection markers before
Core chat import. Historical message send profiles are not reconstructed. Derived
binary embedding vectors are not imported. Explicit rebuilds derive current source vectors using the configured provider.
See `docs/migration-acceptance.md` and `docs/operit1-restore-boundary.md` for evidence.

## Ownership boundary

- The plugin owns domain models, validation, complete-record writes, staged tags,
  serialization/interchange, commands, public APIs, and editing requests.
- `registerCoreCommand` registers command **providers**, not callers of the old
  CLI executor. Public APIs and Web IPC invoke the same plugin service.
- Core owns reusable command discovery/readiness, routing, IPC, and host IO. It
  must not acquire dedicated character/memory Host services, SDK DTOs, globals,
  runtime adapters, dedicated domain import services, or unapproved domain frameworks.
- Old mounted manager consumers, chat ownership policy, memory background tasks,
  AI send-path memory logic, and builtin memory executors remain extraction
  failures even when the five command roots have been registered.
- Unknown/disabled providers and real dependency failures must return explicit
  errors. No success-shaped empty results, production test fixtures, browser-local
  database, CLI business bridge, or alternate transport are accepted.

## Browser source and packaging

Compose screens under `dist/ui/` ship as readable CommonJS JavaScript with UTF-8
text and their authored UI declarations and callbacks. Users can edit these entry
files and repackage the plugin. The runtime owns Compose compilation and caching;
plugin packaging does not emit versioned Compose artifacts.

Hand-written browser source is strict TypeScript under `web/`. esbuild produces a
browser IIFE inside the offline HTML; generated JavaScript is a packaging artifact,
not a second source implementation. `tsconfig.web.json` checks browser DOM code
separately from the non-DOM host project. UI tests build current TS source with the
build worker's document builder instead of reading stale generated resources.
The archive must include every current nested `src/` and `web/` source module.
The Web/build worker owns `scripts/build.mjs` and the archive.

## Verification and evidence limits

Strict host/browser TypeScript checks run through `scripts/check.mjs`. Repository
and service tests use current plugin code and a generic Node SQLite/file Host adapter;
that adapter implements storage semantics rather than character business operations.
It is distinct from production Rust Host integration.

Rust migration tests use the production `PluginStorageSession`, SQLite and native
storage Hosts. Database migration tests exercise actual schema upgrades, every
transaction failure boundary and complete persisted rows. Operit1 tests cover real
Room source databases and structured settings; they do not constitute a complete
application launch or a full import of a user-supplied ObjectBox archive.

Production artifacts are generated by `scripts/build.mjs`; packaging checks compare
current source, installed bundle and Core archive bytes. Flutter UI and application
startup require their own integration acceptance.

## Public dependency client

`manifest.json` publishes the self-contained client `src/api.ts`. Consumers
copy that file into their own source tree, import it locally and declare
`com.operit.character_cards >= 0.2.0` in `requires`, following
`plugins/docs/PUBLIC_API.md`. Public calls use `ToolPkg.callDependency`.

`characterCards.defaultAvatar()` requires `com.operit.character_cards >= 0.2.8`.
It returns the shared VFS path of the default Operit avatar for dependency UIs.

`characterCards.chat.identity({ chatId })` requires version 0.2.9 and returns
`{ title, avatarUri }` for a role or role group. Pass `null` to preview the active
selection, or an existing chat ID to read its persisted binding. It uses the same
display resolver as chat creation without reading model, speech or memory
configuration. Model-only mode returns `null`; an unset portrait stays `null`.
Deleted references and storage errors propagate to the caller.

`characterCards.chat.presentation({ chatId })` requires version 0.2.12 and returns
`{ kind, identity, participants }`. `kind` is `model`, `card` or `group`;
`participants` contains every saved member in presentation order, including
members who have not spoken. Each entry has its actual `id`, `name` and nullable
`avatarUri`. The same `null`/existing-chat binding rules apply as for `identity`.
Model-only mode returns a null identity and an empty roster. This read does not
resolve execution settings or select a group speaker.

`characterCards.chat.groupTurn(request)` requires version 0.2.11. Start with
`{ action: "start", chatId, requestId, text, attachments }`, then query the same
`chatId` and `requestId` with `action: "status"` or stop it with `action: "cancel"`.
The provider reuses the existing group planner and native turn transport. It
returns completed member replies in speaking order, including names, portraits
and configured TTS IDs. Non-group chats return `not_group` without submitting
input. Status and cancellation require the original authenticated caller.

`characterCards.memory.query({ participantId, query, limit, snapshotId })`
resolves the explicit participant's actual memory binding and reuses the
plugin's existing query implementation. Results contain complete typed
matches and document chunks; snapshots remain in the provider's main runtime.
A `null` snapshot ID requests a fresh query. An explicit snapshot ID retains
owner-scoped deduplication across calls. Calls sharing an owner and snapshot
serialize exclusion reads, page retrieval and successful result registration,
so concurrent callers receive disjoint pages without losing available matches.
A failed query releases the snapshot and does not consume its memory IDs;
other owners and snapshots remain independent. Like Operit1, snapshots are
in memory only and each owner retains at most 32, evicting the least recently
used. A runtime restart or snapshot eviction can allow previously returned
memories to be recalled again in a later user turn.

## Built-in memory recall

The plugin owns per-turn memory recall through its `before_process` input hook
(`src/memory-recall.ts`). When preprocessing input with an explicit character
participant, it strips host markup from the authored input and queries that
participant's primary
memory owner with a per-chat snapshot for owner-scoped deduplication, and
appends the configured number of matches as an inline `<attachment>` with
`id="character_memory_recall"`, `filename="相关记忆"`, and `type="text/plain"`
before the host commits the user message. Its XML-escaped text is recognized
by the Dart UI as supplementary information. The block persists with that user message
and is reused in later history and regeneration requests, preserving the
previous prompt prefix for model caching. Input that already contains the
block skips retrieval, including after a plugin restart. Legacy
`<memory_context source="character-memory">` blocks also skip retrieval to
preserve stored prompts. An empty result
injects nothing. Retrieval exceptions are logged and skip injection; host hook
timeouts still follow the shared pre-hook timeout policy. Group `record_only`
submissions and their empty-input continuations bypass this input hook; the
previous finalize hook also skipped these empty-input continuation requests.

The memory menu's expanded section controls the persisted `memoryRecall` state
field: the 自动检索注入记忆 switch, a numeric input for the per-turn injection
count (1–50, committing every valid typed value), and the 允许重复命中 switch
that bypasses the per-chat snapshot exclusion. States written by the released
plugin or the Core migration default to enabled, count three, and repeated
hits off. This recall replaces the memory item formerly offered by the extra
information injection package.

Retrieval always honors the owner's persisted search weights from the memory
settings retrieval tab. Disabling cloud embeddings explicitly selects lexical,
tag and graph retrieval. Cloud search uses the saved endpoint and model. It repairs
missing or stale vectors in the selected scope before ranking. Changing the service,
model or vector dimension can cause the next search to send all in-scope source
text to the provider. The service may charge for these requests.

## Owner memory controls

The memory-settings modal uses the existing `character-memory.request` main-runtime
IPC channel for real owner settings, search weights, bound-chat history, candidate
queue counts and durable rebuild progress. `writeMemoryOwnerSettings` validates and
publishes settings plus search weights in one repository transaction; it preserves
the scheduler's latest `nextAutoSaveRunAtMs` rather than overwriting it from a stale
editor draft. Both character and shared-library rows open their exact owner.

Memory candidates are produced on the device that actually persists a reply; receiving
synchronized history does not create another extraction request. Each candidate records
that producing CoreNode, and each device's ordinary interval processes only its own
requests. History rebuilds likewise remain with the device on which they were requested.
Restarting that device resumes its persisted work; another device never takes work merely
because its producer is unreachable. Memory records and task provenance remain synchronized.
Released tasks without producer metadata are reported as failed without calling a model;
explicit retry assigns candidate work to the requesting device, and a new rebuild records
its requesting device. One owner's failure does not stop independent owners or later intervals.
The modal polls genuine queue/progress values without replacing editable fields, and stops
polling on close without cancelling jobs.
Automatic repair and explicit rebuilds use the same guarded writes. Each page checks
source and owner versions. Completed pages survive interruptions. The UI explains
how to resolve service problems without displaying provider response bodies. The unnecessary
score-mode selector is omitted while its stored configuration is preserved.

`tests/memory-controls-ui.test.mjs` exercises browser controls through registered
main IPC and production repository/job code with temporary-disk storage, controlled
Chat/AI host inputs, and an actual local HTTP embedding server. It is not a Flutter
or native Rust-engine acceptance test and does not require external credentials.

Remaining memory/editor entry points use the same real main IPC rather than disabled
placeholder controls:

- Chat execution retains the first resolved USER.md bytes in memory for each
  conversation ID, participant and primary memory owner. Later profile writes do
  not rewrite that conversation's system prefix during the same plugin runtime;
  new conversations read the current document. Empty profiles are retained too.
  Restarting the app or reloading the plugin discards these snapshots. Reads
  without a conversation ID stay current, and disabling user descriptions still
  suppresses the profile immediately. Role prompts, model choices and permissions
  continue to resolve from their current records.
- Global `memoryPreferences` live in the existing v3 metadata transaction. New live
  execution profiles omit USER.md when disabled. Historical re-execution also
  suppresses the runtime profile text, without modifying its saved opaque marker. Disabling automatic updates stops automatic candidate enqueueing
  and scheduler batch claims, but does not cancel explicit history rebuilds.
- Core's migration boundary transfers the original global flags (including
  already-completed v27 migrations) and Operit1 flags once. Existing plugin metadata
  without flags upgrades to its previously active behavior; malformed stored flags
  fail reads instead of guessing values. Provider prompt assembly trusts the plugin
  execution profile, not a second retired Core preference gate.
- Retrieval debugging reuses the production database search and real provider embeddings.
  Draft weights are not saved. Each candidate reports actual lexical/tag/vector/edge
  contributions and its threshold decision; normal retrieval filters the same results.
- Backup export/import includes full records, chunks, relationships, settings and USER.md.
  Relationship tools query exact IDs or endpoint titles directly in SQLite.
- Character imports accept Operit/Tavern JSON and Tavern PNG (`tEXt` metadata,
  `ccv3` preferred over `chara`). PNG imports also copy the original image into
  shared avatar storage; deleting the selected source does not remove the avatar.
  PNG avatars use the existing 8 MiB limit. Exports invoke the corresponding
  production serializer. Preview avatars use the existing host-loaded image resources.
  Export dialogs only report success after the real host file operation acknowledges it.

Memory nodes and document chunks share lexical and semantic ranking; tools no longer
export full backups or maintain their own embedding/scoring implementation. UI memory
mutations use the same domain operations as dependency clients. Extraction follows the
Kotlin query budgets, duplicate-title prompt and new-identity merge behavior; the
scheduler orders candidates by source timestamp before applying its twenty-record cap.

Before retrieval or extraction, the shared memory-job source projection removes
attachment bodies (including recalled memories and pasted files), workspace
attachments, legacy memory blocks, media locators, `meta`, `think` and `thinking`
blocks. Nested internal blocks are removed together, and an unfinished internal
block suppresses its remaining body. Cleanup runs before retrieval
length limits and before assembling the MEMORY request; automatic candidates,
manual updates and history rebuilds use the same projection. The saved conversation
is retained. A window with no authored user text after cleanup completes without
retrieval, model calls or profile updates; an orphan assistant source remains invalid.

Kotlin remains the behavior reference, with explicit implementation differences:
lexical expansion uses bounded Unicode terms and Han unigrams/bigrams rather than
Jieba; imported document chunks also participate in node recall; vectors use the
configured HTTP provider and a derived USearch vector index. Source text and its vector
occupy one synchronized, versioned row; query vectors are ephemeral. SQLite matches
text and tags and returns only matching identities and term bitsets. Ranking retains
metadata and vectors, hydrates only the selected results, and reads relationships only
for its ten seeds. Full bodies and character postings are never retained in the search
index. HTTP batches
use the owner's saved input batch size (20 by default) and at most four concurrent workers.
The history rebuild window size is also saved per owner (32 by default, range 8–48). Older failures have no execution stage. An explicit retry schedules them even below the usual five-item threshold.
A temporary lookup outage before extraction gets one retry on the next scheduled pass.
Source and model errors require an explicit retry. Merge removes source
chunks and internal links that would become self-links under this domain's invariant.

Ordinary reads have explicit bounds: `memory.list` and `memory.graph` default to at most
200 memories, accept `offset`, `after`, `limit`, exact `folderPath`, `ids` and `titles`,
and return `total`. Graphs include at most 1000 relationships within that page. The CLI
accepts `item list [offset]` and `graph [offset]`; native browsing filters before reading
and loads each page from SQLite. Memory attachments attach the displayed page (up to
200 records). Mutation responses acknowledge the write without returning a full graph.
The old `listMemories`, `listMemoryLinks` and `readMemoryGraph` repository methods are
removed. Full owner snapshots are reserved for backup/import operations; classification
and folder moves advance by record key through bounded batches. Document selectors
read the requested chunk offset and at most five displayed chunks; wildcard counts
do not initialize search indexes or hydrate the document corpus.

`node --test --test-name-pattern="50000" tests/management-native.test.mjs` exercises
real SQLite, production IPC, native paging/filtering, cold/warm search and canvas
serialization with 50,000 memories and 49,999 relationships. It reports elapsed time
and process heap use. This desktop fixture does not establish device performance.

The browser/main-IPC suite covers these flows, failed writes, runtime reopening,
owner isolation and a real local HTTP vector provider. `cargo check -p operit-runtime
--lib` checks the changed production Rust chain; native-device acceptance still
requires running the updated application.

### 原生实体弹窗

从头像或角色侧栏打开的角色卡/群组预览和编辑由 `src/ui-entity-native.ts` 使用普通 Compose DSL 控件生成，不加载 WebView/HTML，也不复用宿主的角色业务控件。预览、编辑、删除确认和标签草稿在同一个原生 Dialog 中切换；保存使用原有主运行时请求，完成/取消仍使用真实的 PresentationV1 接收方。全屏/还原使用通用 `Dialog.properties.fullscreen`，全屏时移除平台弹窗边距并铺满可用窗口，而非扩大 WebView 内部元素。管理页列表、批量绑定、导入导出、共享记忆库、USER.md、记忆编辑与设置、记忆附件全部使用 DSL；角色页顶部“添加”菜单保留新建和导入两个入口。记忆页仍按全局设置、共享库、角色库排列，每个库保留图谱、用户资料、设置独立入口。只有图谱画布使用网页，其桥仅提供加载展示数据和节点/关系选择；所有按钮、表单与数据写入由 DSL 和主运行时负责。打开编辑或设置弹窗时移除画布 WebView，避免平台视图与原生表单叠加。

删除角色卡或群组时，直接绑定它的聊天和待创建草稿会解除绑定；删除角色卡也会从群组中移除该成员，仍有成员的群组聊天保持绑定，变为空群组时解除绑定。如果删除的是当前选择，或当前群组因此变空，当前选择切换为普通聊天。删除确认按应用语言显示中文或英文。

### 可选角色插件与普通模型聊天

角色卡插件关闭时，Core 使用独立的普通模型配置，保留聊天创建、回复、工具执行、语音配置和历史快照能力。没有配置插件注册是有效的应用状态；已注册插件的配置错误和重复注册仍直接报错。原生模型快照在重新启用插件后仍由原生运行层读取，工具策略会验证原生快照，并向其他插件传递隔离后的上下文。

插件启用时，原生选择器提供“仅使用模型”，CLI 提供 `active-prompt set-model`。没有角色关联的现有聊天属于普通模型模式。该模式不注入角色提示词，不授予角色记忆资源，自动记忆队列不为其建立任务。全局无角色状态使用现有可空 active 存储表达，消息中的无记忆目的地使用空 primaryOwnerKey 表达；SQL 表声明不变。

回复者名称使用实际模型名，头像通过明确的 `provider-logo:<providerTypeId>` 标识加载供应商 logo，不按供应商名称猜测。Core 为新消息和开场消息保存通用的显示身份；Flutter 各消息样式读取所选消息版本的身份，不使用当前聊天头像替换历史回复。v1 SDK 保持原设计。


### 群组历史、输入持久化和回合结束摘要

群组在调用 `ROLE_RESPONSE_PLANNER` 前，先通过 `record_only` 保存完整原始输入、附件和回复目标。
输入钩子等待真实入库回执后才清空编辑框；入库失败时保留编辑框原文，规划失败时保留已入库的用户消息。
所有成员回复均继续同一条用户消息，不重复提交输入。空计划仅留下用户消息。

执行配置显式声明 `historyPolicy`。角色卡按已保存的作者 ID 区分历史；群组同时给用户消息添加
`[From user]`。当前角色自己的历史保留 assistant/tool 边界，其他角色的 Markdown 发言以
`[From role: name]` 作为参考上下文，排除其思考、状态和工具协议。姓名来自原消息的显示身份；
改名、重名和成员退出不改变历史作者。缺失作者身份会直接报错。

中间成员使用 `summaryPolicy: "defer"`，最后一个成员使用 `"after_reply"`。每次成员回复期间均不自动摘要；
最后一个成员真实完成且原生发送清理结束后，Core 重新计算各参与者上下文窗口并检查摘要阈值，
达到阈值时通过已有摘要任务执行一次摘要，不继续生成新回复。取消、发送失败和空计划不触发结束摘要。
宿主只处理通用历史和摘要策略，群组计划仍由插件负责。

Explicit imports use independently atomic batches and may partially commit; USER.md,
configuration preferences and the memory database have separate transaction boundaries.
Backups export source records without the retired text cache; importing with embeddings
enabled recomputes vectors. Synchronization carries existing vectors with their source
row. Opening migrated libraries deletes retired cache rows without loading their payloads.

### 记忆检索索引

SQLite 保存同步的源记录及其 embedding，检索不再在 SQL 中展开向量 JSON、计算点积或执行多层排名 CTE。
插件第一次读取某个 owner 时，以主键范围分页建立词项索引、标题索引、文件夹和时间索引、关系邻接表，以及 USearch WASM 近邻索引。
运行中的后续查询读取本地变更游标，只更新发生变化的源；普通查询只对候选进行合分，最后按 key 读取结果页。
文档块复用同一索引和分词规则。向量有效时只生成当前查询的临时向量。
启用云端检索后，插件会在检索范围内分批补齐缺失、原文已变或与当前服务、模型、维数不匹配的向量。
更换服务或模型后，首次检索可能需要发送范围内的全部原文并产生费用。已经修复的记录会保留。

`vendor/usearch` 是本插件拥有的依赖及构建入口，与 `plugins/sdk` 的外部 IPC 客户端无关。
ANN 是近似检索，文件夹、时间和排除条件传入 WASM 过滤器；候选预算有上限，避免文档大量分块时退化为全库精确扫描。
词项和关系评分在 `src/memory-search.ts` 中实现，保留 RRF、权重模式、阈值和排除后的分页语义。
索引当前保留在运行时内存中，冷启动会重建索引；WASM 保存／恢复能力已由独立示例验证，尚未接入记忆插件的磁盘检查点。

## Runtime diagnostics

`[character_cards]` prints short send checks/decisions, group takeover, native
send starts and group completion. Completed send operations taking at least one
second report their duration.
Failures include the await stage, short chat ID and task ID; the same error is
printed once, without JSON payloads, message text or full stacks.

Startup loading also records paired `load` events through the existing plugin
console. V1 covers the retained repository opener, each preference store, memory
database opening, metadata migration, import completion, initialization and
handle cleanup after a failure. V3
covers UI domain/sidebar IPC submission and main-runtime request handling. Each
boundary records `id`, `operation`, `phase=start|complete|error` and elapsed time
on settlement. These events contain no card, chat or storage payloads. They
observe the original await; they do not introduce deadlines, retries or change
the retained initializer after a failure. File logs retain verbose events even
when the default console only shows Info and above.

When a startup hangs, preserve both `/operitapp/data/logs/toolpkg.log` and
`/operitapp/data/logs/operit.log` (current runtime VFS paths) before restarting,
together with app/package versions,
platform and the exact loading surface. Compare starts with settlements for the
same operation and ID. A pending `storage.open.*` or `storage.initialize` locates
the initialization dependency. A client `ipc.*` start with no main handler start
points to an earlier IPC/runtime boundary. A completed main handler with a
pending client call points to return delivery; a completed client call with a
loading UI requires the Compose/render logs. An outstanding boundary narrows
the wait; it does not by itself establish a deadlock. Also distinguish reopening
only the page from restarting the process: reopening a page normally reuses the
main-runtime repository Promise, whereas a process restart recreates it.

`node --test tests/startup-loading.test.mjs` pauses every actual storage-open
boundary while lifecycle, domain and sidebar calls overlap. It checks one opener,
pending-phase visibility, completion after release, and propagation of the same
failure without an implicit reopen. The file/SQLite harness does not exercise
native Rust thread scheduling, host locks or device IPC; passing it does not
reproduce or rule out the reported device hang.
