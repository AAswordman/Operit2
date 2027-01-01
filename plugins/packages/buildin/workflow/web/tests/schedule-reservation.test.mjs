import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { mkdtemp, mkdir, readFile, writeFile, access, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runInThisContext } from "node:vm";

const require = createRequire(import.meta.url);
const root = await mkdtemp(join(tmpdir(), "operit-workflow-reservation-"));
const file = join(root, "workflows.json");
let writeGate;

/** A real disk-backed SDK fixture with a controllable host write boundary. */
globalThis.__operit_call_runtime_ref = { getPluginConfigDir: () => root };
globalThis.__operitExpose = (name, value) => { globalThis[name] = value; };
globalThis.Tools = {
  Files: {
    async exists(path) {
      try { await access(path); return { exists: true }; }
      catch (error) { if (error.code === "ENOENT") return { exists: false }; throw error; }
    },
    async read(path) { return { content: await readFile(path, "utf8") }; },
    async mkdir(path) { await mkdir(path, { recursive: true }); return { successful: true }; },
    async write(path, content) {
      const gate = writeGate;
      if (gate && gate.matches(JSON.parse(content))) {
        writeGate = undefined;
        gate.entered();
        await gate.wait;
      }
      await writeFile(path, content, "utf8");
      return { successful: true };
    },
  },
};
const sdk = new URL(
  "../../../../../../core/crates/plugin/javascript-bridge/src/javascript/PluginConfig.script.js",
  import.meta.url,
);
runInThisContext(await readFile(sdk, "utf8"));
const { dispatch, trigger } = require("../../dist/service.js");
const { newNode } = require("../../dist/model.js");

test.after(async () => {
  writeGate?.release();
  await rm(root, { recursive: true, force: true });
});

function deferred() {
  let resolve;
  const promise = new Promise((done) => { resolve = done; });
  return { promise, resolve };
}

/** Blocks the first write that contains this workflow's schedule receipt. */
function blockReceipt(id) {
  const entered = deferred(), release = deferred();
  writeGate = {
    matches: (db) => Object.keys(db.fired).some((key) => key.startsWith(id + ":")),
    entered: entered.resolve,
    wait: release.promise,
    release: release.resolve,
  };
  return { entered: entered.promise, release: release.resolve };
}

function outcome(promise) {
  return promise.then(
    (value) => ({ ok: true, value }),
    (error) => ({ ok: false, error }),
  );
}

async function waitFor(check) {
  const end = Date.now() + 5000;
  while (Date.now() < end) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error("Timed out waiting for workflow state");
}

async function create(name, scheduledTool, manualTool) {
  const created = await dispatch({ action: "create", name, description: "" });
  const workflow = created.workflows.at(-1);
  const scheduled = newNode("trigger");
  scheduled.triggerType = "schedule";
  scheduled.triggerConfig = {
    enabled: "true",
    repeat: "false",
    schedule_type: "specific_time",
    specific_time: "2000-01-01 00:00:00",
  };
  const action = newNode("execute");
  action.actionType = scheduledTool;
  workflow.nodes = [scheduled, action];
  workflow.connections = [{
    id: name + "-scheduled",
    sourceNodeId: scheduled.id, targetNodeId: action.id, condition: null,
  }];
  if (manualTool !== undefined) {
    const manual = newNode("trigger");
    const manualAction = newNode("execute");
    manualAction.actionType = manualTool;
    workflow.nodes.push(manual, manualAction);
    workflow.connections.push({
      id: name + "-manual",
      sourceNodeId: manual.id, targetNodeId: manualAction.id, condition: null,
    });
  }
  const saved = await dispatch({ action: "save", workflow });
  return { workflow: saved.workflows.find((item) => item.id === workflow.id), scheduledId: scheduled.id };
}

async function persistedReceipts(id) {
  const db = JSON.parse(await readFile(file, "utf8"));
  return Object.keys(db.fired).filter((key) => key.startsWith(id + ":"));
}

/** A paused firing receipt must reserve the run before a manual start can enter. */
test("a pending schedule receipt cannot lose its firing to a concurrent manual run", { timeout: 10000 }, async () => {
  const { workflow } = await create("Scheduled versus manual", "schedule_fixture", "manual_fixture");
  const calls = [];
  const manualTool = deferred();
  globalThis.toolCall = async (name) => {
    calls.push(name);
    if (name === "manual_fixture") await manualTool.promise;
    return "ok";
  };
  const gate = blockReceipt(workflow.id);
  const scheduled = outcome(trigger("schedule"));
  let manual;
  try {
    await gate.entered;
    let manualResult;
    manual = outcome(dispatch({ action: "run", id: workflow.id, triggerId: null, extras: {} }))
      .then((result) => (manualResult = result));
    // Either the conflicting call was rejected, or unchanged main has already
    // created a RUNNING manual record behind the blocked receipt write.
    await waitFor(async () => manualResult !== undefined || (await dispatch({ action: "list" })).runs
      .some((run) => run.workflowId === workflow.id && run.status === "RUNNING"));
    gate.release();
    const scheduledResult = await scheduled;
    manualTool.resolve();
    const result = await manual;
    assert.equal(scheduledResult.ok, true, "the committed firing must execute");
    assert.equal(result.ok, false, "another run cannot take a reserved slot");
    assert.match(String(result.error), /正在执行/);
    assert.deepEqual(calls, ["schedule_fixture"]);
    assert.equal((await persistedReceipts(workflow.id)).length, 1);
    await trigger("schedule");
    assert.deepEqual(calls, ["schedule_fixture"], "one-shot firing must not replay");
  } finally {
    gate.release();
    manualTool.resolve();
    await Promise.allSettled([scheduled, ...(manual ? [manual] : [])]);
    await dispatch({ action: "delete", ids: [workflow.id] });
  }
});

/** An already reserved schedule cannot be edited or deleted during its receipt write. */
test("a schedule reservation closes the save and delete gap before execution", { timeout: 10000 }, async () => {
  const { workflow } = await create("Reserved edits", "reserved_fixture");
  const calls = [];
  globalThis.toolCall = async (name) => { calls.push(name); return "ok"; };
  const gate = blockReceipt(workflow.id);
  const scheduled = outcome(trigger("schedule"));
  let editing, deleting;
  try {
    await gate.entered;
    let editResult, deleteResult;
    const edited = { ...workflow, name: "Should not replace a reserved graph" };
    editing = outcome(dispatch({ action: "save", workflow: edited })).then((result) => (editResult = result));
    deleting = outcome(dispatch({ action: "delete", ids: [workflow.id] })).then((result) => (deleteResult = result));
    await waitFor(async () => (editResult !== undefined && deleteResult !== undefined) ||
      !(await dispatch({ action: "list" })).workflows.some((item) => item.id === workflow.id));
    gate.release();
    const [run, saved, deleted] = await Promise.all([scheduled, editing, deleting]);
    assert.equal(run.ok, true);
    assert.equal(saved.ok, false);
    assert.equal(deleted.ok, false);
    assert.deepEqual(calls, ["reserved_fixture"]);
    assert.equal((await persistedReceipts(workflow.id)).length, 1);
  } finally {
    gate.release();
    await Promise.allSettled([scheduled, ...(editing ? [editing] : []), ...(deleting ? [deleting] : [])]);
    await dispatch({ action: "delete", ids: [workflow.id] });
  }
});

/** A later workflow's currently saved trigger, not the earlier sweep snapshot, determines due time. */
test("a schedule sweep rechecks a later workflow after an earlier run finishes", { timeout: 10000 }, async () => {
  const first = await create("First schedule", "first_fixture");
  const second = await create("Later schedule", "second_fixture");
  const firstEntered = deferred(), firstTool = deferred();
  const calls = [];
  globalThis.toolCall = async (name) => {
    calls.push(name);
    if (name === "first_fixture") { firstEntered.resolve(); await firstTool.promise; }
    return "ok";
  };
  const sweep = outcome(trigger("schedule"));
  try {
    await firstEntered.promise;
    const changed = structuredClone(second.workflow);
    changed.nodes.find((node) => node.id === second.scheduledId).triggerConfig.specific_time = "2099-01-01 00:00:00";
    await dispatch({ action: "save", workflow: changed });
    firstTool.resolve();
    const result = await sweep;
    assert.equal(result.ok, true);
    assert.deepEqual(calls, ["first_fixture"], "the edited future schedule is no longer due");
    assert.equal((await persistedReceipts(second.workflow.id)).length, 0, "do not consume the old receipt");
  } finally {
    firstTool.resolve();
    await sweep;
    await dispatch({ action: "delete", ids: [first.workflow.id, second.workflow.id] });
  }
});

/** Two simultaneous sweeps must not consume a second receipt while one workflow is reserved. */
test("overlapping clock sweeps preserve both serial schedule firings", { timeout: 10000 }, async () => {
  const { workflow } = await create("Two schedules", "first_clock_fixture");
  const second = newNode("trigger");
  second.triggerType = "schedule";
  second.triggerConfig = {
    enabled: "true", repeat: "false", schedule_type: "specific_time",
    specific_time: "2000-01-01 00:00:00",
  };
  const action = newNode("execute");
  action.actionType = "second_clock_fixture";
  workflow.nodes.push(second, action);
  workflow.connections.push({
    id: "second-clock-edge", sourceNodeId: second.id, targetNodeId: action.id, condition: null,
  });
  await dispatch({ action: "save", workflow });
  const firstTool = deferred(), calls = [];
  globalThis.toolCall = async (name) => {
    calls.push(name);
    if (name === "first_clock_fixture") await firstTool.promise;
    return "ok";
  };
  const gate = blockReceipt(workflow.id);
  const first = outcome(trigger("schedule"));
  let concurrent;
  try {
    await gate.entered;
    let concurrentResult;
    concurrent = outcome(trigger("schedule")).then((result) => (concurrentResult = result));
    const config = await PluginConfig.use("workflows", {});
    await waitFor(() => concurrentResult !== undefined ||
      Object.keys(config.fired).filter((key) => key.startsWith(workflow.id + ":")).length === 2);
    gate.release();
    const secondResult = await concurrent;
    firstTool.resolve();
    const firstResult = await first;
    assert.equal(secondResult.ok, true);
    assert.equal(firstResult.ok, true);
    assert.deepEqual(calls, ["first_clock_fixture", "second_clock_fixture"]);
    assert.equal((await persistedReceipts(workflow.id)).length, 2);
  } finally {
    gate.release();
    firstTool.resolve();
    await Promise.allSettled([first, ...(concurrent ? [concurrent] : [])]);
    await dispatch({ action: "delete", ids: [workflow.id] });
  }
});

/** A genuinely busy workflow is skipped without consuming its due receipt. */
test("a schedule deferred by a running manual node remains due afterwards", { timeout: 10000 }, async () => {
  const { workflow } = await create("Busy manual", "later_clock_fixture", "busy_manual_fixture");
  const entered = deferred(), release = deferred(), calls = [];
  globalThis.toolCall = async (name) => {
    calls.push(name);
    if (name === "busy_manual_fixture") { entered.resolve(); await release.promise; }
    return "ok";
  };
  const manual = outcome(dispatch({ action: "run", id: workflow.id, triggerId: null, extras: {} }));
  try {
    await entered.promise;
    await trigger("schedule");
    assert.deepEqual(calls, ["busy_manual_fixture"]);
    assert.equal((await persistedReceipts(workflow.id)).length, 0);
    release.resolve();
    assert.equal((await manual).ok, true);
    await trigger("schedule");
    assert.deepEqual(calls, ["busy_manual_fixture", "later_clock_fixture"]);
    assert.equal((await persistedReceipts(workflow.id)).length, 1);
  } finally {
    release.resolve();
    await manual;
    await dispatch({ action: "delete", ids: [workflow.id] });
  }
});
