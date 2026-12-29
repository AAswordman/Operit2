import assert from "node:assert/strict";
import test from "node:test";
import { copy, flush, harness, part } from "./runtime.mjs";

/** Disabling nested delegation blocks descendants without stopping existing children. */
test("nested delegation preference applies to new tasks and persists", async () => {
  const h = harness(); const parent = await h.spawn();
  await h.manager.setSettings({defaultWaitMs: 10000, allowNested: false, expandPanel: true});
  await assert.rejects(h.spawn({}, parent.id), /Nested subagents are disabled/);
  assert.equal((await h.manager.capacity()).active, 1);
  const root = await h.spawn({}, "another-root");
  assert.equal(root.status, "running");
  assert.deepEqual(h.repository.settings, {defaultWaitMs: 10000, allowNested: false, expandPanel: true});
  await assert.rejects(h.manager.setSettings({defaultWaitMs: 31000, allowNested: true, expandPanel: false}), /Invalid/);
});

/** Concurrent admissions share one persisted limit across parent conversations. */
test("configured concurrency controls simultaneous starts, lowering, and subsequent turns", async () => {
  const h = harness();
  await h.manager.setLimit(2);
  const attempts = await Promise.allSettled([h.spawn(), h.spawn({}, "other"), h.spawn()]);
  assert.equal(attempts.filter(value => value.status === "fulfilled").length, 2);
  assert.match(attempts.find(value => value.status === "rejected").reason.message, /concurrency limit/);
  assert.deepEqual(copy(await h.manager.capacity()), {limit: 2, active: 2, available: 0});
  await h.manager.setLimit(1);
  const ids = attempts.filter(value => value.status === "fulfilled").map(value => value.value.id);
  h.chat.complete(ids[0]); await flush();
  await assert.rejects(h.spawn(), /concurrency limit/);
  h.chat.complete(ids[1]); await flush();
  assert.equal((await h.manager.capacity()).available, 1);
  assert.equal(h.repository.limit, 1);
  await assert.rejects(h.manager.setLimit(0), /integer/);
  await assert.rejects(h.manager.setLimit(65), /integer/);
  assert.equal(h.repository.limit, 1);
  assert.equal((await h.manager.setLimit(64)).limit, 64);
});

/** A restarted manager retains capacity for native turns it can no longer observe. */
test("recovered running turns reserve slots until the host reports idle", async () => {
  const first = harness(); const agent = await first.spawn();
  const h = harness([first.repository.records.get(agent.id)]);
  h.repository.limit = 1; h.chat.processing.add(agent.id);
  assert.deepEqual(copy(await h.manager.capacity()), {limit: 1, active: 1, available: 0});
  await assert.rejects(h.spawn(), /concurrency limit/);
  h.chat.processing.delete(agent.id);
  assert.equal((await h.manager.capacity()).available, 1);
});

/** Starts several independent sends without waiting for any model response. */
test("spawn returns immediately and preserves the source, original task and actual participant", async () => {
  const h = harness();
  const agents = await Promise.all([h.spawn({ task: " original task " }), h.spawn({ name: "Second", participantId: null })]);
  assert.equal(h.chat.sends.length, 2);
  assert.equal(agents[0].status, "running");
  assert.deepEqual(h.chat.created, [{ chatId: "child-1", parentChatId: "parent" }, { chatId: "child-2", parentChatId: "parent" }]);
  assert.deepEqual(h.chat.sends[0].request, {
    kind: "submit", chatId: "child-1", runtime: "main", notifyReply: false,
    input: { text: " original task ", attachments: [], replyToMessageTimestamp: null },
    turn: { kind: "execute", participantId: "participant-a" },
  });
  assert.deepEqual(h.chat.sends[1].request.turn, { kind: "execute" });
  assert.equal((await h.request("list")).agents.length, 2);
});

/** A long native conversation never adds a transcript to the plugin's task metadata. */
test("native generation needs no intermediate writes or retained message parts", async () => {
  const h = harness(); const agent = await h.spawn();
  const writes = h.repository.writes.length;
  h.chat.latest(agent.id).parts = Array.from({ length: 1413 }, (_, i) => part(String(i), "markdown", "x".repeat(420)));
  await flush();
  assert.equal(h.repository.writes.length, writes);
  h.chat.complete(agent.id);
  await h.request("wait", { agentIds: [agent.id], timeoutMs: 1000 });
  assert.equal(h.repository.writes.length, writes + 1);
  assert.ok(h.repository.writes.every(value => !Object.hasOwn(value, "messages")));
});

/** Only committed structured tool errors contribute diagnostics. */
test("terminal capacity diagnostic excludes prose and clears on the next turn", async () => {
  const h = harness(); const agent = await h.spawn();
  const failure = {...part("capacity", "tool_result", "<error>Host service capacity exhausted: operit-pty-reader</error>"), toolName: "super_admin:bash", attributes: {status: "error"}};
  h.chat.latest(agent.id).parts = [failure];
  h.chat.complete(agent.id);
  const result = await h.request("wait", {agentIds:[agent.id],timeoutMs:1000});
  assert.deepEqual(copy(result.agents[0].diagnostics), ["terminal_capacity_exhausted"]);
  await h.request("send", { agentId:agent.id, message:"again", interrupt:false });
  h.chat.latest(agent.id).parts = [part("text", "markdown", failure.content)];
  h.chat.complete(agent.id);
  assert.equal((await h.request("wait", {agentIds:[agent.id],timeoutMs:1000})).agents[0].diagnostics, undefined);
});

/** Only completed child-owned foreground sessions may be submitted to atomic host cleanup. */
test("idle cleanup requires completion and ignores background or untrusted session records", async () => {
  const h = harness(); const agent = await h.spawn();
  await assert.rejects(h.request("release_idle_terminals", {agentId:agent.id}), /not completed/);
  const receipt = (id, background, type="bash") => ({...part(id,"tool_result",JSON.stringify({sessionId:id,terminalType:type,background})),toolName:`super_admin:${type}`,attributes:{status:"success"}});
  const parts=[receipt("one",false),receipt("two",false,"zsh"),receipt("bg",true),{...receipt("wrong",false),toolName:"read_file"}, {...receipt("bad",false),content:"not json"}];
  h.chat.latest(agent.id).parts = parts; await flush();
  h.chat.complete(agent.id); await h.request("wait",{agentIds:[agent.id],timeoutMs:1000}); await flush();
  h.chat.terminalCloseFailures.add("two");
  const result=await h.request("release_idle_terminals",{agentId:agent.id});
  assert.deepEqual(copy(result),{closed:["one"],retained:["two"]});
  assert.deepEqual(h.chat.idleTerminalCloses,[{sessionId:"one",sessionName:`super_admin_default_session_bash_${agent.id}`},{sessionId:"two",sessionName:`super_admin_default_session_zsh_${agent.id}`}]);
  await assert.rejects(h.request("release_idle_terminals",{agentId:agent.id},"foreign"),/does not belong/);
});

test("idle cleanup ignores a session already closed by the agent", async () => {
  const h=harness(); const agent=await h.spawn();
  const result=(id,tool,value)=>({...part(id,"tool_result",JSON.stringify(value)),toolName:tool,attributes:{status:"success"}});
  const parts=[result("first","super_admin:bash",{sessionId:"old",terminalType:"bash",background:false}),
    result("closed","super_admin:close",{__type:"TerminalSessionCloseResultData",sessionId:"old",success:true}),
    result("last","super_admin:bash",{sessionId:"new",terminalType:"bash",background:false})];
  h.chat.latest(agent.id).parts = parts;await flush();
  h.chat.complete(agent.id);await h.request("wait",{agentIds:[agent.id],timeoutMs:1000});await flush();
  assert.deepEqual(copy(await h.request("release_idle_terminals",{agentId:agent.id})),{closed:["new"],retained:[]});
});

/** Exercises repeated wait deadlines without wall-clock delays or additional sends. */
test("30-second timeout only ends the wait, and the same agent can be waited again", async () => {
  const h = harness(); const agent = await h.spawn();
  const first = h.request("wait", { agentIds: [agent.id], timeoutMs: 30_000 });
  await flush();
  assert.equal(h.clock.timers.size, 2);
  h.clock.advance(30_000);
  assert.equal((await first).timed_out, true);
  assert.equal(h.clock.timers.size, 1);
  assert.equal(h.chat.cancellations.length, 0);
  const second = h.request("wait", { agentIds: [agent.id], timeoutMs: 30_000 });
  await flush();
  h.chat.complete(agent.id, "completed", "actual response");
  const finished = await second;
  assert.equal(finished.timed_out, false);
  assert.equal(finished.agents[0].result.response, "actual response");
  assert.equal(finished.agents[0].result.outcome.assistant.messageTimestamp, 20);
  assert.equal(h.clock.timers.size, 0);
  assert.equal(h.chat.sends.length, 1);
  assert.equal(h.chat.cancellations.length, 0);
});

/** Keeps wait-any behavior explicit while refusing cross-parent task control. */
test("wait wakes on any selected completion and validates the entire selection first", async () => {
  const h = harness(); const one = await h.spawn(); const two = await h.spawn();
  await assert.rejects(h.request("wait", { agentIds: [one.id, "foreign"], timeoutMs: 30000 }), /does not belong/);
  await assert.rejects(h.request("wait", { agentIds: [one.id, one.id], timeoutMs: 30000 }), /unique/);
  await assert.rejects(h.request("wait", { agentIds: [one.id], timeoutMs: 30001 }), /30000/);
  assert.equal(h.clock.timers.size, 2);
  const waiting = h.request("wait", { agentIds: [one.id, two.id], timeoutMs: 30000 });
  await flush(); h.chat.complete(two.id);
  const result = await waiting;
  assert.equal(result.timed_out, false);
  assert.deepEqual(copy(result.agents.map(agent => agent.status)), ["running", "completed"]);
  assert.equal(h.chat.processing.has(one.id), true);
});

/** Confirms that an acknowledgement cannot be mistaken for native completion. */
test("interrupt waits for the old terminal receipt before submitting the new instruction", async () => {
  const h = harness(); const agent = await h.spawn();
  let completed = false;
  const replacement = h.request("send", { agentId: agent.id, message: "new instruction", interrupt: true }).then(value => { completed = true; return value; });
  await flush();
  assert.deepEqual(h.chat.cancellations, [agent.id]);
  assert.equal(completed, false);
  assert.equal(h.chat.sends.length, 1);
  await assert.rejects(h.request("close", { agentId: agent.id }), /control operation/);
  h.chat.complete(agent.id, "cancelled", "partial");
  const next = await replacement;
  assert.equal(next.runNumber, 2);
  assert.equal(next.status, "running");
  assert.equal(h.chat.sends.length, 2);
  assert.equal(h.chat.latest(agent.id).request.input.text, "new instruction");
  assert.equal(Object.hasOwn(h.repository.records.get(agent.id), "messages"), false);
});

/** Pins a wait to the cancelled old turn even when interruption immediately schedules another one. */
test("a pending wait returns its captured turn rather than a later replacement", async () => {
  const h = harness(); const agent = await h.spawn();
  const waiting = h.request("wait", { agentIds: [agent.id], timeoutMs: 30000 });
  await flush();
  const replacing = h.request("send", { agentId: agent.id, message: "replacement", interrupt: true });
  await flush(); h.chat.complete(agent.id, "cancelled");
  const [observed, next] = await Promise.all([waiting, replacing]);
  assert.equal(observed.agents[0].runNumber, 1);
  assert.equal(observed.agents[0].status, "cancelled");
  assert.equal(next.runNumber, 2);
  assert.equal(h.clock.timers.size, 1);
  h.chat.complete(agent.id); await flush();
  assert.equal(h.clock.timers.size, 0);
});

/** Covers creation followed immediately by cancellation before the native send is admitted. */
test("close waits through pending admission and does not leak a newly admitted send", async () => {
  const h = harness(); h.chat.automaticAdmission = false;
  const agent = await h.spawn();
  let closed = false;
  const closing = h.request("close", { agentId: agent.id }).then(value => { closed = true; return value; });
  await flush();
  assert.equal(closed, false);
  assert.equal(h.chat.cancellations.length, 1);
  h.chat.processing.add(agent.id);
  h.clock.advance(50); await flush();
  assert.equal(h.chat.cancellations.length, 2);
  assert.equal(closed, false);
  h.chat.complete(agent.id, "cancelled");
  assert.equal((await closing).status, "closed");
  assert.equal(h.clock.timers.size, 0);
  assert.equal(h.chat.processing.size, 0);
});

/** Keeps the persisted chat and source snapshots available after task closure. */
test("close is idempotent, retains history, and prevents subsequent input", async () => {
  const h = harness(); const agent = await h.spawn(); h.chat.automaticCancellation = true;
  const closed = await h.request("close", { agentId: agent.id });
  assert.equal(closed.status, "closed");
  assert.equal(closed.result.outcome.status, "cancelled");
  assert.equal((await h.request("close", { agentId: agent.id })).status, "closed");
  assert.equal(h.chat.cancellations.length, 1);
  assert.equal(h.repository.records.has(agent.id), true);
  await assert.rejects(h.request("send", { agentId: agent.id, message: "later", interrupt: true }), /closed/);
  assert.equal(h.chat.sends.length, 1);
});

/** Prevents one parent from issuing cancellation requests against another parent's child. */
test("foreign controls and non-interrupting sends fail before touching native execution", async () => {
  const h = harness(); const agent = await h.spawn();
  await assert.rejects(h.request("send", { agentId: agent.id, message: "hello", interrupt: false }), /interrupt=true/);
  await assert.rejects(h.request("close", { agentId: agent.id }, "other-parent"), /does not belong/);
  await assert.rejects(h.request("send", { agentId: agent.id, message: "hello", interrupt: true }, "other-parent"), /does not belong/);
  assert.equal(h.chat.cancellations.length, 0);
  assert.equal(h.chat.sends.length, 1);
});

/** Exercises actual parent-child task relationships and prevents creation throughout recursive closure. */
test("closing a parent closes its descendants first and blocks child creation until closure finishes", async () => {
  const h = harness(); const parent = await h.spawn(); const child = await h.spawn({}, parent.id);
  const closing = h.request("close", { agentId: parent.id });
  await flush();
  assert.deepEqual(h.chat.cancellations, [child.id]);
  await assert.rejects(h.spawn({}, parent.id), /parent subagent/);
  await assert.rejects(h.spawn({}, child.id), /parent subagent/);
  h.chat.complete(child.id, "cancelled"); await flush();
  assert.deepEqual(h.chat.cancellations, [child.id, parent.id]);
  await assert.rejects(h.spawn({}, parent.id), /parent subagent/);
  h.chat.complete(parent.id, "cancelled");
  assert.equal((await closing).status, "closed");
  assert.equal(h.repository.records.get(child.id).status, "closed");
});

for (const restarted of [false, true]) {
  /** Keeps archived task state separate from later user-driven work in its retained conversation. */
  test("a retained closed chat can create new agents without reopening the old task (restarted: " + restarted + ")", async () => {
    const original = harness(); const archived = await original.spawn();
    original.chat.automaticCancellation = true;
    await original.request("close", { agentId: archived.id });
    const closed = copy(original.repository.records.get(archived.id));
    const h = restarted ? harness([closed]) : original;
    if (restarted) h.chat.created.push(...copy(original.chat.created));
    h.chat.processing.add(archived.chatId);
    const child = await h.spawn({ task: "New work in the retained conversation" }, archived.chatId);
    assert.equal(child.parentChatId, archived.chatId);
    assert.equal(child.status, "running");
    assert.equal(child.runNumber, 1);
    assert.equal(h.chat.latest(child.chatId).request.input.text, "New work in the retained conversation");
    assert.deepEqual(copy(h.repository.records.get(archived.id)), closed);
    await assert.rejects(h.request("send", { agentId: archived.id, message: "Reopen old task", interrupt: false }), /closed or closing/);
    assert.deepEqual(copy((await h.request("list", {}, archived.chatId)).agents.map(agent => agent.id)), [child.id]);
  });
}

/** Reserves concurrent creation capacity before the host can resolve any of the creates. */
test("concurrent creation and follow-up turns share the default capacity limit", async () => {
  const h = harness();
  let release;
  h.chat.createGate = new Promise(resolve => { release = resolve; });
  const pending = Array.from({ length: 64 }, () => h.spawn());
  await flush();
  await assert.rejects(h.spawn(), /concurrency limit reached \(64\)/);
  assert.equal(h.chat.created.length, 64);
  release(); const agents = await Promise.all(pending);
  h.chat.complete(agents[0].id); await flush();
  const extra = await h.spawn();
  assert.equal(extra.id, "child-65");
  await assert.rejects(h.request("send", { agentId: agents[0].id, message: "new turn", interrupt: false }), /concurrency limit reached \(64\)/);
  assert.equal(h.chat.sends.length, 65);
});

/** Keeps the parent alive while a child creation is still waiting for its host acknowledgement. */
test("a parent cannot close across an in-flight child creation", async () => {
  const h = harness(); const parent = await h.spawn();
  let release;
  h.chat.createGate = new Promise(resolve => { release = resolve; });
  const child = h.spawn({}, parent.id); await flush();
  await assert.rejects(h.request("close", { agentId: parent.id }), /child creation/);
  release(); await child;
  h.chat.automaticCancellation = true;
  assert.equal((await h.request("close", { agentId: parent.id })).status, "closed");
});

/** Reports genuine native failures and hook ownership changes without fabricated terminal success. */
test("native errors and consumed turns become explicit failures with truthful receipts", async () => {
  const h = harness(); const one = await h.spawn(); const two = await h.spawn();
  const wait = h.request("wait", { agentIds: [one.id], timeoutMs: 30000 }); await flush();
  h.chat.latest(one.id).reject(new Error("provider failed"));
  const result = await wait;
  assert.equal(result.agents[0].status, "failed");
  assert.match(result.agents[0].error, /provider failed$/);
  assert.equal(result.agents[0].result, null);
  h.chat.latest(two.id).resolve({ chatId: two.id, outcome: { type: "consumed", metadata: { owner: "other-plugin" } } });
  await flush();
  const saved = h.repository.records.get(two.id);
  assert.equal(saved.status, "failed");
  assert.equal(saved.result.outcome.type, "consumed");
  assert.match(saved.error, /not owned/);
});

/** Preserves interrupted execution records and consults actual host state before a new send. */
test("restart exposes lost observation and refuses to overlap an unobserved native turn", async () => {
  const first = harness(); const agent = await first.spawn();
  const saved = copy(first.repository.records.get(agent.id));
  const h = harness([saved]); h.chat.processing.add(agent.id);
  const state = await h.request("list");
  assert.equal(state.agents[0].status, "interrupted");
  assert.match(state.agents[0].error, /observation was lost/);
  assert.equal(state.agents[0].result, null);
  await assert.rejects(h.request("send", { agentId: agent.id, message: "overlap", interrupt: false }), /active execution/);
  assert.equal(h.chat.sends.length, 0);
  const closing = h.request("close", { agentId: agent.id }); await flush();
  assert.deepEqual(h.chat.cancellations, [agent.id]);
  h.chat.processing.delete(agent.id); h.clock.advance(100);
  const closed = await closing;
  assert.equal(closed.status, "closed");
  assert.equal(closed.result, null);
});

/** Confirms that valid later commands remain possible after an explicitly rejected control. */
test("invalid authored parameters fail before any chat is created", async () => {
  const h = harness();
  await assert.rejects(h.spawn({ task: " " }), /nonblank/);
  await assert.rejects(h.spawn({ participantId: "" }), /nonblank/);
  assert.equal(h.chat.created.length, 0);
  const agent = await h.spawn();
  await assert.rejects(h.request("send", { agentId: agent.id, message: " ", interrupt: true }), /nonblank/);
  assert.equal(h.chat.cancellations.length, 0);
});

/** Rejects mismatched or malformed native receipts. */
test("foreign receipt and invalid status cannot complete the task", async () => {
  const h = harness(); const one = await h.spawn(); const two = await h.spawn();
  h.chat.latest(one.id).resolve({ chatId: "foreign" });
  h.chat.latest(two.id).resolve({ chatId: two.id, outcome: { type: "committed", status: "invalid" } });
  await flush();
  assert.match(h.repository.records.get(one.id).error, /different conversation/);
  assert.match(h.repository.records.get(two.id).error, /invalid status/);
});

test("a synchronous native stream setup failure settles and remains inspectable", async () => {
  const h = harness();
  h.chat.send = () => { throw new Error("native setup rejected"); };
  const agent = await h.spawn(); await flush();
  const state = await h.request("wait", { agentIds: [agent.id], timeoutMs: 30000 });
  assert.equal(state.agents[0].status, "failed");
  assert.match(state.agents[0].error, /native setup rejected/);
  assert.equal(state.agents[0].result, null);
  assert.equal((await h.request("close", { agentId: agent.id })).status, "closed");
});

/** Ensures infrastructure failures are neither retried as task saves nor hidden by wait timeouts. */
test("failed persistence rejects current and later waits without retrying the write", async () => {
  const h = harness(); const agent = await h.spawn();
  const waiting = h.request("wait", { agentIds: [agent.id], timeoutMs: 30000 }); await flush();
  let writes = 0;
  h.repository.save = async () => { writes++; throw new Error("storage unavailable"); };
  const rejected = assert.rejects(waiting, /storage unavailable/);
  h.chat.complete(agent.id);
  await rejected; await flush();
  assert.equal(writes, 1);
  assert.equal(h.errors.length, 1);
  assert.equal(h.clock.timers.size, 0);
  await assert.rejects(h.request("wait", { agentIds: [agent.id], timeoutMs: 30000 }), /storage unavailable/);
  assert.equal(writes, 1);
});

test('conditional close fences only completed, idle agents without cancelling work', async () => {
  const h = harness(), agent = await h.spawn();
  await assert.rejects(h.request('close_if_completed', {agentId: agent.id}), /not completed/);
  assert.equal(h.chat.cancellations.length, 0);
  h.chat.complete(agent.id); await flush();
  assert.equal((await h.request('close_if_completed', {agentId: agent.id})).status, 'closed');
  await assert.rejects(h.request('send', {agentId:agent.id, message:'later', interrupt:false}), /closed/);
  await assert.rejects(h.spawn({}, agent.id), /parent subagent/);
  assert.equal(h.chat.cancellations.length, 0);
});

test('conditional close refuses unclosed descendants and active native execution', async () => {
  const h = harness(), parent = await h.spawn(), child = await h.spawn({}, parent.id);
  h.chat.complete(parent.id); await flush();
  await assert.rejects(h.request('close_if_completed', {agentId:parent.id}), /retained children/);
  assert.equal(h.chat.cancellations.length, 0);
  h.chat.complete(child.id); await flush();
  await h.request('close_if_completed',{agentId:child.id},parent.id);
  await assert.rejects(h.request('close_if_completed',{agentId:parent.id}), /retained children/);
  const lone=await h.spawn(); h.chat.complete(lone.id); await flush();
  h.chat.processing.add(lone.id);
  await assert.rejects(h.request('close_if_completed',{agentId:lone.id}), /still processing/);
  assert.equal(h.chat.cancellations.length, 0);
  h.chat.processing.delete(lone.id);
  assert.equal((await h.request('close_if_completed',{agentId:lone.id})).status,'closed');
});

test('recovery fence persists across a manager restart', async () => {
  const original=harness(), agent=await original.spawn(); original.chat.complete(agent.id); await flush();
  await original.request('close_if_completed',{agentId:agent.id});
  const restarted=harness([...original.repository.records.values()]);
  await assert.rejects(restarted.spawn({},agent.id),/parent subagent/);
  await assert.rejects(restarted.request('send',{agentId:agent.id,message:'new work',interrupt:false}),/closed/);
});

/** A promoted native conversation is no longer addressable by its former parent. */
test("native membership changes revoke stale manager controls", async () => {
  const h = harness(); const agent = await h.spawn();
  h.repository.records.delete(agent.id);
  assert.deepEqual(copy((await h.request("list")).agents), []);
  await assert.rejects(h.request("close", {agentId:agent.id}), /does not belong/);
  assert.equal(h.chat.cancellations.length, 0);
});

/** A hung model stream is cancelled after idle timeout and force-settled when native send never resolves. */
test("watchdog cancels and force-settles a hung model turn and releases capacity", async () => {
  const h = harness(); h.repository.limit = 1;
  const agent = await h.spawn();
  h.chat.latest(agent.id).parts = [part("t1", "thinking", "partial thought")];
  await flush();
  // Advance past model idle timeout (5 min) in small chunks so async watchdog ticks run.
  for (let step = 0; step < 16; step++) { h.clock.advance(20_000); await flush(); }
  assert.ok(h.chat.cancellations.includes(agent.id), "watchdog should request native cancellation");
  // Native send never settles even after cancellation: grace period (20s) expires and forces failed.
  for (let step = 0; step < 4; step++) { h.clock.advance(20_000); await flush(); }
  const record = h.manager.agents.get(agent.id);
  assert.equal(record.status, "failed");
  assert.match(record.error, /stalled/i);
  assert.equal((await h.manager.capacity()).active, 0);
  // A subsequent turn starts normally on the released slot.
  const next = await h.spawn();
  h.chat.complete(next.id); await flush();
  assert.equal(h.manager.agents.get(next.id).status, "completed");
});

/** A turn in a long tool call (kind=tool_call) is given the 20-minute tool budget instead of 5-minute model budget. */
test("watchdog does not kill a long-running tool call at five minutes", async () => {
  const h = harness();
  const agent = await h.spawn();
  h.chat.latest(agent.id).parts = [part("tc1", "tool_call", "compile")];
  await flush();
  for (let step = 0; step < 18; step++) { h.clock.advance(20_000); await flush(); }
  assert.equal(h.chat.cancellations.length, 0);
  assert.equal(h.manager.agents.get(agent.id).status, "running");
  h.chat.complete(agent.id); await flush();
  assert.equal(h.manager.agents.get(agent.id).status, "completed");
});

/** close_agent never hangs forever when native cancellation acknowledges but the send never settles. */
test("close agent force-settles a turn that ignores cancellation", async () => {
  const h = harness();
  const agent = await h.spawn();
  const closing = h.request("close", { agentId: agent.id });
  await flush();
  for (let step = 0; step < 4; step++) { h.clock.advance(10_000); await flush(); }
  const result = await closing;
  assert.equal(result.status, "closed");
  assert.equal(h.manager.agents.get(agent.id).status, "closed");
});
