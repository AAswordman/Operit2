import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

/** Reads production sources without building or executing the Rust runtime. */
function read(path) {
  return readFileSync(new URL(path, import.meta.url), "utf8");
}

const chat = read("../src/commands/chat.rs");
const progress = read("../src/progress.rs");
const transport = read("../../../proxy/local/src/command_stream.rs");
const proxy = read("../../../proxy/rust-codegen/src/build_rust_proxy_codegen.rs");
const dispatch = read("../../../proxy/rust-codegen/src/build_rust_dispatch_codegen.rs");
const cli = read("../../../../../apps/cli/src/cli/mod.rs");
const daemon = read("../../../../../apps/cli/src/daemon.rs");
const renderer = read("../../../../../apps/cli/src/command_output.rs");
const native = read("../../../runtime/application/src/services/core/MessageProcessingDelegate.rs");

/** Checks the command attaches to native parsing and retains the actual completion receipt. */
test("chat command observes native semantic replacements and still awaits its receipt", () => {
  assert.match(chat, /impl operit_model::ChatTurnOptions::ChatOutputObserver for ChatCommandObserver/u);
  assert.match(chat, /turnOptions\.outputObserver = Some\(/u);
  assert.match(chat, /CoreCommandProgress::ChatSnapshot\s*\{/u);
  assert.match(chat, /parts: parts\.to_vec\(\)/u);
  assert.match(chat, /bytes > 1024 \* 1024/u);
  assert.match(chat, /\.sendChatMessage\(request\)\s*\.await\?/u);
  assert.match(chat, /strict && !chat_send_completed\(&result\)/u);
  assert.match(native, /observer\.snapshot\(workerAiMessage\.timestamp, &parts\)/u);
  assert.match(native, /chunkOutputObserver/u);
  const guidance = native.split("let supportsGuidance =")[1].split(";")[0];
  assert.match(guidance, /nativeExecutionId\.is_none\(\)/u);
  assert.doesNotMatch(guidance, /outputObserver/u);
});

/** Checks progress stays invocation-local and cannot grow an unbounded token queue. */
test("progress is scoped and bounded without artificial time-based updates", () => {
  assert.match(progress, /tokio::task_local!/u);
  assert.match(progress, /watch::channel\(None\)/u);
  assert.match(progress, /send_if_modified/u);
  assert.match(transport, /CoreEventStream::boundedChannel\(1\)/u);
  assert.match(transport, /scheduleHostRuntimeAsyncTask/u);
  assert.match(transport, /result = &mut command => break result/u);
  assert.match(transport, /permit = sender\.reserve\(\)/u);
  assert.ok(transport.indexOf("let latest = progress.borrow_and_update()", transport.indexOf("if !observing")) < transport.indexOf("let event = match result"));
  assert.doesNotMatch(progress + transport, /tokio::time|std::time|sleep\(/u);
});

/** Checks both CLI execution paths and daemon dispatch use the generated command stream. */
test("generic dispatch has no chat-send special case and daemon forwards the same protocol", () => {
  for (const name of ["run_core_command_and_print", "run_local_core_command_and_print"]) {
    const body = cli.split(`async fn ${name}(`)[1].split("\n}\n")[0];
    assert.match(body, /runCoreCommandStream\(&commandArgs\)/u);
    assert.match(body, /consume_command_stream/u);
    assert.doesNotMatch(body, /waiting for turn completion|Some\("chat"\)|Some\("send"\)|tokio::time/u);
  }
  assert.match(proxy, /pub async fn runCoreCommandStream/u);
  assert.match(dispatch, /request\.propertyName == \\"runCoreCommandStream\\"/u);
  assert.match(daemon, /request\.op == "run-stream"/u);
  assert.match(daemon, /proxy\.runCoreCommandStream\(&argv\)/u);
  assert.match(daemon, /CoreCommandEvent::Progress \{ progress \} => renderer\.write/u);
  assert.match(daemon, /writer\.flush\(\)\.await/u);
});

/** Checks terminal results and rollback semantics are explicit and stderr owns progress. */
test("rendering preserves stdout receipts and rejects missing terminal outcomes", () => {
  assert.match(renderer, /std::io::stderr\(\)\.lock\(\)/u);
  assert.match(renderer, /CoreCommandEvent::Completed \{ output \} => return Ok\(output\)/u);
  assert.match(renderer, /CoreCommandEvent::Failed \{ error \} => return Err\(error\)/u);
  assert.match(renderer, /Command stream closed before its terminal result/u);
  assert.match(renderer, /messageTimestamp.*replaced/u);
  assert.match(daemon, /frame\.len\(\)\.saturating_add\(consumed\) > MAX_CONTROL_BYTES/u);
  assert.match(daemon, /Control channel closed before a terminal command event/u);
});

console.log("SCOPE: production source wiring only; Rust behavior, proxy generation and provider execution require their Rust tests");
