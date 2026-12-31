import assert from "node:assert/strict";
import test from "node:test";
import { selectorEnvironment } from "./selector-environment.mjs";
import { plain } from "./runtime.mjs";

/** Compares real registered presentation and execution APIs after durable role binding changes. */
test("composer model selection matches execution for fixed, global, model-only and grouped conversations", async t => {
  const runtime = await selectorEnvironment(t);
  const { models } = await runtime.tools.Models.listSummaries();
  const { configs } = await runtime.tools.Tts.listConfigs();
  models.push({ ...models[0], providerId: "fixed-provider", providerName: "Fixed provider", modelId: "fixed-model" });
  /** Supplies two explicit model catalog records at the test host boundary. */
  runtime.tools.Models.listSummaries = async () => ({ models: plain(models) });
  const global = { providerId: models[0].providerId, modelId: models[0].modelId };
  const fixed = { providerId: models[1].providerId, modelId: models[1].modelId };
  const card = await runtime.api("character.create", { values: { name: "Fixed role", chatModelBindingMode: "FIXED_MODEL", chatProviderId: fixed.providerId, chatModelId: fixed.modelId } });
  const follower = await runtime.api("character.create", { values: { name: "Global role" } });
  /** Calls the authentic host-only presentation handler for this real bound conversation. */
  const display = async binding => plain(await runtime.api("chat.model.selection", { chatId: "selector-chat", defaultModelBinding: binding }));
  /** Resolves the same live records through actual message execution, including provider validation. */
  const execution = async participantId => plain(await runtime.api("chat.configuration.resolve", {
    purpose: "execution", chatId: "selector-chat", chatExtension: null, participantId,
    promptFunctionType: "CHAT", defaultModelBinding: global, defaultTtsConfigId: configs[0].id,
  }));
  await runtime.api("chat.configuration.binding.write", { chatId: "selector-chat", selection: "card:" + card.id });
  const selected = await display(global);
  assert.equal(selected.participants[0].followsGlobal, false);
  assert.deepEqual(selected.participants[0].binding, fixed);
  assert.deepEqual(selected.participants[0].binding, (await execution(null)).profile.modelBinding);
  assert.deepEqual((await display({ providerId: "changed-global", modelId: "cheap-model" })).participants[0].binding, fixed);

  await runtime.api("character.update", { id: card.id, changes: { chatModelBindingMode: "FOLLOW_GLOBAL", chatProviderId: null, chatModelId: null } });
  assert.equal((await display(global)).participants[0].followsGlobal, true);
  assert.deepEqual((await display(global)).participants[0].binding, (await execution(null)).profile.modelBinding);
  await runtime.api("character.update", { id: card.id, changes: { chatModelBindingMode: "FIXED_MODEL", chatProviderId: fixed.providerId, chatModelId: fixed.modelId } });
  const group = await runtime.api("group.create", { values: { name: "Mixed group", members: [{ characterCardId: card.id, orderIndex: 4 }, { characterCardId: follower.id, orderIndex: 1 }] } });
  await runtime.api("chat.configuration.binding.write", { chatId: "selector-chat", selection: "group:" + group.id });
  const grouped = await display(global);
  assert.deepEqual(grouped.participants.map(participant => participant.id), [follower.id, card.id]);
  for (const participant of grouped.participants) assert.deepEqual(participant.binding, (await execution(participant.id)).profile.modelBinding);

  await runtime.api("chat.configuration.binding.write", { chatId: "selector-chat", selection: "model:chat" });
  assert.deepEqual((await display(global)).participants[0].binding, (await execution(null)).profile.modelBinding);
});

/** Presentation reads only the demanded role records and never requires speech, memory or tool catalogs. */
test("registered model presentation avoids execution catalogs and shares ordinary model mode for unassociated chats", async t => {
  const runtime = await selectorEnvironment(t);
  const { models } = await runtime.tools.Models.listSummaries();
  const global = { providerId: models[0].providerId, modelId: models[0].modelId };
  await runtime.seedBinding("selector-chat", { version: 1, selection: "card:default" });
  /** Fails any execution catalog request made during display-only model resolution. */
  runtime.tools.Tts.listConfigs = async () => { throw new Error("Display must not read TTS"); };
  runtime.tools.Models.listSummaries = async () => { throw new Error("Display must not read model catalogs"); };
  runtime.tools.Catalog.readToolSources = async () => { throw new Error("Display must not read tools"); };
  const selection = await runtime.api("chat.model.selection", { chatId: "selector-chat", defaultModelBinding: global });
  assert.equal(selection.participants.length, 1);

  assert.deepEqual(plain(await runtime.api("chat.model.selection", { chatId: "unbound-chat", defaultModelBinding: global })), {
    participants: [{ id: "model:chat", name: "仅使用模型", binding: global, followsGlobal: true }],
  });
  await runtime.seedBinding("selector-chat", { version: 999, selection: "card:default" });
  await assert.rejects(runtime.api("chat.model.selection", { chatId: "selector-chat", defaultModelBinding: global }), /version/);
});

/** Exercises real send admission, execution, presentation and branching for missing role associations. */
test("unbound and unavailable role bindings behave as model-only without rewriting history", async t => {
  const runtime = await selectorEnvironment(t), global = (await runtime.tools.Models.listSummaries()).models[0];
  const defaults = { providerId: global.providerId, modelId: global.modelId }, tts = (await runtime.tools.Tts.listConfigs()).configs[0].id;
  const empty = await runtime.api("group.create", { values: { name: "Empty association", members: [] } });
  for (const selection of [null, "card:missing", "group:missing", "group:" + empty.id]) {
    if (selection !== null) await runtime.seedBinding("selector-chat", { version: 1, selection });
    const before = await runtime.binding(), display = await runtime.api("chat.model.selection", { chatId: "selector-chat", defaultModelBinding: defaults });
    const result = await runtime.api("chat.configuration.resolve", { purpose: "execution", chatId: "selector-chat", chatExtension: null, participantId: null, promptFunctionType: "CHAT", defaultModelBinding: defaults, defaultTtsConfigId: tts });
    assert.equal(display.participants[0].id, "model:chat"); assert.equal(result.contextKey, "model:chat");
    assert.equal(result.profile.introPrompt, ""); assert.equal(result.executionData.primaryOwnerKey, ""); assert.deepEqual(plain(result.profile.resources), []);
    assert.equal((await runtime.api("chat.context.actions", { chatId: "selector-chat" })).identity, null);
    assert.equal((await runtime.api("chat.presentation", { chatId: "selector-chat" })).kind, "model");
    assert.equal(await runtime.chatInputHooks[0].function({ eventName: "submit_requested", eventPayload: { chatId: "selector-chat", source: "Classic", runtime: "main", text: "Continue", attachments: [], attachmentCount: 0 } }), null);
    await runtime.tools.Chat.createNew({ sourceChatId: "selector-chat" });
    assert.deepEqual(await runtime.binding(), before);
  }
});

/** The native preferences API returns a complete immutable collection, not one role per request. */
test("group model presentation reads all selected roles from one collection snapshot", async t => {
  const runtime = await selectorEnvironment(t);
  const { models } = await runtime.tools.Models.listSummaries();
  const global = { providerId: models[0].providerId, modelId: models[0].modelId };
  const fixed = { providerId: "fixed-provider", modelId: "fixed-model" };
  const cards = [];
  for (let i = 0; i < 12; i++) {
    const values = { name: "Role " + i };
    if (i % 2 === 0) Object.assign(values, { chatModelBindingMode: "FIXED_MODEL", chatProviderId: fixed.providerId, chatModelId: fixed.modelId });
    cards.push(await runtime.api("character.create", { values }));
  }
  // Keep the other role in the same native preference collection, but outside this group's selection.
  await runtime.api("character.create", { values: { name: "Unrelated role" } });
  const group = await runtime.api("group.create", { values: { name: "Large group", members: cards.map((card, i) => ({ characterCardId: card.id, orderIndex: cards.length - i })) } });
  await runtime.api("chat.configuration.binding.write", { chatId: "selector-chat", selection: "group:" + group.id });
  const selection = () => runtime.api("chat.model.selection", { chatId: "selector-chat", defaultModelBinding: global });
  const countReads = name => runtime.disk.calls.filter(call => call.method === "storage.preferences.data" && call.args[0].endsWith("/" + name + ".preferences.json")).length;
  runtime.disk.clearCalls();
  const result = plain(await selection());
  const expected = cards.map((card, i) => ({ id: card.id, name: card.name, binding: i % 2 === 0 ? fixed : global, followsGlobal: i % 2 !== 0 })).reverse();
  assert.deepEqual(result.participants, expected);
  // One cards read belongs to binding validation; one is the actual model projection.
  assert.equal(countReads("cards"), 2, "group model projection must not reload the full card collection for each member");
  assert.equal(countReads("groups"), 2);

  // A fresh request must never use a retained snapshot after a role changes.
  await runtime.api("character.update", { id: cards[0].id, changes: { name: "Renamed role", chatModelBindingMode: "FOLLOW_GLOBAL", chatProviderId: null, chatModelId: null } });
  runtime.disk.clearCalls();
  expected[expected.length - 1] = { id: cards[0].id, name: "Renamed role", binding: global, followsGlobal: true };
  assert.deepEqual(plain(await selection()).participants, expected);
  assert.equal(countReads("cards"), 2);
});

/** A new-chat draft resolves its own selected group without consulting any chat binding. */
test("draft group model presentation reads the role collection once", async t => {
  const runtime = await selectorEnvironment(t);
  const { models } = await runtime.tools.Models.listSummaries();
  const global = { providerId: models[0].providerId, modelId: models[0].modelId };
  const cards = [];
  for (let i = 0; i < 8; i++) cards.push(await runtime.api("character.create", { values: { name: "Draft role " + i } }));
  const group = await runtime.api("group.create", { values: { name: "Draft group", members: cards.map((card, i) => ({ characterCardId: card.id, orderIndex: i })) } });
  await runtime.api("activePrompt.setGroup", { id: group.id });
  runtime.disk.clearCalls();
  const result = plain(await runtime.api("chat.model.selection", { chatId: null, defaultModelBinding: global }));
  assert.deepEqual(result.participants, cards.map(card => ({ id: card.id, name: card.name, binding: global, followsGlobal: true })));
  const reads = runtime.disk.calls.filter(call => call.method === "storage.preferences.data").map(call => call.args[0].split("/").pop());
  assert.equal(reads.filter(file => file === "cards.preferences.json").length, 1);
  assert.equal(reads.filter(file => file === "groups.preferences.json").length, 1);
  assert.equal(reads.filter(file => file === "chats.preferences.json").length, 0);
});
