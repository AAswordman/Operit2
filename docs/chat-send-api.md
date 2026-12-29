# Current plugin Chat send contract

## Native routed submissions

Moss opens one `moss-main` conversation on the current device. First launch
creates the local record and selects this device for background work. No
pairing or Linux machine is required. Opening a synchronized replica preserves
the existing background device. Each client uses a dedicated chat slot.

The initiating Core prepares the prompt, selects the model, handles permission
requests and cancellation, and displays live Markdown locally. A network model
still needs a reachable API and credentials on this device. For a fully
disconnected session, select a model installed locally. Device tools and
model gateways keep their own target addresses. An unavailable remote tool
fails independently of the main conversation.

Moss owns the input, participant, history, and response of its reserved
conversation. Workspace chat plugins cannot replace these turns, rewrite
their prompt, receive their persistence events or summarize their transcript.
Tool visibility and execution policies, explicit tools, the provider selected
by the user, and device authorization still apply. This boundary also covers
Moss background work and estimates. See [learning scope](moss-memory.md).

Workspace selection excludes `moss-main` when restoring a saved selection and
choosing the next conversation after a local or synchronized deletion. Deleting
the last workspace conversation clears the transcript and shows the default
chat model. Moss notifications open the dedicated Moss screen.

The default Moss composer calls `submitMossMessage` on the local Core with a
stable submission ID. Replaying that ID on its original device returns the
committed input. A new ID takes the foreground. The previous producer may
finish a request or tool batch it already started. It stores the settled
results locally before any further model call. Accepted guidance follows the
old work. Its task receipt keeps the worker and occurrence, and the next
message starts with its own cancellation and usage state. The task reopens
the original input by timestamp and digest, with history cut off before it.
On restart the owner reconciles unfinished messages and marks uncertain
operations for inspection. The user can still explicitly guide or cancel.

`submitRoutedChatMessage` accepts an explicit target CoreNode and an existing
chat ID. The receiving Core checks its address and, for ordinary chats, the
Binding owner. Moss sends to the local Core directly. It reserves the chat's
execution lease, and schedules the ordinary chat pipeline on its Host. A
successful response acknowledges in-process admission before input hooks and
provider work. Chat state and messages carry progress and the outcome. The
caller's connection is independent of an admitted turn. A busy conversation,
unreachable target, or ownership mismatch returns an error. An in-flight turn
requires a live executor process.

Verify first launch on an unpaired phone. Set a persona, remember a preference,
restart the app, chat and forget the preference. With a separate background
device selected, check that the task receipt still names the actual executor
both online and disconnected. Cancel a foreground response, reconnect and
verify that persisted messages and memory edits reach the other device once.
The execution lease is local. Simultaneous turns on disconnected devices can
use different conversation snapshots.

### Moss background and scheduled tasks

The `moss-main` Binding selects the schedule and memory review device.
Immediate work starts on the initiating Core by default. Each task belongs to
its executor. Changing the schedule device requires its current owner online
with schedules disabled and scheduled occurrences settled. Immediate tasks
keep running on their own devices. Suspending a mobile app can delay local work.

Local schedule commands run directly. For a remote worker, the Host runs
the Link call on one executor while the foreground tool waits for its reply.
Stopping that wait releases the route. To cancel a task already accepted by
the worker, send the explicit `cancel` command described below.

Send `{"kind":"run_now","id":"report-1","title":"Report","instruction":"Summarize today's changes"}`
to persist an immediate task. The caller can continue the conversation
after admission. Use a unique ID for each request and keep it for retries.
The executor assigns the start time. Repeating a request with the same
ID and content returns its current state. For tool submissions the initiating
device saves the selected node and a request fingerprint before dispatch.
Reuse the same route and ID after a lost reply. Changing the request requires
a new ID.

Each device admits up to three background runs by default. The device
policy supports 1–10 active runs, an optional model binding, tool restrictions
and a step budget. A scheduled occurrence uses one of the same slots.
Additional work stays in the executor queue. See [execution policy](moss-execution-policy.md).
Each run has its own AI service, message stream and cancellation token.
Provider quotas still apply. Finished results use an independent publication
lane and can arrive during another turn. A retry updates the same failed
occurrence in place. An explicit revision of a successful answer produces a
new result. Long text is available through the executor's versioned
`full_answer` request. The task list carries only summary and availability.

Moss shows temporary sending and processing feedback until the first visible
answer. These labels never enter the conversation or contain tool arguments.
A standalone research instruction such as `再仔细调研一下 Skydive 的第三方实现及成本`, a single platform task
such as `Linux 后台任务：查询系统版本`, or a short request to revise the
immediately preceding result can go through the native task tool
without a foreground model request. This applies to fresh, unmodified user
text. Attachments, quoted replies and complex routing use the planner.
The tool runs with the usual permission checks. A saved queue entry wakes
the local executor immediately. Time-based checks continue for scheduled
work and changes originating on other devices.

An acknowledged `ask`, `run_now`, `plan` or `revise` normally ends the foreground
turn. Mixed requests can set `"ackOnly":false` to continue answering.
A snapshot cannot confirm admission. One foreground submission can create
one task or plan. Its creation is pinned across provider and network retries.

`{"kind":"list"}` reports the task title, `status`, `dueAt`, `elapsedMs`
and `completedSteps` (the count of complete tool results). The open panel
refreshes every two seconds during work. For a queued or running task,
send `{"kind":"cancel","id":"report-1","dueAt":1799999999000}` with its
exact observed timestamp. A queued task becomes `cancelled` immediately.
An executing task moves through `cancelling` as pending work stops.
Cancellation suppresses the occurrence's summary. Actions already sent to
external tools may have side effects. Future repeats have distinct timestamps
and keep their schedule. The executor also honors saved cancellations on restart.

To verify on two devices, start a long task on the phone, send another
message in Moss and check progress from the desktop. Cancel a running
occurrence there and confirm that the phone reports cancellation, the main
conversation remains usable and the next scheduled run is still enabled.
Allow a second task to finish while chatting and check for one final summary.

The clock button in Moss manages one-time and repeating schedules on the
conversation's bound executor. The start is an absolute timestamp. Repeats use
an elapsed interval in minutes. `set_enabled` affects future runs. A Gateway
restart coalesces missed intervals into one due run. Each occurrence keeps its
original `dueAt` across pause, intervention and resume.

At the due time the worker runs the task in a separate unattended turn.
The real Moss conversation ID identifies the selected participant for tool
permission checks. The input is the task instruction, with an independent
response stream. The task uses the worker's existing permission mode. A tool
that needs approval suspends the run and opens a decision in the task panel.
The foreground conversation stays on its current device.

Each occurrence stores its tool transcript and outcome in
`runtime/moss/runs/<task-id>/<due-at>.json` on the executor. A saved outcome
survives a restart before the summary is published. The worker commits one
message containing the final result and summary, or a failure notice, to
`moss-main`. Space replicates that message to mobile and desktop clients.
Schedules and tool transcripts belong to the executor.

The foreground Moss model can also list, create, disable, enable, or remove
timed plans through the same tool.
An unnamed disable targets the sole enabled plan, and several enabled plans
require an explicit ID. Live Moss streams omit tool calls, results, reasoning
and status events. Saved answers show only Markdown after the last tool.
The execution history retains tool details.

### Device routing and parallel plans

Native immediate tasks use the initiating Core for inference and bind the
provider and model IDs of the actual foreground request. Tool selection
does not move the provider, task or transcript. Only explicit external
delegation opens a device picker. Each row identifies its actual worker.
The local `overview` command reads local
tasks and the last synchronized status for each other device. The panel
refreshes online workers independently. Remote snapshots are read-only.
Controls and review requests always target the worker whose record was shown.

The foreground tool accepts `{"kind":"devices"}` for current Space members,
platform, reachability, execution access and advertised Host capabilities.
For `run_now` and individual plan steps, an optional `route` supports
`nodeId` (exact ID, `local` or `worker`), `platform`, and `capability`
(`terminal`, `files`, `browser` or `ui`). Constraints must all hold.
Automatic selection ranks eligible devices by proximity and stable ID.
Browser preferences and observed navigation performance apply within
the selected devices. The host rechecks the destination and execution
access. The initiating Core must remain available to continue inference.
For a live list on a
field when pausing, resuming, cancelling or editing a run. IDs are scoped
to their executor.

Submit a plan to the initiating device in one foreground tool call.

```json
{
  "kind": "plan", "id": "daily-1", "title": "Daily report",
  "steps": [
    {"key": "notes", "title": "Notes", "instruction": "Summarize my notes from today"},
    {"key": "logs", "title": "Logs", "instruction": "Summarize today's application logs",
     "route": {"platform": "linux", "capability": "terminal"}},
    {"key": "join", "title": "Report", "instruction": "Combine both summaries",
     "dependsOn": ["notes", "logs"]}
  ]
}
```

The coordinator validates 2–32 unique steps, their dependencies and targets
before saving the plan. It pins each step's tool target and binds the chat
model for local inference. Independent steps run concurrently. A dependent step receives bounded
summaries from its direct prerequisites after all of them succeed. A failed
step blocks its descendants until it is resumed. An explicitly selected,
offline executor waits for reconnection. A lost dispatch receipt is retried
using the same ID and input. The executor restores its existing occurrence.
Each step has independent progress, approval and login controls.
For executors advertising `inspectSteps`, the coordinator combines status
reads for up to 32 steps per device. Replies must match the assigned job,
coordinator and plan. A missing status read never creates a new assignment.

Pausing a plan suspends new dispatch. Pause an individual step to stop its
own work at a safe boundary. Cancel the parent to stop the group. Cancellation
remains pending until every dispatched executor responds. Removing a finished
plan removes child entries from their original task lists. Each executor keeps
an ID marker to reject late delivery, and its local run transcripts follow the
existing task history policy. Only the final outputs
are combined into one chat message. Intervention requests still arrive
individually. The initiating Core must be running to release subsequent
steps and publish the final result. Already admitted remote work can continue
while the coordinator is offline.

### Long-running tasks and human intervention

The foreground tool accepts one standalone ASK per request, for example

```json
{"kind":"ask","id":"form-1","title":"Project details","question":"Which details should I use?","fields":[{"label":"Name"},{"label":"Role","options":["Owner","Contributor"]}],"instruction":"Continue the application in the same tab. Confirm submission separately."}
```

An input checkpoint can use the same `fields`. Each of 1–6 labels accepts
free text and up to 8 distinct choices. Each label or choice is 1–96 characters.
The panel reads `ask_view` on the exact worker using the occurrence's
`id`, `dueAt`, `requestId` and `revision`. The UI sends `reply` with those
same values and the ordered string array encoded as JSON in `text`.
Plain questions retain plain text replies. Sign-in stays in the browser.
A field answer grants no tool permissions. The first accepted reply resumes
the occurrence and invalidates the question on every other device.

Open **Moss → Background tasks** to inspect the stage, milestones, key results,
pending question and latest summary. The user can keep talking during an
execution. A paused or waiting run frees its lane for another task. A
recurring plan cannot start a second occurrence while its current one awaits
input. Resolve scheduled runs before changing the schedule device.

Use the current `id`, `dueAt` and opaque string `revision` from `list` for the
following operations. Read the current state again after a conflicting edit.
The foreground tool lists ten records per page, placing human requests first.
Use `offset` for the next page or `id` to get one task's full public details.

| Command | Effect |
| --- | --- |
| `pause` | Stop a pending model request or finish the admitted tool, then enter `paused`. |
| `append` with `text` | Add instructions to this occurrence. A running model reads them at the next safe boundary. Updating a pending approval withdraws the proposed action. |
| `resume` | Continue a paused or failed run from its stored progress. |
| `revise` with `text` | Reopen a completed result marked `canRevise` on the original worker. For a plan, revise its synthesis using the saved step summaries. |
| `reply` with `requestId` and `text` | Answer a question, confirm manual login or an event, or describe the outcome of an interrupted action. |
| `review` with `requestId` | Fetch the proposed operation on demand from the worker for the approval dialog. |
| `decide` with `requestId` and boolean `allow` | The task panel accepts or declines the displayed operation once. The foreground model has no decision tool. |
| `snapshot` | Read the latest Space replica from the local Core using the local target node. This read takes no run identifiers. |

Use **Revise result** on a specific completed task or ask for changes directly
after its result. The worker checks the task ID, occurrence and revision before
accepting the new instruction. Earlier messages without worker metadata require
a unique matching occurrence. Each accepted revision retains the previous
answer, task evidence and milestones. A new approval is required for any
operation needing permission. The next scheduled time stays unchanged.

The worker serializes tool calls within each durable run. It records an
in-flight marker before dispatch, then stores the latest twelve bounded
tool observations, user updates, and up to eight milestones. It rebuilds
the next model request from this evidence and the original assignment.
Approval binds the resolved tool, parameters, access boundary, participant
and workspace. It is consumed before execution. A restart with an unknown
outcome enters `interrupted` for verification. An approved operation whose
arguments change requires a fresh review. Tool calls already sent to an
external system can have lasting effects.

The worker can call `moss_task_checkpoint` with a JSON command. Use
`{"kind":"progress","stage":"Collected","result":"Saved report.md"}` for a
milestone. Use `input`, `login`, `event` or `device` with a short `question`
to suspend. A device wait checks the exact `nodeId` for reachability and
execution access. A timed event resumes at `wakeAt` in Unix milliseconds.
Other events require a human reply. For sign-in, open the browser from the
task panel, complete the interaction in the browser and confirm completion.

The worker coalesces changes over 150 ms and checks again every three
seconds while its Core is running. Synchronized snapshots omit raw tool calls,
approval payloads, private execution evidence and the task instructions.
Intervention messages and summaries use the shared Moss conversation.
Each running Core can issue a system notification through its Host when
the corresponding snapshot arrives. Delivery depends on Space connectivity,
Host notification access and the receiving process being active.

For a cross-device check, start an immediate task that asks for a report
period, then start a second job while the first waits. Answer from another
device, pause and append an instruction, restart the executor and resume.
Review a restricted write once and check the resulting file. Disconnect the
worker and inspect the read-only snapshot. Reconnect and check the final
summary and the next occurrence of any repeating plan.

### Moss foreground context

Bubble totals count provider usage over one turn, including cached input.
The theme controls their visibility. The [usage panel](moss-usage-ui.md)
separates the current context estimate, individual requests, tool continuations
and background work. Cached and uncached input add up to total input.

Moss displays [verified output receipts](moss-results.md) as result cards
even when the final text omits the path.
The preview and share actions resolve files using the original message's
file context and the worker ID. Sharing opens the local system share sheet.
Markdown, text, images and self-contained HTML reports open in a dialog.
HTML previews use the app's script-disabled renderer.

Moss builds a temporary context from the local journal for each new message.
It reads the latest saved summary and up to 96 visible messages after it.
Only the selected revision contributes. Older calls, tool payloads, reasoning
and text preceding the last tool exchange stay in the journal. Prior attachment
bodies are omitted. An in-progress continuation keeps its active exchange,
including calls, results and user guidance.

Up to 24 recent messages use an estimated 4,800 tokens. A local extract of
earlier text and the saved summary uses up to 1,500 more. Small model windows
reduce both allowances. No extra model request produces this extract. A new
message rebuilds it from the selected revisions so edits and deletions are
reflected. System instructions, tools, the current submission and active work
are counted separately. At an estimated 24,000 tokens in a tool loop, Moss
shortens older large results for subsequent requests. The newest result batch
and all call IDs survive. This threshold does not cap total billed input.

For missing details, the foreground assistant can use `manage_moss_memory`
with `{"kind":"history","query":"report"}`. A page scans up to 24 messages
and returns up to five matches with timestamps and eligible tool sequences.
Use the returned `before` to continue. Read one page of up to 1,600 characters
with `{"kind":"history","timestamp":123,"sequence":4,"offset":0}` and use
`nextOffset` for more. Omit `sequence` for message text. Tool results are
restricted to the same participant and exclude memory tool results. The
operation never saves a note or writes a Git revision.

To verify, start with a long Moss conversation containing a large tool result.
Ask a new question, check the `MossContext` estimates and compare input per
request with the sum for the turn. Change a selected answer and follow up.
Check a previously saved preference and request a specific old tool detail.
Resume an unfinished tool exchange and compare an ordinary chat separately.
With `list_core_nodes` enabled, “我们的Linux服务器还活着吗？” should use
one Space lookup and no foreground model request. A separate request to open
a website still requires the normal model and tool flow.

### Moss memory

The first-use dialog offers optional fields for address, persona and working
preferences. **More → Working together** reopens it. The local editor sends
`setup_status` and `setup`. Each changed field carries its previous version.
Skipping records only the setup flag. The name and collaboration fields are
Moss-only. Persona edits enter the local growth repository.

The memory page and foreground tool read and edit the local replica. Space
syncs changes when the devices reconnect. Edits patch changed settings fields
and keep each forgotten fingerprint separately. Learned candidates have their
own keys so a delayed review cannot replace a manual edit. Concurrent manual
edits to the same path follow Space ordering. Each path has an opaque version.
Use version zero to create, and the current version to update or forget.
The editor can restore any of the last three text revisions. Forget removes
the active note and these inline revisions. Hashes of the path and saved text
prevent exact matches from being learned again. Original chats, Space history
and existing local Git commits have independent retention.

Space replicates the memory preferences store to members, including Moss-only
notes, candidates and settings. Sharing controls which notes enter an ordinary
chat. A chat reads its executor's local replica at prompt preparation, so a
change made on another device takes effect after Space synchronization. The
default shares confirmed, unexpired preferences, lessons, skills and routing
advice. Individual notes and the global switch can disable sharing. Ordinary
chats retain their own persona and can only list and read shared material.
Moss can use `manage_moss_memory` for explicit saves, corrections and deletions.
Scheduled tasks receive scoped context and cannot invoke the memory tool.

Prompt preparation ranks notes using the request, workspace and, for short
follow-ups, the previous topic. Moss reserves an estimated 1,750 tokens for
the local note entries and up to 14 additional paths. It includes versions
for direct updates to complete notes. Read a truncated note before editing
or using its full procedure. Ordinary chats use 2,800 characters and background
tasks use 2,000 characters. Estimates and requests share this preparation.

Automatic learning starts at the latest Moss message when memory is first
initialized. Only the selected background device checks for new messages
every 15 seconds while idle.
It sends batches of up to 16 messages to the configured `MEMORY` model.
The worker tracks the reviewed version of each completed message. Each tick checks
up to 512 older identities for late deliveries since learning was enabled.
Upgrades begin tracking at the previous cursor. Explicit memory commands
sync directly, independently of this scan.
Inputs include user text, final answers, schedule summaries and tool names
with their outcome. Rules filter credentials and attachment markers. Each
batch can suggest up to three notes. A lasting preference stated directly by
the user can take effect on its first occurrence. A one-time instruction
does not qualify. Automatic skills require at least three successful multi-step
runs across at least two UTC days in 30 days. Experience requires two such
runs. Revisions of one execution count once. Unconfirmed observations are
available in category views and search. They expire after 30 days and are
excluded from prompts, the default list and Git. Explicit edits take precedence.
Disabling learning skips the paused interval when learning resumes.

Daily cleanup removes expired learned notes and duplicate candidates. Weekly
review can propose reusable procedures from confirmed shareable experience.
These procedures are instructions in the prompt. Confirmed follow-ups open
the schedule editor with the instruction filled in. The user chooses when to
run them. Review failures retain the message cursor and appear in the editor.

For a fresh browser navigation, `operate_moss_browser` accepts `node_id=auto`.
An explicit target takes precedence. Automatic selection honors the node ID
in `routes/browser`. With no preference it uses a capable local browser,
then ranks eligible remote devices by success rate and latency. A tie or an unavailable preferred
device requires a user choice. Subsequent actions use the returned node ID.
Measurements expire after 30 days and stay within Moss. Forgetting a device
measurement also stops recording that path.

### Moss growth history

Open **Growth history** from the Moss sidebar or the top-right menu. The
memory editor also links to the history of the selected persona or skill.
The local Core versions the current Markdown text of confirmed `persona`
and confirmed `skills/*` entries marked for use in ordinary chats. The latter
are procedures learned or authored in Moss. Installed extension packages and
scripts have their own installation lifecycle and remain outside this store.
Private skills, pending proposals, other memory folders, settings, revisions,
evidence, user identifiers and raw tools are excluded. Do not put private
information into persona or shared skill text. Deleting an entry or marking a
skill private leaves its earlier Git objects on the device. A private or
pending entry at the same path blocks restore and its text is withheld.

Each identity has a bare SHA-256 Git repository at
`runtime/moss/growth.git` with a single `main` branch. It uses
[Git loose objects](https://git-scm.com/docs/gitformat-loose) through the
storage Host. The tree contains `identity/persona.md` and
`skills/<path>/SKILL.md`. It has no remote or separate working directory.
Read-only inspection with a SHA-256 capable Git is supported. The embedded
reader handles loose objects and loose refs only. Do not repack, run garbage
collection or edit refs externally.

Space continues to replicate the active memory preferences. Each device
captures existing content and observed changes from its own replica. The
background observer and history views reconcile the current text with
the branch. Changes arriving together can appear as one local revision per
path. A local edit creates immutable objects before committing preferences,
then publishes the branch atomically. If that publication fails, opening the
history reconciles it with saved preferences. No version work is performed
on the model prompt read path.

The local `manageMossMemory` surface and foreground Moss memory tool accept
the following commands. Ordinary chats and unattended tasks cannot use them.

| Command | Result |
| --- | --- |
| `{"kind":"growth","category":"skills","offset":0}` | Up to 24 changes, newest first, with a `more` flag. Optional category is `persona` or `skills`. Optional `path` selects one entry. |
| `{"kind":"revision","path":"persona","id":"<commit>"}` | Previous and resulting text, current text and version, or a locked flag. |
| `{"kind":"restore","path":"persona","id":"<commit>","before":true,"version":123}` | Restore the prior text for this path. Use false for the resulting text. Supply the exact version from the preview, including zero for a missing entry. |

Restoring a missing side removes the live entry. Restoring text preserves
an existing expiry and creates a confirmed entry if absent. A changed
version requires another preview. A successful rollback appends a new
commit and the resulting active entry syncs through Space. It never rewinds
the branch or any other entry. The Rust fixture
`moss_git_interoperates_with_standard_git` is opt-in and checks a disposable
repository with Git fsck, show and rev-list.

## Public send and execution control

The current SDK exposes exactly these three methods for sending and cancellation:

```ts
Tools.Chat.sendMessage(request: Chat.SendRequest): Promise<MessageSendResultData>;
Tools.Chat.sendMessageStreaming(request: Chat.SendRequest): AsyncIterable<Chat.SendEvent>;
Tools.Chat.cancel(chatId: string): Promise<Chat.CancelResult>;
```

Conversation creation, listing, extension access and functional `Chat.call` are
separate existing conversation/model capabilities. `startTurn`, `waitTurn`,
`cancelTurn`, `finishSequence`, callback-based chat streaming and their execution
handles are not part of the current author contract.

The Rust authority is `core/crates/plugin/sdk/src/js_sdk/chat.rs`; TypeScript
exports are in `plugins/types/v201/chat.d.ts`. Native handles and finalization records
are internal runtime-support types, not plugin SDK results.

## Functional model response text

`Tools.Chat.call` returns assistant text and parsed assistant/tool-call segments
after removing `<think>`, `<thinking>` and all `<meta>` blocks, including metadata
without a `provider` attribute. Removal happens before tool parsing so markup
inside hidden reasoning cannot become a returned tool call. The shared markup
parser also excludes unfinished hidden blocks and overlapping nested blocks.
Provider metadata remains available separately in `metadata.protocolMeta`.

This cleanup applies to every functional caller, including the character group's
`ROLE_RESPONSE_PLANNER`. Disabling thinking is a request setting; callers still
receive clean text when a provider emits reasoning. Group planning continues to
require its exact JSON schema, declared member IDs and explicit rounds. Invalid
or absent JSON remains an error without another model request or an invented plan.

## One accepted send

`kind: "submit"` preserves original text, complete attachments and an explicit
nullable reply target. Its `turn` selects execution or real user-only persistence.
An explicitly supplied participant is validated by the registered configuration
owner. Group execution records the input before planning, then supplies each actual
planned participant on its continuation.

```ts
const request: Chat.SendRequest = {
  kind: "submit",
  chatId,
  runtime: "main",
  input: { text: "Hello", attachments: [], replyToMessageTimestamp: null },
  turn: { kind: "execute" },
  notifyReply: false,
};
const receipt = await Tools.Chat.sendMessage(request);
```

`kind: "continue"` identifies an existing committed user timestamp and an explicit
participant. It cannot resubmit text, attachments or a reply target. Core verifies
that the source is a real user row and has not been superseded by another user row.
Every continuation requires `summaryPolicy: "defer" | "after_reply"`. Both policies
suppress pre-reply and mid-reply automatic summaries. `after_reply` checks the
completed conversation only after a successful persisted assistant reply and
native send cleanup. Cancelled, blocked, consumed and nonpersistent outcomes do
not trigger that check. Summary failures reject the send while preserving its
already committed messages. No automatic continuation follows this summary.

Both modes use one admission and the existing `startUserMessage` pipeline. Native
execution owns the canonical lease, input-hook dispatch, persistence receipt,
completion publication and lease release. An accepted send is not dependent on
plugin code eventually calling a separate finish method.

## Hidden automatic user messages

The `send_message` tool accepts `hide_user_message: true`. Core records the user
message with `HIDDEN_PLACEHOLDER` while retaining its original parts in persisted
history and model context. This changes transcript presentation only.

Both Flutter transcript styles show a compact placeholder instead of the source,
attachments, quoted reply, avatar or sender name. Tapping it opens the complete
stored source as plain text; selection and share-image rendering disable this
dialog. Hidden user rows omit copy, edit-and-resend and plugin context-menu
actions, and are excluded from multi-message text copying. Their other history
management actions remain available.

## Flutter active-turn guidance

The Flutter composer has three explicit busy-turn delivery choices. Enter and the
primary action keep the existing **queue** behavior. **Guide current conversation**
calls the dedicated internal `steerMessage(chatId, messageText)` Core route.
**Interrupt and send** is the only composer action that deliberately combines
`cancelMessage` with a new ordinary send. Guidance is currently text-only; an
attachment or reply target is rejected without clearing the draft.

Guidance is not a second ordinary send and does not acquire another execution
lease. The active chat turn owns a shared FIFO inbox. The provider peeks at that
inbox after finalized tool results and before starting another model request. It
does not cancel an in-flight provider request or tool invocation and does not
consume the inbox itself.

At the completed physical-response boundary, the outer chat turn commits the
current assistant segment, then drains and persists each guidance entry as its own
visible user message. It resumes from the last committed guidance timestamp under
the same logical turn and execution lease. Rebuilt model history therefore keeps
the actual order: original user input, assistant segment, guidance entries, next
assistant segment. Multiple entries are consumed once in FIFO order; entries that
arrive after a continuation cutoff remain for the following segment. The final
receipt still identifies the original user submission while returning the final
assistant revision.

An empty final inbox closes atomically, so a later guidance request receives an
error instead of being stranded in a finished turn. Cancellation closes the inbox
and discards only entries not yet committed. Route resume history includes any
already committed guidance. There is no automatic conversion to a queued or
ordinary send after a guidance error.

Queued messages retain their existing independent actions: withdraw to the
editor, guide the active turn, interrupt and send, or delete. A queued item is
atomically claimed before guidance and restored if its submit hook or Core rejects
delivery. Withdrawing edits a pending queue item; guidance already accepted by the
active turn is no longer part of that pending queue. This Flutter/Core control
route is not a new plugin SDK method.

After a queued message is sent automatically or with **Interrupt and send**, the
active chat refreshes its composer attachments from Core, matching ordinary send
cleanup. A submit hook returning `Consume` with `clearInput: true` also refreshes
the composer after clearing Core attachments, so sent image previews do not remain
in the input box.

## Semantic observation

```ts
try {
  for await (const event of Tools.Chat.sendMessageStreaming(request)) {
    switch (event.type) {
      case "part":
        await applyPartsSnapshot(event.messageTimestamp, event.parts);
        break;
      case "completed":
        await showReceipt(event.result);
        break;
    }
  }
} catch (error) {
  console.error(error);
  throw error;
}
```

A `part` event is an **atomic replacement of this message's complete ordered part
list**, not a text delta. Parts identify markdown, thinking, tool calls, tool
results and status; tool identities and attributes are already structured.
Removed parts disappear from the next replacement. Consumers must replace their
message state, not append every snapshot.

The existing `AssistantMarkupStreamState` performs incremental parsing. Provider
revision events reset that same parser to the revised snapshot. Fully parsed
completion and cancellation snapshots are delivered before the final receipt.
Multiple physical assistant messages retain independent snapshots identified by
their actual message timestamps.

The observer retains the latest snapshot per assistant message and one terminal
result. Snapshot content/metadata accounting is capped at **8 MiB per send**;
overflow rejects observation explicitly. Slow consumption coalesces unconsumed
revisions to the latest authoritative state. It does not create an append-only
chunk queue. Only one `next()` may be pending on the JavaScript iterator.

Streaming submission starts on the first pull. A request is captured when the
iterator is created, so caller mutation cannot change subsequent native admission.
Returning from an unstarted iterator does not send a request.

The `completed` event carries the actual finalized receipt. Its outcome still
distinguishes committed completion/cancellation, nonpersistent output, blocked
input and plugin-consumed input. A consumed request is not proof that the consuming
plugin's own later work completed. Native failures reject iteration instead of
manufacturing a completion event.

## Observation disposal and cancellation

Breaking a loop, calling the iterator's `return()`, or throwing from its consumer
releases observation. Explicit disposal wakes a pending native pull. **None of
these operations cancels model generation.** Native send finalization still runs.

`cancel(chatId)` captures the calling engine's enabled authenticated package and
its exact active execution in this chat before asynchronous model access. A queued
request cannot cancel another package or a newer execution. The acknowledgement
contains `chatId` and `cancelRequested`; the terminal receipt reports the actual
result of the originating send. No active owned execution produces a truthful
`cancelRequested: false` acknowledgement.

## Character-group adapter

`NativeGroupTurnTransport` uses only `sendMessage` and `cancel`. Controller request
keys correlate local attempts; they do not grant native authority. Native-authored
persisted message snapshots are checked against the selected participant.

Each actual send is finalized by the host. Group `finish`/`abandon` methods are
plugin-local planning operations, not additional `Tools.Chat` APIs. Original user
input is persisted once with `record_only` before invoking the response planner.
Every participant uses a continuation referencing that acknowledged timestamp.
Intermediate replies use `summaryPolicy: "defer"`; the final planned reply uses
`"after_reply"` and is the only reply eligible for a completion notification.
Empty or speak-false plans leave a user-only record and do not check summaries.
Continuation finalization
does not increment the original user-submission counter again.

The package registers `group-input-submit` in the production chat input hook.
Host-origin submissions bound to a group are consumed and scheduled through the
retained group controller. The hook waits for the actual input persistence receipt
before returning `Consume` and clearing the composer, while planning and generation
remain outside the hook. Input persistence failure keeps the composer intact;
planner or response failure preserves the already recorded original input and
propagates the original error.
Native sends with `source: "Sequence"` do not recursively enter group planning.
Package-local execution controls retain the exact chat/submission identity for
status, cancellation, and explicit resumption.
After cancellation has settled, a new input replaces the cancelled plan and
releases its plugin-local transport state before persisting the new input.
The replaced plan can no longer resume; until replacement, explicit resume keeps
its original input and participant cursor. A still-running submission continues
to block competing input and preserves the composer, including while cancellation
is still awaiting its native receipt. These paths are covered by
controlled-boundary tests; it is not a claim of live model or cross-platform
integration acceptance.

Rollback and edit/resend await the generic `before_history_truncate` chat lifecycle
before restoring the workspace or removing messages. Its payload contains only
`eventName`, `chatId` and the exact `firstDeletedMessageTimestamp`; each registered
owner must finish its disposal and return `{ extension: null }`. Errors and the
shared configured pre-hook deadline abort the mutation. The character plugin
cancels and awaits the retained group plan, releases its local transport and
invalidates its resume cursor. Waifu removes unsent batches and queued deliveries
and awaits its active send cancellation. Core then cancels remaining native work
without retaining partial output, settling the originating cancellation receipt
before releasing execution ownership. Only after these steps may history be
truncated and edited content submitted as a new turn. Host and plugin updates must
be installed together for this lifecycle contract.

Message actions locate their target by `(chatId, messageTimestamp)` in persisted
history, independently of the currently loaded display window. Workspace lookup
uses the persisted chat binding as well, so moving the display window cannot turn
a workspace restore into an empty preview. Missing messages, lifecycle failures,
cancellation failures and unavailable snapshots propagate as operation errors.
The confirmation dialog displays the error and prevents duplicate confirmations
while a mutation is pending. CLI rollback captures its owned operation under the
chat runtime lock and releases the lock before awaiting plugin disposal.

## Verification scope

Repeatable checks without Rust/Flutter compilation:

```powershell
node --test core/crates/plugin/javascript-bridge/tests/chat-send-contracts.test.mjs
node core/crates/runtime/application/scripts/check-chat-configuration.mjs
node --test plugins/packages/buildin/character_cards/tests/group-execution.test.mjs plugins/packages/buildin/character_cards/tests/native-send-transport.test.mjs
node plugins/packages/buildin/character_cards/scripts/check.mjs
```

The JavaScript iterator is executed against a controlled native ABI. Plugin
transport tests execute actual plugin source with controlled native receipts and
snapshots. Source assertions and Rust syntax parsing are not Rust type checking,
a live AI request or cross-platform runtime acceptance. Native mailbox Rust tests
are present; running the runtime test target requires its native storage host
dependencies. The wasm production check does not execute those native tests.
The character-card main bundle is generated from its source; complete
installed-package acceptance still requires packaging and running the application.

## Conversation context and background ownership

A conversation-wide context refresh reads the current binding and estimates the
request window for every currently bound participant. The stored conversation
window is the largest of those estimates. A refresh with an explicit participant
estimates that participant alone. Historical assistant authors do not select the
conversation's current configuration.

Regenerating an assistant revision requires that revision's persisted participant
identity. Missing identity, catalog initialization errors, and extension read
errors stop regeneration with the original failure instead of selecting a
replacement participant. Manual summary insertion calls the summary model without
resolving a conversation execution participant first, including histories that
contain only user messages.

The shared JavaScript runtime retains a call for each pending Promise reaction
subscribed under that call. Primary hook completion can return `Consume` while
those reactions keep the session detached. Each delivered reaction releases its
reference, and explicit cancellation still prevents its handler from running.
Plugins do not need a fixed-duration keepalive timer for observed background work.

## Participant history policy

Configuration execution results require a complete `historyPolicy` object with
`isolateParticipants` and `labelUserMessages`. Ordinary model conversations set both
to false. Character cards isolate participants; groups also label user messages.
Core applies this policy to both model requests and context window estimates.

An isolated assistant message is attributed by its persisted participant ID under
the authenticated configuration owner. The current participant's own messages keep
their assistant and tool boundaries. Other participants' ordered Markdown speech
becomes user reference context prefixed `[From role: name]`, using the message's
persisted display identity. Thinking, status and tool protocol from other
participants are excluded. Group user input is prefixed `[From user]`. Projection
starts at the latest summary and does not infer historical authors from renamed
cards, duplicate display names or the current group roster. Missing required author
or display identity is an error.

After the final reply, Core checks the configured summary threshold. With one
participant it uses the persisted chat window, as in the before-send check.
With multiple participants it still refreshes the conversation window across the
current participants and checks each configured model's threshold. A threshold
crossing schedules the canonical summary task with `autoContinue: false`. The
pre-execution threshold recheck, persistence, cancellation and post-summary
context refresh still use the shared runtime lifecycle. This API contains no
role-card group concepts.


The native storage host uses standard-library `File::lock` and `File::try_lock`
(Rust 1.89 minimum) rather than `fs2`. Contended leases remain owned by the active
process; other lock errors propagate through the host API. Each host/application
lockfile records the removed storage dependency. Native storage tests include
cross-process lease retention. Runtime wasm production checks remain independent
of these native test fixtures; `--tests` additionally includes bundled native
SQLite and requires a target with its C standard library.

# CLI completion

`operit2 cli chat send --strict <message>` requires a committed, completed turn and a nonempty assistant response. Blocked, consumed, cancelled and empty outcomes return a command error containing the receipt JSON. The default mode retains the existing receipt and success behavior.

A generation is limited to 100 model rounds. If the model needs another round, the turn returns an explicit error before dispatching further tools.

`chat send` attaches an observer to its originating turn through
`ChatTurnOptions.outputObserver`. Native parsing publishes complete message-part
snapshots containing markdown, thinking, tool calls, tool results, and status.
Core emits `chat_submitting` when it submits the request and `chat_snapshot`
when native semantic state changes. The snapshots include any replacement or
removal produced by a retry.

The CLI uses `runCoreCommandStream` for command execution. The generated proxy
opens a Host-owned command task and streams `progress`, followed by exactly one
`completed` or `failed` event. It does not inspect command names. In-process and
daemon clients use the same standard CoreLink Watch messages, events and
progress renderer. Daemon clients call the generated `runCoreCommandStream`
through the owner's persistent binary Link endpoint; no separate JSON command
stream or gateway payload protocol exists. Owners predating this endpoint must
be restarted; incompatible versions are rejected explicitly.

Progress goes to stderr in both text and JSON modes. In JSON mode, stdout holds
a single final receipt and stderr emits newline-delimited `chat_submitting`,
`chat_delta` and `observation_failed` events. For each `chat_delta`, apply
`changes` in order to the parts for its `(chatId, messageTimestamp)`. `append`
adds `text` to the existing part's content at the zero-based `index`. `set`
writes the supplied `part` at that index. Trim the list to `partCount` after
applying the changes. The first delta for a message supplies its current parts
using `set` operations. Identical snapshots emit no delta.

Slow readers receive the latest pending Core snapshot. The CLI computes each
delta from the preceding snapshot it received. Native execution does not wait
for their reads. Each Core snapshot is
capped at 1 MiB before copying; exceeding the limit emits `observation_failed`
without changing the native execution result. The final receipt retains the
original completion, cancellation, blocked, consumed, or nonpersistent outcome,
and `--strict` still checks that receipt.

Closing the observation does not cancel an accepted turn. Losing the stream
before a terminal event is an error for the CLI, not successful completion.
The progress mailbox and transport queue are bounded, and the application lock
is released before command execution awaits model generation.
Attaching an output observer does not change whether an ordinary turn accepts
guidance; native sequence ownership retains that execution policy.

Non-compiling wiring check:

```sh
node core/crates/command/core/scripts/check-command-progress.mjs
```

Behavioral regressions are in command Core's `progress.rs` and `commands/chat.rs`,
local proxy's `command_stream.rs` and `tests/shared_concurrency_test.rs`, and
CLI's `command_output.rs` and daemon tests. They cover invocation isolation,
rollback snapshots, bounded progress under a stalled consumer, disconnects,
terminal ordering, fragmented daemon frames, premature EOF, and startup errors.
The source checker does not execute those Rust tests or a provider request.

## Headless Linux runtime events

CLI hosts use a headless runtime-event registration. If system or session D-Bus cannot connect, the Host logs the failure once and returns an inactive event registration so ordinary CLI commands can run. Desktop runtime-event hosts retain their required D-Bus connections. This does not synthesize network, power or Bluetooth events.
