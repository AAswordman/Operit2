import test from "node:test";
import assert from "node:assert/strict";
import { access, mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createRequire } from "node:module";
import { runInThisContext } from "node:vm";

const require = createRequire(import.meta.url);
const { newNode } = require("../../dist/model.js");

/** A failed durable schedule write must not run a tool or poison future edits. */
test("workflow persistence resumes after a transient host write failure", async () => {
  const root = await mkdtemp(join(tmpdir(), "workflow-write-recovery-"));
  const configPath = join(root, "workflows.json");
  let failNext = false;
  let failedWrites = 0;
  const calls = [];
  globalThis.__operit_call_runtime_ref = { getPluginConfigDir: () => root };
  globalThis.__operitExpose = (name, value) => { globalThis[name] = value; };
  // Run the real JavaScript bridge's debounced, serialized PluginConfig with
  // disk-backed host methods, not a stub that resolves every flush.
  globalThis.Tools = { Files: {
    async exists(path) { try { await access(path); return { exists: true }; } catch (error) { if (error.code !== "ENOENT") throw error; return { exists: false }; } },
    async read(path) { return { content: await readFile(path, "utf8") }; },
    async mkdir(path) { await mkdir(path, { recursive: true }); return { successful: true }; },
    async write(path, content) {
      assert.equal(path, configPath);
      if (failNext) { failNext = false; failedWrites++; return { successful: false, details: "fixture: temporary disk write failure" }; }
      await writeFile(path, content);
      return { successful: true };
    },
  } };
  globalThis.toolCall = async (name, params) => { calls.push({ name, params }); return "ok"; };
  const script = await readFile(new URL("../../../../../../core/crates/plugin/javascript-bridge/src/javascript/PluginConfig.script.js", import.meta.url), "utf8");
  runInThisContext(script, { filename: "PluginConfig.script.js" });
  const { dispatch, trigger } = require("../../dist/service.js");
  const persisted = async () => JSON.parse(await readFile(configPath, "utf8"));
  const withAction = (workflow, schedule, name) => {
    const triggerNode = newNode("trigger"), action = newNode("execute");
    if (schedule) {
      triggerNode.triggerType = "schedule";
      triggerNode.triggerConfig = { enabled: "true", repeat: "false", schedule_type: "specific_time", specific_time: "2020-01-01 00:00:00" };
    }
    action.actionType = name;
    return { ...workflow, nodes: [triggerNode, action], connections: [{ id: `edge-${name}`, sourceNodeId: triggerNode.id, targetNodeId: action.id, condition: null }] };
  };
  try {
    const created = await dispatch({ action: "create", name: "scheduled", description: "" });
    await dispatch({ action: "save", workflow: withAction(created.workflows.at(-1), true, "scheduled-fixture") });
    assert.equal(Object.keys((await persisted()).fired).length, 0);
    failNext = true;
    await assert.rejects(trigger("schedule"), /temporary disk write failure/);
    assert.equal(failedWrites, 1);
    assert.deepEqual(calls, [], "failed firing receipt must not invoke a tool");
    assert.equal(Object.keys((await persisted()).fired).length, 0);

    // A new action must resolve only after the SDK writes to disk; simply
    // waiting for its debounce while rejecting all service requests is wrong.
    const recovered = await dispatch({ action: "create", name: "manual", description: "" });
    const manual = recovered.workflows.find(workflow => workflow.name === "manual");
    assert.ok(manual);
    assert.ok((await persisted()).workflows.some(workflow => workflow.id === manual.id));
    await dispatch({ action: "save", workflow: withAction(manual, false, "manual-fixture") });
    const completed = await dispatch({ action: "run", id: manual.id, triggerId: null, extras: {} });
    assert.equal(completed.runs.find(run => run.workflowId === manual.id).status, "SUCCESS");
    assert.equal((await persisted()).runs.find(run => run.workflowId === manual.id).status, "SUCCESS");
    assert.deepEqual(calls, [{ name: "manual-fixture", params: {} }]);
    assert.equal(failedWrites, 1);
  } finally {
    // Drain any SDK debounce even on the baseline's failing assertion.
    const config = await PluginConfig.use("workflows", {});
    await PluginConfig.flush(config).catch(() => {});
    await rm(root, { recursive: true, force: true });
  }
});
