import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const { buildSync } = createRequire(new URL("../../../buildin/workflow/package.json", import.meta.url))("esbuild");
const bundle = buildSync({ entryPoints: [fileURLToPath(new URL("../src/main.ts", import.meta.url))],
  bundle: true, format: "cjs", platform: "neutral", target: "es2020", write: false });

function runtime(speak, toast) {
  const module = { exports: {} }, spoken = [], cancelled = [], hooks = {};
  const ToolPkg = {
    registerInputMenuTogglePlugin(def) { hooks.menu = def.function; },
    registerChatResponseHook(def) { hooks.response = def.function; },
  };
  const Tts = {
    async speak(request) { spoken.push(request); await speak?.(request); },
    async cancel(id) { cancelled.push(id); },
  };
  vm.runInNewContext(bundle.outputFiles[0].text, { module, ToolPkg, Tools: { Tts, System: { toast } }, getLang: () => "zh",
    PluginConfig: { async use(_, defaults) { return defaults; }, async flush() {} } });
  module.exports.registerToolPkg();
  const menu = (action = "toggle") => hooks.menu({ eventPayload: { action, chatId: "a", toggleId: "streaming_tts.enabled" } });
  const send = (event, content = "", messageTimestamp = 1, chatId = "a") => hooks.response({ event, eventPayload: {
    chatId, messageTimestamp, variantIndex: 0, parts: [{ kind: "thinking", content: "思考。" },
      { kind: "markdown", content }, { kind: "tool_result", content: "工具。" }] } });
  return { menu, send, spoken, cancelled, texts: () => spoken.map(r => r.text) };
}

test("per-chat opt-in observes without taking display, reads before finish and flushes once", async () => {
  const r = runtime();
  assert.equal((await r.menu("create")).toggles[0].isChecked, false);
  assert.equal(await r.send("started"), false);
  await r.menu();
  assert.equal(await r.send("started", "", 1, "b"), false);
  assert.equal((await r.send("started")).observe, true);
  await r.send("snapshot", "你好。明");
  assert.deepEqual(r.texts(), ["你好。"]);
  await r.send("snapshot", "你好。明天");
  await r.send("finished", "你好。明天见");
  await r.send("closed");
  assert.deepEqual(r.texts(), ["你好。", "明天见"]);
  assert.deepEqual(r.cancelled, []);
  await r.menu();
  assert.deepEqual(r.cancelled, [r.spoken[1].playbackId]);
});

test("decimal fragments, code fences, links and long Unicode sentences", async () => {
  const r = runtime();
  await r.menu();
  await r.send("started");
  await r.send("snapshot", "温度 3.");
  assert.deepEqual(r.texts(), []);
  const head = "温度 3.5。\n```ts\nsecret();";
  await r.send("snapshot", head);
  const body = head + "\n```\n**看**[这里](https://example.org)。" + "好".repeat(49) + "🙂";
  await r.send("snapshot", body);
  assert.deepEqual(r.texts(), ["温度 3.5。", "看这里。", "好".repeat(49) + "🙂"]);
  await r.send("finished", body + "尾句");
  assert.equal(r.texts().at(-1), "尾句");
});

test("cancellation and replacement discard stale callbacks and only cancel owned playback", async () => {
  const r = runtime();
  await r.menu();
  await r.send("started");
  await r.send("snapshot", "第一句。");
  await r.send("started", "", 2);
  await r.send("finished", "第一句。旧尾句");
  await r.send("closed");
  await r.send("snapshot", "新回复。", 2);
  await r.send("closed", "", 2);
  assert.deepEqual(r.texts(), ["第一句。", "新回复。"]);
  assert.deepEqual(r.cancelled, r.spoken.map(r => r.playbackId));
  assert.ok(r.spoken.every(r => !r.interrupt));
});

test("a URL split after its scheme never becomes an irreversible spoken prefix", async () => {
  const r = runtime();
  await r.menu();
  await r.send("started");
  await r.send("snapshot", "地址 https:");
  await r.send("snapshot", "地址 https://example.org。");
  await r.send("finished", "地址 https://example.org。再见");
  assert.deepEqual(r.texts(), ["地址  。", "再见"]);
});

test("speech failure leaves chat intact and does not retry on later snapshots", async () => {
  const messages = [];
  const r = runtime(async () => { throw new Error("no voice"); }, async message => messages.push(message));
  await r.menu();
  await r.send("started");
  await r.send("snapshot", "你好。");
  await r.send("finished", "你好。再见。");
  assert.deepEqual(r.texts(), ["你好。"]);
  assert.equal(messages.length, 1);
});

test("switching off while speech is starting prevents queued sentences", async () => {
  let release;
  const r = runtime(() => new Promise(resolve => { release = resolve; }));
  await r.menu();
  await r.send("started");
  const pending = r.send("snapshot", "第一句。第二句。");
  await r.menu();
  release();
  await pending;
  assert.deepEqual(r.texts(), ["第一句。"]);
  assert.deepEqual(r.cancelled, [r.spoken[0].playbackId]);
});
