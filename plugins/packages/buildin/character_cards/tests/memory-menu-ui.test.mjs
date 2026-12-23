import assert from "node:assert/strict";
import test from "node:test";
import { readFile, writeFile } from "node:fs/promises";
import { selectorEnvironment } from "./selector-environment.mjs";
import { mountRegisteredComposeRoute, composeNodes, keyedNode } from "./selector-render.mjs";
import { plain } from "./runtime.mjs";
import { createMemoryJobsHarness, CONTROLLED_CHAT_ID, CONTROLLED_OWNER } from "./memory-jobs-runtime.mjs";

/** Records timers so menu tests can reject background polling. */
function timers() {
  const pending = [];
  return { pending, globals: { setTimeout(callback, delay) { pending.push({ callback, delay }); return pending.length; }, clearTimeout() {} } };
}
/** Mounts the registered memory menu for one supplied chat. */
function menu(runtime, chatId) { return mountRegisteredComposeRoute(runtime, null, "chat-input-memory", { chatId, input: {} }); }
/** Collects text from the real rendered Compose tree. */
function texts(tree) { return composeNodes(tree, node => node.type === "Text").map(node => node.props.text); }
/** Requires exactly one Switch inside a keyed row and returns its real props. */
function rowSwitch(tree, key) {
  const found = [];
  (function visit(node) { if (node.type === "Switch") found.push(node); for (const child of node.children ?? []) visit(child); })(keyedNode(tree, key));
  assert.equal(found.length, 1, "Expected one switch row: " + key);
  return found[0];
}

/** Switches between the live menu views and reads the newly rendered tree. */
async function navigate(ui, key = "memory-settings") {
  await ui.dispatch(keyedNode(ui.render().tree, key).props.onClick);
  return ui.render().tree;
}

test("character shortcuts and global memory settings keep independent state", async t => {
  const clock = timers(), runtime = await selectorEnvironment(t, {}, clock.globals);
  await runtime.seedBinding("selector-chat", { version: 1, selection: "card:default" });
  const entries = runtime.navigation.filter(entry => entry.surface === "chat_input_menu_sections");
  assert.equal(entries.length, 1); assert.equal(entries[0].route, "toolpkg:com.operit.character_cards:ui:chat-input-memory");
  const ui = menu(runtime, "selector-chat"); await ui.load(); let tree = ui.render().tree;
  assert.deepEqual(texts(tree), ["记忆", "自动回忆已开"]);
  const summary = plain(tree);
  tree = await navigate(ui, "memory-summary");
  assert.deepEqual(texts(tree), ["记忆", "自动回忆", "整理本次对话", "记忆设置"]);
  const shortcuts = plain(tree);
  assert.equal(rowSwitch(tree, "memory-characterRecall").props.checked, true);
  tree = await navigate(ui);
  const settings = plain(tree);
  assert.deepEqual(texts(tree), ["全局记忆设置", "提供用户资料", "自动整理记忆", "允许角色自动回忆", "每次最多回忆", "3", "允许重复回忆", "记忆状态"]);
  for (const control of composeNodes(tree, node => node.type === "Switch")) {
    assert.equal(control.props.width, 34); assert.equal(control.props.height, 24);
  }
  for (const key of ["memory-userDescriptionEnabled", "memory-autoUpdateEnabled", "memory-memoryRecall"]) assert.equal(rowSwitch(tree, key).props.checked, true);
  assert.equal(rowSwitch(tree, "memory-memoryRecallRepeat").props.checked, false);
  const slider = keyedNode(tree, "memory-recall-limit");
  assert.deepEqual([slider.type, slider.props.min, slider.props.max, slider.props.value], ["Slider", 1, 50, 3]);
  await ui.dispatch(slider.props.onValueChange, 5); tree = ui.render().tree;
  assert.equal(keyedNode(tree, "memory-recall-limit").props.value, 5);
  assert.equal((await runtime.web({ action: "readMemoryRecallSettings" })).limit, 3);
  await ui.dispatch(keyedNode(tree, "memory-recall-limit").props.onValueChangeFinished, 5); tree = ui.render().tree;
  assert.deepEqual(plain(await runtime.web({ action: "readMemoryRecallSettings" })), { enabled: true, limit: 5, allowRepeated: false });
  await ui.dispatch(keyedNode(tree, "memory-memoryRecallRepeat").props.onClick); tree = ui.render().tree;
  assert.deepEqual(plain(await runtime.web({ action: "readMemoryRecallSettings" })), { enabled: true, limit: 5, allowRepeated: true });
  await ui.dispatch(keyedNode(tree, "memory-memoryRecallRepeat").props.onClick); tree = ui.render().tree;
  await ui.dispatch(keyedNode(tree, "memory-recall-limit").props.onValueChange, 3);
  await ui.dispatch(keyedNode(ui.render().tree, "memory-recall-limit").props.onValueChangeFinished, 3); tree = ui.render().tree;
  assert.deepEqual(plain(await runtime.web({ action: "readMemoryRecallSettings" })), { enabled: true, limit: 3, allowRepeated: false });
  tree = await navigate(ui, "memory-back");
  await ui.dispatch(keyedNode(tree, "memory-characterRecall").props.onClick); tree = ui.render().tree;
  assert.equal(rowSwitch(tree, "memory-characterRecall").props.checked, false);
  assert.deepEqual(texts(await navigate(ui, "memory-collapse")), ["记忆", "自动回忆已关"]);
  await navigate(ui, "memory-summary");
  assert.equal(plain((await runtime.web({ action: "getCharacter", id: "default" })).memoryRecallEnabled), false);
  await navigate(ui);
  await navigate(ui, "memory-memoryRecall");
  tree = await navigate(ui, "memory-back");
  assert.deepEqual(texts(tree), ["记忆", "全局自动回忆已关闭", "整理本次对话", "记忆设置"]);
  await navigate(ui);
  await navigate(ui, "memory-memoryRecall");
  tree = await navigate(ui, "memory-back");
  assert.equal(rowSwitch(tree, "memory-characterRecall").props.checked, false);
  await ui.dispatch(keyedNode(tree, "memory-characterRecall").props.onClick); tree = ui.render().tree;
  assert.equal(rowSwitch(tree, "memory-characterRecall").props.checked, true);
  assert.equal(plain((await runtime.web({ action: "getCharacter", id: "default" })).memoryRecallEnabled), true);
  if (process.env.OPERIT_EXPORT_MEMORY_MENU_FIXTURE === "1") {
    const header = mountRegisteredComposeRoute(runtime, null, "chat-input-menu", { chatId: "selector-chat", input: {} });
    await header.load();
    const character = plain(header.render().tree);
    await writeFile(new URL("../../../../../apps/flutter/app/test/fixtures/native_memory_menu.json", import.meta.url), JSON.stringify({ character, summary, shortcuts, settings }, null, 2) + "\n");
  }
  await navigate(ui);
  tree = await navigate(ui, "memory-autoUpdateEnabled");
  assert.equal(rowSwitch(tree, "memory-autoUpdateEnabled").props.checked, false);
  await navigate(ui, "memory-userDescriptionEnabled");
  await navigate(ui, "memory-autoUpdateEnabled");
  assert.deepEqual(plain(await runtime.web({ action: "readGlobalMemoryPreferences" })), { userDescriptionEnabled: false, autoUpdateEnabled: true });
  const next = menu(runtime, "selector-chat"); await next.load(); await navigate(next, "memory-summary"); assert.equal(rowSwitch(await navigate(next), "memory-userDescriptionEnabled").props.checked, false);
  assert.deepEqual(clock.pending, []);
});

for (const selection of [null, "model:chat", "group:controlled-group", "card:missing-character"]) {
  /** Keeps conversations without a single character owner out of the role-memory controls. */
  test(`memory menu omits role-memory controls for selection ${selection}`, async t => {
    const clock = timers(), runtime = await selectorEnvironment(t, {}, clock.globals);
    if (selection !== null) await runtime.seedBinding("selector-chat", { version: 1, selection });
    const ui = menu(runtime, "selector-chat"); await ui.load();
    const tree = ui.render().tree;
    assert.equal(tree.props.key, "memory-menu-unavailable");
    assert.deepEqual(texts(tree), []);
    assert.deepEqual(composeNodes(tree,
      /** Finds actions that must not be exposed without a character memory owner. */
      node => node.props.onClick !== undefined || node.props.onLoad !== undefined,
    ), []);
    assert.deepEqual(clock.pending, []);
  });
}

test("memory info reads fresh queue status on demand without background polling", async t => {
  const clock = timers(), harness = await createMemoryJobsHarness(t), runtime = harness.openRuntime(clock.globals);
  await runtime.initialize(); await runtime.bind();
  const ui = menu(runtime, CONTROLLED_CHAT_ID); await ui.load();
  await navigate(ui, "memory-summary");
  await navigate(ui);
  const idle = await ui.dispatch(keyedNode(ui.render().tree, "memory-info").props.onClick);
  assert.equal(idle.actionResult.input.description, "目前没有需要整理的内容。");
  await runtime.enqueueReplies();
  const result = await ui.dispatch(keyedNode(ui.render().tree, "memory-info").props.onClick);
  const queue = await runtime.web({ action: "readMemoryAutoSaveStatus", ownerKey: CONTROLLED_OWNER });
  assert.equal(queue.pendingCandidates, 5); assert.equal(queue.pendingChats, 1);
  const description = `待整理 5 条，来自 1 个对话。\n下次检查：约 ${queue.minutesUntilNextRun} 分钟后`;
  assert.deepEqual(plain(result.actionResult), { type: "toolpkg.ui.present", routeId: "toolpkg:com.operit.character_cards:ui:memory-status", input: { description } });
  const dialog = mountRegisteredComposeRoute(runtime, { requestId: "memory-status-test", input: result.actionResult.input }, "memory-status");
  const tree = dialog.render().tree;
  assert.equal(tree.type, "AlertDialog"); assert.equal(tree.props.title, "记忆状态"); assert.equal(tree.props.text, description);
  if (process.env.OPERIT_EXPORT_MEMORY_MENU_FIXTURE === "1") {
    const target = new URL("../../../../../apps/flutter/app/test/fixtures/native_memory_menu.json", import.meta.url);
    const fixture = JSON.parse(await readFile(target, "utf8")); fixture.status = plain(tree);
    await writeFile(target, JSON.stringify(fixture, null, 2) + "\n");
  }
  await navigate(ui, "memory-autoUpdateEnabled");
  const paused = await ui.dispatch(keyedNode(ui.render().tree, "memory-info").props.onClick);
  assert.equal(paused.actionResult.input.description, "待整理 5 条，来自 1 个对话。\n自动整理已关闭。你仍可手动整理本次对话。");
  assert.equal(tree.props.confirmText, "关闭"); assert.equal(tree.props.dismissText, undefined);
  assert.deepEqual(plain((await dialog.dispatch(tree.props.onConfirm)).actionResult), { type: "toolpkg.presentation.cancel", requestId: "memory-status-test" });
  assert.deepEqual(clock.pending, []);
});

test("manual menu action runs real extraction while automatic updates are off and reports original snackbar text", async t => {
  const clock = timers(), harness = await createMemoryJobsHarness(t), runtime = harness.openRuntime(clock.globals);
  await runtime.initialize(); await runtime.bind();
  await runtime.web({ action: "writeGlobalMemoryPreference", key: "autoUpdateEnabled", value: false });
  const ui = menu(runtime, CONTROLLED_CHAT_ID); await ui.load();
  await navigate(ui, "memory-summary");
  harness.queueAnalysis({ main: null, new: [], update: [], merge: [], links: [], profile_markdown: null });
  const result = await ui.dispatch(keyedNode(ui.render().tree, "memory-manual").props.onClick);
  assert.deepEqual(plain(result.actionResult), { type: "toolpkg.ui.message", message: "记忆提取完成" });
  assert.equal(harness.modelCalls.length, 1); harness.assertOutputsConsumed();
  assert.equal(texts(keyedNode(ui.render().tree, "memory-manual"))[0], "整理本次对话");
  harness.queueExecutionError(new Error("controlled extraction failure"));
  const failed = await ui.dispatch(keyedNode(ui.render().tree, "memory-manual").props.onClick);
  assert.match(failed.actionResult.message, /^记忆提取失败：.*controlled extraction failure/);
  assert.equal(texts(keyedNode(ui.render().tree, "memory-manual"))[0], "整理本次对话");
});

test("new-session memory menu keeps the original disabled manual action and no queue state", async t => {
  const clock = timers(), runtime = await selectorEnvironment(t, {}, clock.globals), ui = menu(runtime, null); await ui.load();
  await navigate(ui, "memory-summary");

  assert.equal(keyedNode(ui.render().tree, "memory-manual").props.onClick, undefined);
  await navigate(ui);
  const info = await ui.dispatch(keyedNode(ui.render().tree, "memory-info").props.onClick);
  assert.equal(info.actionResult.input.description, "开始对话后，就能在这里查看记忆整理进度。");
});

test("memory section refuses retained actions and status reads after host chat ownership changes", async t => {
  const clock = timers(), runtime = await selectorEnvironment(t, {}, clock.globals);
  await runtime.seedBinding("selector-chat", { version: 1, selection: "card:default" });
  const ui = menu(runtime, "selector-chat"); await ui.load();
  await navigate(ui, "memory-summary");
  await navigate(ui);
  const action = keyedNode(ui.render().tree, "memory-back").props.onClick;
  const info = keyedNode(ui.render().tree, "memory-info").props.onClick;
  assert.throws(() => ui.updateHostState({ chatId: "another-chat" }), /Memory menu chat owner changed/);
  assert.throws(() => ui.dispatch(action), /Memory menu chat owner changed/);
  await assert.rejects(ui.dispatch(info), /Memory menu chat owner changed/);
  assert.deepEqual(clock.pending, []);
});
