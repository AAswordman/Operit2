# Long conversation rendering

Chat display loads an indexed window of messages, while a single Markdown body
can still contain thousands of formatted paragraphs. Two independent quadratic
operations made those messages block the Flutter UI isolate even after their
parsed Markdown had been cached.

## Span ranges

`CanvasMarkdownNodeRenderer` previously walked the complete `InlineSpan` tree
for every paragraph range. With P paragraphs and S styled spans, this required
O(P × S) work. `MarkdownSpanRangeIndex` now records UTF-16 subtree boundaries
once and uses a binary search to visit only overlapping child ranges. Fully
covered subtrees are retained. Partial spans preserve inherited styles, gesture
recognizers, mouse behavior, locale and spelling properties. Widget spans count
as Flutter's single replacement-character position.

The index is local to one prepared span tree and is rebuilt with the existing
style/content invalidation. It does not introduce another persistent text cache.

## Paragraph layout and semantics

A flat Column also created an unbounded set of sibling render objects and
mergeable semantic configurations. CPU samples after the range fix showed
Flutter's `_marksConflictsInMergeGroup` and debug sibling-list validation as the
dominant remaining costs.

Paragraphs now occupy stable groups of 32. Each group owns a semantic container
with explicit child nodes, so Flutter retains paragraph labels and link actions
without comparing all paragraphs against all other paragraphs. The groups keep
the same enclosing selection region, existing paragraph gaps, complete text and
scroll ownership. Appending paragraphs extends the last group or appends another
group without moving existing groups into a new hierarchy. This is not viewport
virtualization: the complete mounted message still participates in layout.

## Verification

The opt-in [benchmark](../tools/benchmarks/chat_switch_stress.md) exercises the
production native runtime, SQLite archive import, FFI switch and message watch,
display projection and `ChatArea`. It makes no model-provider requests. Imports
are outside measured regions. All seven cases were opened three times before
and after the changes on the same Windows machine and native library.

Measured milliseconds from `switchChat` to completed mounted content layout:

| Conversation | First open before | First open after | Reopen median before | Reopen median after |
| --- | ---: | ---: | ---: | ---: |
| 20 × 2,000 characters | 925 | 842 | 281 | 236 |
| 200 × 2,000 characters | 302 | 308 | 204 | 203 |
| 2,000 × 2,000 characters | 311 | 268 | 222 | 176 |
| 10,000 × 2,000 characters | 254 | 269 | 194 | 172 |
| 2,000 × 20,000 characters | 769 | 670 | 550 | 427 |
| 2,000 messages, 100,000-character tail | 2,188 | 1,448 | 1,969 | 1,063 |
| 2,000 messages, 500,000-character tail | 33,065 | 5,393 | 30,569 | 4,360 |

Every case returned a 20-message window. The 500,000-character baseline received
that window in 74 ms and its large parser call returned in 604 ms; the subsequent
Flutter work accounted for most of the wait. Range indexing alone reduced its
first open to 16,543 ms; paragraph grouping reduced it further to 5,393 ms.
Unrelated parser round-trip measurements can include a blocked UI isolate and
must not be interpreted as server execution durations.

These are headless Flutter **debug** measurements, including debug render-tree
checks and enabled semantics, not Android or release build latency estimates.
They do not include the full application sidebar/composer or the reporting
user's installed plugin configuration. Small-case differences are not treated
as statistically established improvements. A large mounted message still builds
all its paragraphs; the remaining cost is material at 500,000 characters.

The checkout had unrelated model settings compilation errors. Validation used an
isolated source copy with the settings panel from `648f4964e`; chat and Markdown
sources were copied from the working tree. Baseline and optimized runs used the
same native library (SHA-256
`B94DA390B2B258A008DA65829623FCA616906C09876AEA7772D3D64D9F308026`).
Raw before/after results and logs are retained locally in
`apps/flutter/app/build/chat_switch_snapshot/{baseline,grouped}.json`.

78 related tests passed, including range/Unicode correctness, bounded span
traversal, paragraph spacing, paragraph/link semantics, selection across the
32-paragraph boundary, inline math, tables, streaming and keyboard copy.
Four additional failures (HEIC cache, video, initial live-chat alignment and
retaining a final tool row) also reproduced with the original renderer sources.
Directory analysis reported no errors or warnings and one existing file-name
style notice in `Utf16Text.dart`.

## Concurrent model and message loading

The report that the model selector also remained loading required expanding the
investigation beyond Markdown. Three shared-path problems were repaired:

- `renderToolPkgXml` borrowed `ChatServiceCore` across plugin execution. Generated
  proxy dispatch consequently retained the chat holder lock during the await,
  serializing model-binding reads and Markdown parsing behind the plugin. It now
  returns an owned `'static` future, using the existing capture/unlock dispatch.
  This lock lifetime predates the November rendering changes.
- Commit `3d6c25c52` introduced full dependency-catalog cloning in single-owner
  admission whenever an active plugin declared suspensions. Admission now checks
  borrowed dependency metadata while retaining the same suspension semantics.
  Exhaustive comparison covers 512 activation combinations. A synthetic catalog
  containing 43 owners and 5 MiB of hook source took 1,977.6 ms for 1,000 former
  full-catalog checks and 6.2 ms for the new checks in a debug test. These figures
  measure admission alone, not conversation-opening speed.
- Model-label observers launched overlapping requests and discarded only their
  eventual results. Refreshes now coalesce and serialize within a conversation;
  switching conversation starts its own lookup immediately. A widget regression
  test verifies a burst of 20 notifications plus a switch makes two binding
  calls, and a late old-chat result cannot replace the current label.

`chat_xml_reentry_test` installs a real temporary XML plugin and calls it through
the generated local proxy. During its 500 ms asynchronous wait, model-binding
validation completed at 0 ms and Markdown parsing at 1 ms; the plugin returned
its expected text at 518 ms. The test also verifies the holder can be acquired
while rendering is pending. No model-provider request participates in this test.

The stress harness now mounts the real Agent composer alongside `ChatArea`,
requires successful model selection, and rejects plugin-load issues. With the
updated Windows release bridge and debug Flutter runner:

| Fixture | First open, body + model (ms) | Reopens (ms) | Other observations |
| --- | ---: | ---: | --- |
| 2 messages, 32 file-edit results, coding suite enabled | 1,915 | 356 / 277 | Real 32-file summary: 2,698 / 833 / 630 ms |
| 2 messages, 20,000 characters each | 1,797 | 608 / 573 | Model ready: 740 / 90 / 89 ms |
| 10,000 messages, 2,000 characters each | 1,464 | 489 / 404 | 20-message window; model ready: 745 / 179 / 145 ms |

These are updated-path measurements, not a controlled end-to-end before/after
comparison. They do not reproduce the user's recurring multi-second delay.
Cold debug initialization and a 32-file Compose summary still have material
costs. The installed Android app and the user's actual conversation remain
unverified. Slow-only `ChatRenderTrace` events now distinguish model binding,
owner discovery, plugin invocation, display projection, parser round trips and
local Markdown preparation/first paint without logging message text.

The native bridge release build, XML reentry test, 34 SDK manager tests and 63
focused Flutter tests passed. Focused Dart analysis found no issues. An additional
existing `chat_model_binding` test failed before reaching rendering assertions:
its `LOCAL_MODEL` fixture no longer supplied `provider-a:shared-model` after local
inventory hydration. That test and its fixture were left unchanged.

Raw logs remain under `apps/flutter/app/build/chat_render_verification/` and
`core/target/chat-xml-lock-test.log`. The Flutter validation copy retained current
chat sources; one unrelated settings screen used `HEAD` while it was being edited
concurrently. `source_provenance.json` records the copied chat-file hashes and
that substitution.

## Follow-up: context accounting blocked the display holder

The Android log exported at 2026-11-28 21:43:38 contains the new client traces.
For the two-message conversation, messages arrived 138 ms after switching;
projection subsequently waited 478 ms and model selection took 503 ms, of which
496 ms was the binding read. Five- and eighteen-message conversations showed
the same simultaneous completion of binding reads and display projection.
Prompt-estimation hooks run during these waits without a model-provider call.

Commit `d089edb1f` added cold context breakdown estimation to
`chatInputMenuSummary`. Its borrowed async receiver caused generated proxy
dispatch to retain the whole chat holder while reading runtime history,
resolving participants, preparing prompts/tools and awaiting plugin hooks.
The method now captures shared history/statistics handles and its conversation
service, then returns an owned future. Navigation also preserves completed
breakdown/window estimates instead of deleting them through counter reseeding;
existing content mutation paths still invalidate the cache.

The real proxy regression now exercises a cold estimate with a deliberate 500 ms
plugin delay, model binding, Markdown splitting, display projection and switching
while that estimate is pending. It asserts lock availability, successful unrelated
calls, a completed breakdown and a cached result after reopening within 200 ms.
The latest run completed the cold estimate at 661 ms and unrelated calls by
138 ms. These are controlled regression timings including fixture overhead and
the injected delay, not normal plugin execution speed or Android UI latency.
The raw log is `core/target/chat-context-lock-final.log`.

The stress harness now includes the actual context-statistics top bar, whose
absence from earlier runs prevented exercising this source of lock contention.
Display projection is disabled by default at the user's request; see
[app build switches](app-build-switches.md) for the compile-time opt-in.

## Long-history context query

Including the statistics capsule exposed a second independent stall in the
10,000-message fixture. Temporary storage probes measured the runtime-history
metadata query at 28,918 / 28,980 ms. Its SQLite transaction held the shared
connection for 29,327 ms, blocking navigation and the synchronization worker.
Reopening took 29,068 / 29,447 ms through content layout. The probes were removed
after locating the query.

The latest-summary CTE added by `bf535ccb34` used a freely reorderable join with
the message table. SQLite chose the ordered message scan as the outer loop and
restarted the summary aggregate for every message. A chat without any summary
therefore scanned the full history repeatedly. The statistics feature introduced
by `d089edb1f` exercised this old query on chat opening.

All three context queries now put the one-row summary CTE before a `CROSS JOIN`,
which fixes SQLite's loop order. This preserves the inclusive summary boundary
for model context and the exclusive boundary for summary insertion, including
historical edit/resend ranges. On the same saved database, executing the fixed
query returned all 10,000 metadata records in 49 ms. This isolated SQLite timing
excludes hydration, prompt processing and Flutter layout.

The regression exercises the actual three production SQL constants with 10,000
messages, both with and without summaries, plus a summary in another chat. It
checks exact timestamp results and bounds SQLite VM steps, so a quadratic query
fails independently of machine speed.

The rebuilt release bridge passed the same headless Flutter debug fixture with
the real statistics capsule, composer, coding plugin and `ChatArea`:

| 10,000 × 2,000 characters | Before query fix (ms) | After query fix (ms) |
| --- | ---: | ---: |
| First open through mounted content layout | 1,133 | 1,188 |
| First reopen through mounted content layout | 29,068 | 308 |
| Second reopen through mounted content layout | 29,447 | 923 |
| First reopen switch command | 28,829 | 22 |
| Second reopen switch command | 29,221 | 664 |

The query ran asynchronously after the first paint; the original stall therefore
appeared when reopening while accounting held the database. Cold initialization
still costs about a second in this debug fixture. These measurements establish
the reproduced long-history fix on Windows, not Android device latency. Logs:
`apps/flutter/app/build/chat_render_verification/history-store-probe.log` and
`history-summary-query-fixed.log`. All 28 history repository tests passed,
including the new VM-work regression. The expanded boundary regression also
passed separately after adding exact-summary and empty-range cases.

The final two-message/32-file-change fixture also passed: body plus model
completed at 1,195 ms cold and 256 / 218 ms on reopening. Its separate file-change
summary became visible at 1,863 / 643 / 555 ms respectively. These are separate
readiness measurements; completing the body does not imply the Compose plugin
surface is ready. Raw log: `two-tool-summary-query-fixed.log` in the same folder.
