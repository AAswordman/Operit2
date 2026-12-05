# Current plugin Chat send contract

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
