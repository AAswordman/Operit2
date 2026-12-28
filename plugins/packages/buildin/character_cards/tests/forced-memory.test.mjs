import assert from "node:assert/strict";
import test from "node:test";
import { createDiskHarness } from "./disk-files.mjs";
import { openPlugin } from "./plugin-entry-harness.mjs";
import { selectorEnvironment } from "./selector-environment.mjs";
import { loadModule, plain } from "./runtime.mjs";

const ownerKey = "character:default";
const metadata = { executionContext: { participantId: "default", chatId: "same-chat" } };
const event = { stage: "compose_system_prompt_sections", promptFunctionType: "CHAT", systemPrompt: "Original", metadata };

/** Exercise registration, actual service dispatch and the disk-backed database. */
async function setup(t) {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), plugin = openPlugin(disk);
  assert.equal(plugin.systemPromptComposeHooks.length, 1);
  assert.equal(plugin.systemPromptComposeHooks[0].id, "character-active-memory");
  const compose = (overrides = {}) => plugin.systemPromptComposeHooks[0].function({ eventPayload: { ...event, ...overrides } });
  const create = (title, content, extra = {}) => plugin.api("memory.create", { ownerKey, values: { title, content, ...extra } });
  return { disk, plugin, compose, create };
}

test("every turn gets full rules independently of text, directory order, and the ordinary recall snapshot", async t => {
  const { plugin, create, compose, disk } = await setup(t);
  const body = "必须保留 " + "内容".repeat(180) + " </attachment>\n最后一条";
  await create("Project rule", body, { alwaysInject: true, folderPath: "Project", importance: 1 });
  await create("Project history", "Ordinary detail", { importance: 0.7 });
  await plugin.web({ action: "writeMemoryRecallSettings", settings: { enabled: true, limit: 1, allowRepeated: false } });
  const input = () => plugin.promptInputHooks[0].function({ eventPayload: { stage: "before_process", processedInput: "Project", metadata } });
  const first = await input();
  assert.match(first, /Ordinary detail/); assert.doesNotMatch(first, /必须保留/);
  disk.clearCalls();
  for (let i = 0; i < 2; i++) {
    const { systemPrompt } = await compose();
    assert.match(systemPrompt, /^Original\nAlways-injected/);
    assert.equal(systemPrompt.match(/Project rule/g).length, 1);
    assert.match(systemPrompt, /Project history/); assert.doesNotMatch(systemPrompt, /Ordinary detail|<\/attachment>/);
    assert.deepEqual(JSON.parse(systemPrompt.split("\n")[1].split("data): ")[1]), [["Project", "Project rule", body]]);
    assert.match(systemPrompt, /query_memory/); assert.match(systemPrompt, /get_memory_by_title/);
  }
  assert.equal(disk.calls.filter(call => call.method === "storage.query").length, 2);
  assert.equal(disk.calls.filter(call => call.method === "storage.list").length, 0);
  assert.equal(await input(), null);
  await plugin.api("memory.update", { ownerKey, originalTitle: "Project rule", changes: { content: "Revised scope" } });
  assert.match((await compose()).systemPrompt, /Revised scope/);
  await plugin.api("memory.update", { ownerKey, originalTitle: "Project rule", changes: { alwaysInject: false } });
  assert.doesNotMatch((await compose()).systemPrompt, /Always-injected character memories|Revised scope/);
  assert.match(await input(), /Revised scope/);
});

test("a low-importance rule outside the ordinary directory survives restart and unrelated input", async t => {
  const { disk, create } = await setup(t);
  await create("Deploy", "Confirm release", { alwaysInject: true, importance: 0 });
  for (let i = 0; i < 26; i++) await create("Other " + i, "Ordinary body", { importance: 1 });
  const plugin = openPlugin(disk);
  const input = await plugin.promptInputHooks[0].function({ eventPayload: { stage: "before_process", metadata, processedInput: "😊" } });
  assert.equal(input, null);
  const { systemPrompt } = await plugin.systemPromptComposeHooks[0].function({ eventPayload: event });
  assert.match(systemPrompt, /Confirm release/);
  assert.equal(systemPrompt.match(/Other \d+/g).length, 24);
  assert.doesNotMatch(systemPrompt, /Ordinary body/);
});

test("composition follows the participant binding and both recall switches", async t => {
  const plugin = await selectorEnvironment(t);
  const compose = (overrides = {}) => plugin.systemPromptComposeHooks[0].function({ eventPayload: { ...event, ...overrides } });
  for (const overrides of [{ stage: "before_compose_system_prompt" }, { promptFunctionType: "MEMORY" }, { metadata: {} }, { metadata: { executionContext: { participantId: "model:chat" } } }]) {
    assert.equal(await compose(overrides), null);
  }
  assert.equal(plugin.disk.calls.length, 0);
  await plugin.api("memory.create", { ownerKey, values: { title: "Private", content: "Private constraint", alwaysInject: true } });
  const other = await plugin.api("character.create", { values: { name: "Other" } });
  const alternate = { metadata: { executionContext: { participantId: other.id, chatId: "same-chat" } } };
  assert.doesNotMatch((await compose(alternate)).systemPrompt, /Private/);
  const store = await plugin.api("memory.shared.create", { name: "Shared" });
  const shared = "shared:" + store.id;
  await plugin.web({ action: "createMemoryLibrary", ownerKey: shared });
  await plugin.api("memory.create", { ownerKey: shared, values: { title: "Shared", content: "Shared constraint", alwaysInject: true } });
  await plugin.api("character.update", { id: other.id, changes: { memoryBindingMode: "SHARED", sharedMemoryId: store.id } });
  assert.match((await compose(alternate)).systemPrompt, /Shared constraint/);
  assert.doesNotMatch((await compose()).systemPrompt, /Shared constraint/);
  await plugin.api("character.update", { id: "default", changes: { memoryRecallEnabled: false } });
  assert.equal(await compose(), null);
  await plugin.web({ action: "writeMemoryRecallSettings", settings: { enabled: false, limit: 3, allowRepeated: true } });
  assert.equal(await compose(alternate), null);
});

test("legacy rows and backups default to ordinary while new flags survive restore", async t => {
  const { plugin, create, disk } = await setup(t);
  await create("Legacy", "Legacy content"); await create("Rule", "Mandatory content", { alwaysInject: true });
  disk.storage.inspect(sql => sql.prepare("UPDATE records SET value=json_remove(value,'$.record.alwaysInject') WHERE collection='memories' AND json_extract(value,'$.record.title')='Legacy'").run());
  const reopened = openPlugin(disk);
  const ordinary = await reopened.api("memory.list", { ownerKey, alwaysInject: false });
  assert.equal(ordinary.total, 1); assert.equal(ordinary.items[0].alwaysInject, false);
  assert.equal((await reopened.api("memory.get", { ownerKey, title: "Legacy" })).item.alwaysInject, false);
  assert.equal((await reopened.api("memory.graph", { ownerKey, alwaysInject: true })).items[0].title, "Rule");
  const backup = JSON.parse((await reopened.api("memory.export", { ownerKey })).content);
  assert.equal(backup.space.memories.find(row => row.title === "Rule").alwaysInject, true);
  const legacy = backup.space.memories.find(row => row.title === "Legacy"); delete legacy.alwaysInject;
  await reopened.api("memory.update", { ownerKey, originalTitle: "Rule", changes: { alwaysInject: false } });
  const restore = () => reopened.api("memory.import", { ownerKey, content: JSON.stringify(backup), strategy: "UPDATE" });
  await restore();
  const page = await reopened.api("memory.list", { ownerKey, alwaysInject: true });
  assert.deepEqual(plain(page.items.map(row => row.title)), ["Rule"]);
  legacy.alwaysInject = "true"; await assert.rejects(restore(), /强制记忆/);
});

test("oversized rules are rejected before commit and existing rules are never clipped", async t => {
  const { plugin, create, compose } = await setup(t), flag = { alwaysInject: true };
  await assert.rejects(create("Too long", "a".repeat(1201), flag), /1200/);
  await assert.rejects(create("Escaped", "<".repeat(1100), flag), /6000/);
  await assert.rejects(create(".folder_placeholder", "Hidden", flag), /有效标题/);
  for (let i = 0; i < 20; i++) await create("Rule " + i, "Body #" + i, flag);
  await assert.rejects(create("One too many", "Overflow", flag), /20/);
  await plugin.api("memory.update", { ownerKey, originalTitle: "Rule 0", changes: { content: "x".repeat(1196) + "TAIL" } });
  const { systemPrompt } = await compose();
  assert.match(systemPrompt, /TAIL/); assert.equal(systemPrompt.match(/Body #/g).length, 19);
  assert.doesNotMatch(systemPrompt, /Overflow/);
  await plugin.api("memory.update", { ownerKey, originalTitle: "Rule 1", changes: { alwaysInject: false } });
  await create("New rule", "Replacement", flag);
  assert.match((await compose()).systemPrompt, /Replacement/);
});

test("automatic extraction skips chatter, empty entries, repeats and attempts to rewrite forced rules", async t => {
  const { disk, create } = await setup(t);
  await create("Constraint", "Keep this rule", { alwaysInject: true });
  await create("Fact", "Stable fact");
  const entity = (title, content) => ({ title, content, tags: [], folder_path: "" });
  const output = {
    main: entity("Constraint", "Overwrite"),
    merge: [{ ...entity("Other", "Merged"), reason: "combine", source_titles: ["Constraint", "Fact"] }],
    update: [{ title: "Constraint", content: "Overwrite", reason: "changed" }, { title: "Fact", content: "Stable fact", reason: "same" }],
    new: [entity("Fact", "Duplicate"), entity("Blank", " "), entity("Progress", "任务已完成。"), { ...entity("Preference", "Uses Chinese"), alwaysInject: true, always_inject: true }],
  };
  const calls = [], globals = { ...disk.globals, Tools: { ...disk.globals.Tools, Chat: { async call(request) { calls.push(request); return { text: JSON.stringify(output) }; } } } };
  const { extractMessages } = loadModule("src/memory-jobs/analysis.ts", globals);
  const db = await loadModule("src/storage/database.ts", globals).DatabaseCharacterRepository.open();
  const extract = content => db.run(repository => extractMessages(ownerKey, [{ sender: "user", content }], repository));
  assert.equal((await extract("谢谢！")).created, 0); assert.equal(calls.length, 0);
  const result = await extract("Constraint: 请一直使用中文");
  assert.equal(result.created, 1); assert.equal(result.skipped, 7); assert.equal(result.updated + result.merged, 0);
  assert.match(calls[0].turns[0].content, /跨会话/);
  const stored = disk.readState().owners[0].memories;
  assert.equal(stored.find(m => m.title === "Constraint").content, "Keep this rule");
  assert.equal(stored.find(m => m.title === "Preference").alwaysInject, false);
});
