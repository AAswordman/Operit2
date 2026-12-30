import assert from "node:assert/strict";
import test from "node:test";
import { selectorEnvironment } from "./selector-environment.mjs";
import { mountRegisteredComposeRoute, composeNodes, keyedNode } from "./selector-render.mjs";
import { buildUiScreenScripts } from "../scripts/build.mjs";
import { loadModule, plain } from "./runtime.mjs";
import { fixture } from "./fixtures.mjs";
const modules = await buildUiScreenScripts();

/** Opens real plugin storage and controls only independent host directories. */
async function environment(t, runtimeGlobals = {}) {
  const plugin = await selectorEnvironment(t, { Theme: { async listConfigs() { return { configs: [] }; } } }, runtimeGlobals, modules);
  plugin.tools.Chat.listAll = async () => ({ totalCount: plugin.records.size, chats: [...plugin.records.keys()].map(id => ({ id, title: id, messageCount: 0, createdAt: "2026-10-08T12:00:00Z", updatedAt: "2026-10-08T12:00:00Z", isCurrent: id === "selector-chat", inputTokens: 0, outputTokens: 0 })) });
  plugin.tools.Chat.findChat = async options => ({ matchedCount: plugin.records.has(options.query) ? 1 : 0, chat: plugin.records.has(options.query) ? { id: options.query, title: options.query, messageCount: 0, createdAt: "2026-10-08T12:00:00Z", updatedAt: "2026-10-08T12:00:00Z", isCurrent: options.query === "selector-chat", inputTokens: 0, outputTokens: 0 } : null });
  return plugin;
}
/** Dispatches the SDK's actual callback on a keyed native control. */
async function action(ui, key, prop = "onClick", payload) {
  if (key === "import-card" || key === "create-card") return ui.dispatch(keyedNode(ui.render().tree, "add-card").props.onSelect, key === "create-card" ? 0 : 1);
  if (key === "import-group" || key === "create-group") return ui.dispatch(keyedNode(ui.render().tree, "add-group").props.onSelect, key === "create-group" ? 0 : 1);
  return ui.dispatch(keyedNode(ui.render().tree, key).props[prop], payload);
}
/** Checks that forms and management routes have no platform view underneath. */
function nativeOnly(ui) { assert.equal(composeNodes(ui.render().tree, node => node.type === "WebView").length, 0); }
/** Enters the actual memory workspace through its native management action. */
async function memory(t, plugin, owner = "character:default") {
  let bridge; const ui = mountRegisteredComposeRoute(plugin, null, "memory", {}, command => { if (command.command === "addJavascriptInterface") bridge = command.payload.object; }); ui.graphBridge = () => bridge; await ui.load(); nativeOnly(ui);
  await ui.dispatch({ __actionId: "__operit_theme_changed" }, fixture().theme); await action(ui, "library-open:" + owner); await action(ui, "memory-workspace-root", "onLoad"); return ui;
}
/** Opens the original overflow menu before invoking one of its four actions. */
async function more(ui, key) { return action(ui, "memory-more", "onSelect", ["memory-settings-open", "memory-refresh", "memory-import", "memory-export"].indexOf(key)); }
/** Submits complete memory values through the real service. */
async function seed(plugin, ownerKey, title, folderPath = "") {
  return plugin.web({ action: "saveMemory", ownerKey, originalTitle: null, title, content: "正文 " + title, folderPath, tags: "日常", contentType: "text/plain", source: "manual", credibility: 0.7, importance: 0.8 });
}

test("management native lists expose card/group editing, activation, memory, imports and batch binding", async t => {
  const plugin = await environment(t), card = await plugin.api("character.create", { values: { name: "原生角色", description: "可搜索的说明" } });
  const group = await plugin.api("group.create", { values: { name: "原生群组", members: [{ characterCardId: card.id, orderIndex: 0 }] } });
  const ui = mountRegisteredComposeRoute(plugin, null, "main"); await ui.load(); nativeOnly(ui);
  for (const key of ["create-card", "import-card", "bind-chats", "create-group", "import-group", "card:" + card.id + "-open", "card-memory:" + card.id, "card-user:" + card.id, "group:" + group.id + "-open"]) keyedNode(ui.render().tree, key);
  assert.equal(keyedNode(ui.render().tree, "card:" + card.id).type, "Row");
  assert.equal(keyedNode(ui.render().tree, "card-more:" + card.id).type, "MenuAnchor");
  await action(ui, "card-activate:" + card.id); assert.equal((await plugin.web({ action: "snapshot" })).active.CharacterCard.id, card.id);
  await action(ui, "group-activate:" + group.id); assert.equal((await plugin.web({ action: "snapshot" })).active.CharacterGroup.id, group.id);
  assert.equal(composeNodes(ui.render().tree, node => node.props.key === "management-query").length, 0);

});

test("native batch binding preserves hidden selections, writes only on submit and leaves global role unchanged", async t => {
  const plugin = await environment(t), card = await plugin.api("character.create", { values: { name: "批量角色" } });
  plugin.records.set("other-chat", { extension: null });
  const ui = mountRegisteredComposeRoute(plugin, null, "main"); await ui.load(); const active = plain((await plugin.web({ action: "snapshot" })).active);
  await action(ui, "card-bind:" + card.id); nativeOnly(ui);
  await action(ui, "binding-chat:selector-chat");
  assert.equal(keyedNode(ui.render().tree, "binding-check:selector-chat").props.checked, true);
  await action(ui, "binding-query", "onValueChange", "other-chat"); await action(ui, "binding-check:other-chat", "onCheckedChange", true);
  assert.equal(await plugin.binding(), null); assert.equal(await plugin.binding("other-chat"), null);
  await action(ui, "binding-submit");
  assert.equal((await plugin.binding()).selection, "card:" + card.id); assert.equal((await plugin.binding("other-chat")).selection, "card:" + card.id);
  assert.deepEqual(plain((await plugin.web({ action: "snapshot" })).active), active);
});

/** Exercises the same batch transaction for group and card targets through the real management controls. */
test("native group batch binding supports existing assignments and switching to a card", async t => {
  const plugin = await environment(t), card = await plugin.api("character.create", { values: { name: "绑定角色" } });
  const group = await plugin.api("group.create", { values: { name: "绑定群组", members: [{ characterCardId: card.id, orderIndex: 0 }] } });
  plugin.records.set("other-chat", { extension: null });
  await plugin.api("chat.configuration.binding.write", { chatId: "other-chat", selection: "group:" + group.id });
  const active = plain(await plugin.api("activePrompt.get", {}));
  const ui = mountRegisteredComposeRoute(plugin, null, "main"); await ui.load();
  await action(ui, "group-bind:" + group.id);
  assert.equal(keyedNode(ui.render().tree, "binding-check:other-chat").props.enabled, false);
  await action(ui, "binding-check:selector-chat", "onCheckedChange", true);
  await action(ui, "binding-submit");
  assert.equal((await plugin.binding()).selection, "group:" + group.id);
  assert.equal((await plugin.binding("other-chat")).selection, "group:" + group.id);
  await action(ui, "group-bind:" + group.id);
  const picker = keyedNode(ui.render().tree, "binding-selection");
  const choices = [...(await plugin.api("character.list", {})).map(card => "card:" + card.id), ...(await plugin.api("group.list", {})).map(group => "group:" + group.id)];
  assert.equal(picker.type, "MenuAnchor");
  await ui.dispatch(picker.props.onSelect, choices.indexOf("card:" + card.id));
  assert.equal(keyedNode(ui.render().tree, "binding-check:selector-chat").props.enabled, true);
  await action(ui, "binding-select-visible");
  assert.equal(keyedNode(ui.render().tree, "binding-status").props.text, "将替换 2 条绑定");
  await action(ui, "binding-filter:unbound");
  assert.equal(keyedNode(ui.render().tree, "binding-select-visible").props.enabled, false);
  assert.equal(keyedNode(ui.render().tree, "binding-status").props.text, "将替换 2 条绑定");
  await action(ui, "binding-submit");
  assert.equal((await plugin.binding()).selection, "card:" + card.id);
  assert.equal((await plugin.binding("other-chat")).selection, "card:" + card.id);
  assert.deepEqual(plain(await plugin.api("activePrompt.get", {})), active);
});

test("native memory libraries persist global switches and shared store CRUD", async t => {
  const plugin = await environment(t), ui = mountRegisteredComposeRoute(plugin, null, "memory"); await ui.load(); nativeOnly(ui);
  const initial = (await plugin.web({ action: "snapshot" })).memoryPreferences;
  await action(ui, "memory-preference:userDescriptionEnabled", "onCheckedChange", !initial.userDescriptionEnabled);
  assert.equal((await plugin.web({ action: "readGlobalMemoryPreferences" })).userDescriptionEnabled, !initial.userDescriptionEnabled);
  await action(ui, "create-store"); await action(ui, "store-name", "onValueChange", "共享测试库"); await action(ui, "store-save");
  const store = (await plugin.web({ action: "listStores" })).find(store => store.name === "共享测试库"); assert.ok(store);
  await action(ui, "store-edit:" + store.id); await action(ui, "store-name", "onValueChange", "共享改名"); await action(ui, "store-save");
  assert.equal((await plugin.web({ action: "listStores" })).find(value => value.id === store.id).name, "共享改名");
  await action(ui, "store-delete:" + store.id); assert.ok((await plugin.web({ action: "listStores" })).some(value => value.id === store.id)); await action(ui, "store-delete-confirm"); assert.equal((await plugin.web({ action: "listStores" })).some(value => value.id === store.id), false);
});

test("memory native forms save all fields, preserve drafts on rejection and cancel without writes", async t => {
  const plugin = await environment(t), ui = await memory(t, plugin);
  await action(ui, "memory-create"); nativeOnly(ui);
  assert.equal(composeNodes(ui.render().tree, node => node.props.key === "memory-source").length, 0);
  await action(ui, "memory-advanced");
  const expanded = ui.render().tree;
  assert.equal(composeNodes(expanded, node => node.props.modifier?.__modifierOps.some(op => op.name === "onSizeChanged")).length, 0,
    "Keyboard animation must not dispatch page measurements to the memory plugin");
  const panel = keyedNode(expanded, "memory-form-dialog").children[0];
  assert.equal(panel.props.height, 770, "The expanded form must have its requested height before any page measurement");
  assert.deepEqual(plain(panel.props.modifier.__modifierOps[0]), { name: "padding", args: [16, 20] });
  for (const [key, value] of [["memory-title", "迁移记忆"], ["memory-content", "第一行\n第二行"], ["memory-content-type", "text/markdown"], ["memory-source", "test"], ["memory-credibility", 0.9], ["memory-importance", 0.6], ["memory-folder", "生活/日常"], ["memory-tags", "标签一,标签二"]]) await action(ui, key, "onValueChange", value);
  await action(ui, "memory-save"); const items = (await plugin.web({ action: "memoryPage", ownerKey: "character:default" })).items; const item = items.find(item => item.title === "迁移记忆"); assert.ok(item);
  assert.equal(item.content, "第一行\n第二行"); assert.equal(item.contentType, "text/markdown"); assert.equal(item.credibility, 0.9); assert.equal(item.importance, 0.6); assert.equal(item.folderPath, "生活/日常"); assert.deepEqual(plain(item.tags.map(tag => tag.name)).sort(), ["标签一", "标签二"]);
  await action(ui, "memory-select:" + item.uuid); await action(ui, "memory-edit-selected"); await action(ui, "memory-advanced"); await action(ui, "memory-title", "onValueChange", ""); await action(ui, "memory-save"); keyedNode(ui.render().tree, "memory-workspace-error"); assert.equal(keyedNode(ui.render().tree, "memory-importance").props.value, 0.6);
  await action(ui, "memory-title", "onValueChange", "取消的草稿"); await action(ui, "memory-form-cancel"); assert.equal(((await plugin.web({ action: "memoryPage", ownerKey: "character:default" })).items)[0].title, "迁移记忆");
  await action(ui, "memory-delete-selected"); assert.equal(((await plugin.web({ action: "memoryPage", ownerKey: "character:default" })).items).length, 1); await action(ui, "memory-delete-confirm"); assert.equal(((await plugin.web({ action: "memoryPage", ownerKey: "character:default" })).items).length, 0);
});

test("the forced memory switch persists edits and filters before the search limit", async t => {
  const plugin = await environment(t), ownerKey = "character:default";
  await plugin.web({ action: "writeMemoryRecallSettings", settings: { enabled: true, limit: 1, allowRepeated: false } });
  await seed(plugin, ownerKey, "项目资料");
  const ui = await memory(t, plugin);
  await action(ui, "memory-create"); await action(ui, "memory-advanced");
  assert.equal(keyedNode(ui.render().tree, "memory-always-inject").props.checked, false);
  await action(ui, "memory-title", "onValueChange", "项目要求");
  await action(ui, "memory-content", "onValueChange", "提交说明用中文");
  await action(ui, "memory-always-inject", "onCheckedChange", true); await action(ui, "memory-save");
  const page = await plugin.web({ action: "memoryPage", ownerKey, alwaysInject: true });
  assert.equal(page.total, 1); assert.equal(page.items[0].title, "项目要求");
  const rows = () => composeNodes(ui.render().tree, node => String(node.props.key).startsWith("memory-select:"));
  assert.equal(rows().length, 2);
  await action(ui, "memory-forced-filter"); await action(ui, "memory-search-query", "onSubmitted", "项目");
  assert.equal(rows().length, 1);
  await action(ui, "memory-select:" + page.items[0].uuid); await action(ui, "memory-edit-selected"); await action(ui, "memory-advanced");
  assert.equal(keyedNode(ui.render().tree, "memory-always-inject").props.checked, true);
  await action(ui, "memory-always-inject", "onCheckedChange", false); await action(ui, "memory-save");
  assert.equal(rows().length, 0);
  await action(ui, "memory-search-clear"); await action(ui, "memory-forced-filter"); assert.equal(rows().length, 2);
});

test("native USER.md edits use the selected shared owner and preserve private documents", async t => {
  const plugin = await environment(t), snapshot = await plugin.web({ action: "saveStore", create: true, store: { id: "", name: "共享资料" } }), store = snapshot.stores[0];
  await plugin.web({ action: "createMemoryLibrary", ownerKey: "shared:" + store.id });
  const before = await plugin.web({ action: "readUser", ownerKey: "character:default" });
  const ui = mountRegisteredComposeRoute(plugin, null, "memory"); await ui.load(); await action(ui, "library-user:shared:" + store.id); await action(ui, "memory-workspace-root", "onLoad"); nativeOnly(ui); await action(ui, "memory-profile", "onValueChange", "共享用户资料"); await action(ui, "memory-profile-save");
  assert.equal((await plugin.web({ action: "readUser", ownerKey: "shared:" + store.id })).content, "共享用户资料"); assert.deepEqual(plain(await plugin.web({ action: "readUser", ownerKey: "character:default" })), plain(before));
});

test("native relationship editor creates, edits and deletes real links by lossless ids", async t => {
  const plugin = await environment(t), ownerKey = "character:default"; await seed(plugin, ownerKey, "源"); await seed(plugin, ownerKey, "目标");
  const ui = await memory(t, plugin); await action(ui, "memory-graph-link-mode");
  const initial = await plugin.web({ action: "graph", ownerKey }); await action(ui, "memory-select:" + initial.items.find(item => item.title === "源").uuid); await action(ui, "memory-select:" + initial.items.find(item => item.title === "目标").uuid);
  await action(ui, "link-source", "onClick", initial.items.findIndex(item => item.title === "源")); await action(ui, "link-target", "onClick", initial.items.findIndex(item => item.title === "目标")); await action(ui, "link-type", "onValueChange", "related"); await action(ui, "link-description", "onValueChange", "第一版"); await action(ui, "link-save");
  const graph = await plugin.web({ action: "graph", ownerKey }); assert.equal(graph.graph.edges.length, 1); const edge = graph.graph.edges[0], first = graph.items.find(item => item.title === "源");
  await action(ui, "memory-graph-loader", "onLoad"); await ui.dispatch(ui.graphBridge().select, ["edge", edge.id]); await action(ui, "link-edit-selected"); nativeOnly(ui); assert.equal(keyedNode(ui.render().tree, "link-description").props.value, "第一版");
  await action(ui, "link-weight", "onValueChange", 0.4); await action(ui, "link-description", "onValueChange", "第二版"); await action(ui, "link-save");
  const saved = await plugin.web({ action: "readMemoryLink", ownerKey, linkId: edge.id }); assert.equal(saved.description, "第二版"); assert.equal(saved.weight, 0.4);
  await action(ui, "memory-graph-loader", "onLoad"); await ui.dispatch(ui.graphBridge().select, ["edge", edge.id]); await action(ui, "link-delete-selected"); await action(ui, "link-delete-confirm"); assert.equal((await plugin.web({ action: "graph", ownerKey })).graph.edges.length, 0);
});

test("settings load authoritative values, validate numeric drafts and persist one combined save", async t => {
  const plugin = await environment(t), ownerKey = "character:default", ui = await memory(t, plugin);
  await more(ui, "memory-settings-open"); await action(ui, "memory-settings-root", "onLoad"); nativeOnly(ui);
  const interval = keyedNode(ui.render().tree, "memory-interval");
  assert.deepEqual([interval.type, interval.props.min, interval.props.max, interval.props.divisions], ["Slider", 1, 30, 29]);
  const capsule = keyedNode(ui.render().tree, "memory-interval-row");
  assert.equal(capsule.type, "Box");
  const [track] = composeNodes(capsule, node => node.type === "Canvas");
  assert.equal(track.props.commands[0].width.value, (interval.props.value - 1) / 29);
  await action(ui, "memory-interval", "onValueChange", 7); await action(ui, "memory-extraction-rules", "onValueChange", "保留用户明确说出的偏好"); await action(ui, "memory-settings-tabs:search");
  assert.equal(keyedNode(ui.render().tree, "memory-debug-threshold").type, "Slider");
  await action(ui, "memory-keywordWeight-input", "onValueChange", "");
  await action(ui, "memory-settings-save");
  assert.match(keyedNode(ui.render().tree, "memory-settings-error").props.text, /关键词权重/);
  await action(ui, "memory-keywordWeight-input", "onValueChange", "12.5");
  assert.equal(keyedNode(ui.render().tree, "memory-keywordWeight-input").props.value, "12.5");
  await action(ui, "memory-keywordWeight", "onValueChange", 2.5); await action(ui, "memory-tagWeight", "onValueChange", 0.8); await action(ui, "memory-settings-save");
  assert.equal((await plugin.web({ action: "readMemorySettings", ownerKey })).autoSaveIntervalMinutes, 7); assert.equal((await plugin.web({ action: "readMemorySearchConfig", ownerKey })).keywordWeight, 2.5);
  await action(ui, "memory-settings-back"); await more(ui, "memory-settings-open"); await action(ui, "memory-settings-root", "onLoad"); assert.equal(keyedNode(ui.render().tree, "memory-interval").props.value, 7); await action(ui, "memory-settings-back");
});

test("memory settings restore saved embedding batch and history window values when reopened", async t => {
  const plugin = await environment(t), ownerKey = "character:default", ui = await memory(t, plugin);
  await more(ui, "memory-settings-open"); await action(ui, "memory-settings-root", "onLoad");
  await action(ui, "memory-settings-tabs:rebuild");
  assert.equal(keyedNode(ui.render().tree, "memory-rebuild-window").props.value, 32);
  await action(ui, "memory-rebuild-window", "onValueChange", 16);
  await action(ui, "memory-settings-tabs:search");
  await action(ui, "memory-embedding", "onCheckedChange", true);
  await action(ui, "memory-embedding-endpoint", "onValueChange", "https://provider.test");
  await action(ui, "memory-embedding-model", "onValueChange", "test-model");
  assert.equal(keyedNode(ui.render().tree, "memory-embedding-batch").props.value, 20);
  await action(ui, "memory-embedding-batch", "onValueChange", 12);
  await action(ui, "memory-settings-save"); await action(ui, "memory-settings-back");
  await more(ui, "memory-settings-open"); await action(ui, "memory-settings-root", "onLoad");
  await action(ui, "memory-settings-tabs:rebuild");
  assert.equal(keyedNode(ui.render().tree, "memory-rebuild-window").props.value, 16);
  await action(ui, "memory-settings-tabs:search");
  assert.equal(keyedNode(ui.render().tree, "memory-embedding-batch").props.value, 12);
  const saved = await plugin.web({ action: "readMemorySettings", ownerKey });
  assert.equal(saved.cloudEmbeddingBatchSize, 12); assert.equal(saved.rebuildWindowMessageCount, 16);
  await action(ui, "memory-settings-back");
});

test("attachment owner/folder selection uses exact persisted records and emits the existing result", async t => {
  const plugin = await environment(t), ownerKey = "character:default"; await seed(plugin, ownerKey, "根目录"); await seed(plugin, ownerKey, "工作记忆", "工作"); await seed(plugin, ownerKey, "子目录记忆", "工作/子目录");
  const ui = mountRegisteredComposeRoute(plugin, { requestId: "attachment-native", input: { mode: "memory-attachment", ownerKey: null, folderPath: null } }, "memory-attachment"); await ui.load(); nativeOnly(ui);
  assert.equal(ui.render().tree.type, "Dialog"); assert.equal(composeNodes(ui.render().tree, node => node.type === "Dialog" || node.type === "AlertDialog").length, 1); assert.equal(ui.render().tree.props.closeOnDismissRequest, false);
  await action(ui, "attachment-owner:" + ownerKey); await action(ui, "attachment-folder:工作"); const result = await action(ui, "attachment-confirm"); assert.equal(result.actionResult.type, "toolpkg.presentation.complete"); assert.match(result.actionResult.value.content, /工作记忆/); assert.doesNotMatch(result.actionResult.value.content, /子目录记忆|根目录/);
  const locked = mountRegisteredComposeRoute(plugin, { requestId: "attachment-locked", input: { mode: "memory-attachment", ownerKey, folderPath: "工作" } }, "memory-attachment"); await locked.load(); assert.equal(composeNodes(locked.render().tree, node => node.props.key === "attachment-back").length, 0); nativeOnly(locked);
  assert.throws(() => locked.retarget({ requestId: "other", input: { mode: "memory-attachment", ownerKey: null, folderPath: null } }), /owner changed/);
  const cancelled = mountRegisteredComposeRoute(plugin, { requestId: "attachment-cancel-test", input: { mode: "memory-attachment", ownerKey: null, folderPath: null } }, "memory-attachment"); await cancelled.load();
  const cancelResult = await action(cancelled, "attachment-cancel"); assert.deepEqual(plain(cancelResult.actionResult), { type: "toolpkg.presentation.cancel", requestId: "attachment-cancel-test" });
  const dismissedByHost = mountRegisteredComposeRoute(plugin, { requestId: "attachment-dismiss-test", input: { mode: "memory-attachment", ownerKey: null, folderPath: null } }, "memory-attachment"); await dismissedByHost.load();
  const dismissResult = await dismissedByHost.dispatch(dismissedByHost.render().tree.props.onDismissRequest); assert.deepEqual(plain(dismissResult.actionResult), { type: "toolpkg.presentation.cancel", requestId: "attachment-dismiss-test" });
});


test("graph opens as a separate page with toolbar and inspector; forms unmount its platform view", async t => {
  const plugin = await environment(t), ownerKey = "character:default"; await seed(plugin, ownerKey, "图谱源"); await seed(plugin, ownerKey, "图谱目标");
  const ui = await memory(t, plugin); await action(ui, "memory-graph-loader", "onLoad");
  assert.equal(composeNodes(ui.render().tree, node => node.type === "WebView").length, 1);
  keyedNode(ui.render().tree, "memory-graph-page");
  assert.equal(composeNodes(ui.render().tree, node => node.type === "Dialog").length, 0);
  assert.equal(composeNodes(ui.render().tree, node => node.props.key === "management-list").length, 0);
  const bridge = ui.graphBridge(); assert.deepEqual(Object.keys(bridge).sort(), ["load", "select"]);
  const loaded = await ui.dispatch(bridge.load, []), graph = loaded.actionResult.data; assert.equal(graph.items.length, 2);
  assert.throws(() => ui.dispatch(bridge.select, ["memory", "nonexistent"]), /no longer exists/);
  await ui.dispatch(bridge.select, ["memory", graph.items[0].uuid]); keyedNode(ui.render().tree, "memory-inspector"); assert.equal(composeNodes(ui.render().tree, node => node.type === "WebView").length, 1);
  await action(ui, "memory-edit-selected"); nativeOnly(ui); await action(ui, "memory-form-cancel"); await action(ui, "memory-graph-loader", "onLoad");
  await action(ui, "memory-graph-link-mode"); await ui.dispatch(ui.graphBridge().select, ["memory", graph.items[0].uuid]); await ui.dispatch(ui.graphBridge().select, ["memory", graph.items[1].uuid]); nativeOnly(ui); keyedNode(ui.render().tree, "link-save");
  await action(ui, "memory-form-cancel"); await more(ui, "memory-settings-open"); await action(ui, "memory-settings-root", "onLoad"); nativeOnly(ui); await action(ui, "memory-settings-back");
});

test("failed profile/settings reads cannot enable blank writes and explicit retry reads canonical values", async t => {
  const plugin = await environment(t), ownerKey = "character:default", ui = mountRegisteredComposeRoute(plugin, null, "memory"); await ui.load();
  await plugin.web({ action: "writeUser", ownerKey, content: "应当保留的用户资料" });
  plugin.failNext("read", new Error("Controlled user read failure")); await action(ui, "library-user:" + ownerKey); await action(ui, "memory-workspace-root", "onLoad");
  assert.ok(composeNodes(ui.render().tree, node => node.props.key === "memory-profile-save").length === 0); keyedNode(ui.render().tree, "memory-profile-retry");
  await action(ui, "memory-profile-retry"); assert.equal(keyedNode(ui.render().tree, "memory-profile").props.value, "应当保留的用户资料"); await action(ui, "memory-form-cancel");
  const before = plain(await plugin.web({ action: "readMemorySettings", ownerKey }));
  plugin.failNext("storage.get", new Error("Controlled settings read failure")); await action(ui, "library-settings:" + ownerKey); await action(ui, "memory-settings-root", "onLoad");
  assert.equal(composeNodes(ui.render().tree, node => node.props.key === "memory-settings-save").length, 0);
  keyedNode(ui.render().tree, "memory-settings-retry"); await action(ui, "memory-settings-retry");
  assert.equal(keyedNode(ui.render().tree, "memory-interval").props.value, before.autoSaveIntervalMinutes); await action(ui, "memory-settings-back");
});

test("native memory import/export uses selected VFS files and keeps drafts after picker cancellation", async t => {
  let plugin, selected = null, outcome = "cancel", destination = "", saved;
  plugin = await environment(t, {
    async __operitNativeComposeFilePickerCommand() { return selected === null ? { cancelled: true, files: [] } : { cancelled: false, files: [{ path: selected, uri: selected, size: 100 }] }; },
    async __operitNativeComposeFileSaveCommand(payload) { saved = plain(payload.options); if (outcome === "cancel") return { cancelled: true, path: null }; await plugin.disk.files.write(destination, payload.options.content, false); return { cancelled: false, path: destination }; },
  });
  const ownerKey = "character:default"; await seed(plugin, ownerKey, "真实文件导入"); const backup = await plugin.web({ action: "exportMemory", ownerKey });
  await plugin.web({ action: "deleteMemory", ownerKey, title: "真实文件导入" });
  const ui = await memory(t, plugin); await more(ui, "memory-import"); await action(ui, "memory-import-strategy", "onClick", 1); await action(ui, "memory-import-submit"); keyedNode(ui.render().tree, "memory-import-submit");
  selected = plugin.disk.directory + "/selected.json"; await plugin.disk.files.write(selected, "\uFEFF" + backup.content, false); await action(ui, "memory-import-submit");
  assert.ok(((await plugin.web({ action: "memoryPage", ownerKey })).items).some(item => item.title === "真实文件导入"));
  await more(ui, "memory-export"); await action(ui, "memory-export-save"); keyedNode(ui.render().tree, "memory-export-save");
  destination = plugin.disk.directory + "/export.json"; outcome = "save"; await action(ui, "memory-export-save"); assert.equal((await plugin.disk.files.read(destination)).content, saved.content); assert.equal(saved.mimeType, "application/json");
});

test("original action catalog retains independent owner entries, dialog forms and native settings tabs", async t => {
  const plugin = await environment(t);
  await plugin.api("character.update", { id: "default", changes: { name: "Operit", description: "默认角色卡" } });
  const stores = await plugin.web({ action: "saveStore", create: true, store: { id: "", name: "共享记忆" } }), store = stores.stores[0];
  await plugin.web({ action: "createMemoryLibrary", ownerKey: "shared:" + store.id });
  const card = await plugin.api("character.create", { values: { name: "旅行助理", description: "一起规划行程，记录沿途的故事。", memoryBindingMode: "SHARED", sharedMemoryId: store.id } });
  await plugin.api("group.create", { values: { name: "日常讨论", members: [{ characterCardId: "default", orderIndex: 0 }, { characterCardId: card.id, orderIndex: 1 }] } });
  const role = mountRegisteredComposeRoute(plugin, null, "main"); await role.load();
  await action(role, "bind-chats");
  keyedNode(role.render().tree, "character-section"); keyedNode(role.render().tree, "management-dialog");
  for (const key of ["binding-selection", "binding-query", "binding-filter:all", "binding-filter:unbound", "binding-select-visible", "binding-submit"]) keyedNode(role.render().tree, key);
  await action(role, "management-back");
  await action(role, "import-card"); assert.equal(keyedNode(role.render().tree, "import-format").type, "DropdownMenu");
  await action(role, "management-back");
  const ui = mountRegisteredComposeRoute(plugin, null, "memory"); await ui.load();
  for (const owner of ["character:default", "shared:" + store.id]) for (const entry of ["library-open:", "library-user:", "library-settings:"]) keyedNode(ui.render().tree, entry + owner);
  await action(ui, "create-store"); keyedNode(ui.render().tree, "shared-memory-section");
  await action(ui, "management-back");
  await action(ui, "library-user:shared:" + store.id); await action(ui, "memory-workspace-root", "onLoad");
  nativeOnly(ui); keyedNode(ui.render().tree, "shared-memory-section");
  await action(ui, "memory-form-cancel");
  await action(ui, "library-settings:shared:" + store.id); await action(ui, "memory-settings-root", "onLoad");
  assert.equal(keyedNode(ui.render().tree, "memory-settings-tabs").children.length, 3);
  await action(ui, "memory-settings-tabs:search");
  assert.equal(composeNodes(ui.render().tree, node => node.props.key === "memory-score-mode").length, 0);
  for (const key of ["memory-keywordWeight", "memory-tagWeight", "memory-vectorWeight", "memory-edgeWeight", "memory-embedding", "memory-debug-search"]) keyedNode(ui.render().tree, key);
  await action(ui, "memory-settings-tabs:rebuild");
  for (const key of ["memory-rebuild-window", "memory-rebuild-from", "memory-rebuild-to", "memory-rebuild-start", "memory-rebuild-cancel", "memory-status-refresh"]) keyedNode(ui.render().tree, key);
  await action(ui, "memory-settings-back");
  await ui.dispatch({ __actionId: "__operit_theme_changed" }, fixture().theme);
  await action(ui, "library-open:character:default"); await action(ui, "memory-workspace-root", "onLoad");
  for (const key of ["memory-workspace-back", "memory-more", "memory-search", "memory-search-clear", "memory-folder-filter", "memory-graph-link-mode", "memory-inspector", "memory-create"]) keyedNode(ui.render().tree, key);
  await action(ui, "memory-create");
  await action(ui, "memory-advanced");
  assert.equal(keyedNode(ui.render().tree, "memory-credibility").type, "Slider");
  assert.equal(keyedNode(ui.render().tree, "memory-importance").type, "Slider");
  nativeOnly(ui); await action(ui, "memory-form-cancel");
});


test("search preview preserves production ranking, scores, threshold and folder scope in both graph and list", async t => {
  const plugin = await environment(t), ownerKey = "character:default";
  for (const [title, importance, folderPath] of [["ranked weaker", 0.5, "work"], ["ranked strongest", 1, "work"], ["unrelated neighbor", 0.8, "work"], ["ranked other folder", 1, "other"]]) {
    await plugin.web({ action: "saveMemory", ownerKey, originalTitle: null, title, content: title, folderPath, importance, tags: "", contentType: "text/plain", source: "manual", credibility: 1 });
  }
  await plugin.web({ action: "writeMemorySearchConfig", ownerKey, config: { scoreMode: "BALANCED", keywordWeight: 3, tagWeight: 0, vectorWeight: 0, edgeWeight: 0 } });
  await plugin.web({ action: "writeMemoryRecallSettings", settings: { enabled: true, limit: 2, allowRepeated: false } });
  await plugin.web({ action: "createLink", ownerKey, sourceTitle: "ranked strongest", targetTitle: "unrelated neighbor", linkType: "related", weight: 1, description: "" });
  const ui = await memory(t, plugin);
  await action(ui, "memory-folder-filter", "onSelect", 3); // all, root, other, work
  await action(ui, "memory-search-query", "onValueChange", "ranked");
  assert.equal(keyedNode(ui.render().tree, "memory-search-query").props.imeAction, "search");
  assert.equal(keyedNode(ui.render().tree, "memory-create").props.shape.cornerRadius, 16);
  // Submit the latest native text, even when no change callback has reached DSL yet.
  await action(ui, "memory-search-query", "onValueChange", "stale-query");
  await action(ui, "memory-search-query", "onSubmitted", "ranked"); await action(ui, "memory-graph-loader", "onLoad");
  const preview = plain(await plugin.web({ action: "previewMemorySearch", ownerKey, query: "ranked", folderPath: "work" }));
  const production = plain(await plugin.web({ action: "searchMemories", options: { ownerKey, query: "ranked", folderPath: "work", relevanceThreshold: 0.025, createdAtStartMs: null, createdAtEndMs: null, limit: 2 } }));
  assert.deepEqual(preview.candidates.map(hit => hit.memory.id), production.map(item => item.id));
  assert.deepEqual(preview.candidates.map(hit => hit.memory.title), ["ranked strongest", "ranked weaker"]);
  assert.ok(preview.candidates.every(hit => hit.passedThreshold && hit.score >= 0.025));
  const displayed = plain((await ui.dispatch(ui.graphBridge().load, [])).actionResult.data);
  assert.deepEqual(displayed.items.map(item => item.uuid), preview.candidates.map(hit => hit.memory.uuid));
  assert.deepEqual(displayed.graph.nodes.map(node => node.id).sort(), displayed.items.map(item => item.uuid).sort());
  assert.equal(displayed.graph.edges.length, 0);
  const rows = composeNodes(ui.render().tree, node => String(node.props.key).startsWith("memory-select:"));
  assert.deepEqual(rows.map(row => row.props.key), preview.candidates.map(hit => "memory-select:" + hit.memory.uuid));
  assert.ok(composeNodes(ui.render().tree, node => node.type === "Text").some(node => String(node.props.text).includes("相关性 " + preview.candidates[0].score.toFixed(4))));
  await action(ui, "memory-search-query", "onSubmitted", "no-match");
  assert.equal(composeNodes(ui.render().tree, node => String(node.props.key).startsWith("memory-select:")).length, 0);
  await action(ui, "memory-search-clear");
  assert.equal(composeNodes(ui.render().tree, node => String(node.props.key).startsWith("memory-select:")).length, 3);
  await action(ui, "memory-workspace-back"); keyedNode(ui.render().tree, "management-list");
});

/** Exercises real SQLite, production dispatch and native serialization with fifty thousand sources. */
test("50000 memories load, filter, page and search through bounded production reads", { timeout: 120000 }, async t => {
  const plugin = await environment(t), ownerKey = "character:default", base = fixture().graph.items[0];
  await plugin.web({ action: "snapshot" });
  plugin.disk.storage.inspect(sql => {
    const insert = sql.prepare("INSERT INTO records VALUES(?,?,?,?)"); sql.exec("BEGIN");
    for (let index = 0; index < 50000; index++) {
      const id = String(index).padStart(5, "0"), record = { ...base, id, uuid: "bulk-" + id, title: "记忆 " + id, content: "用户工作与生活记录。".repeat(40) + (index === 49999 ? "pressure_unique" : id), folderPath: index % 2 ? "work" : "other", createdAt: index * 7919 % 50000, updatedAt: index, importance: 1 };
      insert.run("memories", ownerKey + "/" + id, JSON.stringify({ ownerKey, record, embedding: null }), "stress");
      if (index > 0) insert.run("links", ownerKey + "/" + id, JSON.stringify({ ownerKey, record: { id, sourceMemoryId: String(index - 1).padStart(5, "0"), targetMemoryId: id, type_: "related", weight: 1, description: "" } }), "stress");
    }
    sql.exec("COMMIT");
  });
  plugin.disk.clearCalls(); const started = performance.now(), ui = await memory(t, plugin);
  const rows = () => composeNodes(ui.render().tree, node => String(node.props.key).startsWith("memory-select:"));
  assert.equal(rows().length, 200); assert.equal(plugin.disk.calls.some(call => call.method === "storage.changes"), false);
  const loadMs = performance.now() - started;
  await action(ui, "memory-page-next"); assert.equal(rows()[0].props.key, "memory-select:bulk-00200");
  await action(ui, "memory-folder-filter", "onSelect", 3); assert.equal(rows().length, 200);
  assert.equal(rows()[0].props.key, "memory-select:bulk-00001");
  const last = await plugin.web({ action: "graph", ownerKey, offset: 49800 });
  assert.equal(last.total, 50000); assert.equal(last.items.length, 200); assert.equal(last.items.at(-1).id, "49999");
  assert.equal(last.graph.edges.length, 199);
  const rankedIds = Array.from({ length: 300 }, (_, index) => String(49999 - index));
  const rankedPage = await plugin.web({ action: "memoryPage", ownerKey, ids: rankedIds, offset: 200 });
  assert.deepEqual(plain(rankedPage.items.map(item => item.id)), rankedIds.slice(200));
  const wildcard = await plugin.web({ action: "searchMemories", options: { ownerKey, query: "*", folderPath: null, relevanceThreshold: 0, createdAtStartMs: null, createdAtEndMs: null, limit: 20 } });
  assert.equal(wildcard.length, 20); assert.equal(plugin.disk.calls.some(call => call.method === "storage.changes"), false);
  const cold = performance.now(); await action(ui, "memory-search-query", "onSubmitted", "pressure_unique");
  assert.deepEqual(rows().map(row => row.props.key), ["memory-select:bulk-49999"]);
  const coldMs = performance.now() - cold, warm = performance.now(); plugin.disk.clearCalls();
  await action(ui, "memory-search"); assert.equal(rows().length, 1);
  const warmMs = performance.now() - warm;
  assert.equal(plugin.disk.calls.some(call => call.method === "storage.query" && /SELECT key,value,version/.test(call.args[0]) && call.args[1][0] !== "links"), false);
  await action(ui, "memory-search-clear"); assert.equal(rows().length, 200);
  await action(ui, "memory-graph-loader", "onLoad");
  const canvas = plain((await ui.dispatch(ui.graphBridge().load, [])).actionResult.data);
  assert.equal(canvas.items.length, 200); assert.ok(canvas.graph.edges.length <= 1000);
  assert.equal(JSON.stringify(canvas).includes("用户工作与生活记录。"), false);
  await assert.rejects(plugin.web({ action: "memoryPage", ownerKey, limit: 201 }), /between 1 and 200/);
  t.diagnostic(JSON.stringify({ count: 50000, loadMs: Math.round(loadMs), coldSearchMs: Math.round(coldMs), warmSearchMs: Math.round(warmMs), heapMB: Math.round(process.memoryUsage().heapUsed / 1048576) }));
});

/** Verifies that status hints follow the structured issue even when the diagnostic is unrelated. */
test("memory settings hide provider diagnostics and use explicit issue codes", async t => {
  const plugin = await environment(t), ownerKey = "character:default";
  const ui = mountRegisteredComposeRoute(plugin, null, "memory");
  await ui.load();
  await action(ui, "library-settings:" + ownerKey); await action(ui, "memory-settings-root", "onLoad");
  await action(ui, "memory-settings-tabs:search");
  await action(ui, "memory-embedding", "onCheckedChange", true);
  await action(ui, "memory-settings-save");
  assert.match(keyedNode(ui.render().tree, "memory-settings-error").props.text, /检查服务地址/);
  await action(ui, "memory-settings-back");
  const { memoryQueueDescription } = loadModule("src/ui-memory-status.ts", { getLang: () => "zh" });
  const queue = { pendingCandidates: 0, processingCandidates: 0, failedCandidates: 21, lastError: "private server details" };
  assert.equal(memoryQueueDescription(queue, true), "有内容未能整理，可稍后重试。");
  assert.equal(memoryQueueDescription({ ...queue, issue: "credentials" }, true), "请在「检索」中检查记忆服务的 API 密钥。");
});
