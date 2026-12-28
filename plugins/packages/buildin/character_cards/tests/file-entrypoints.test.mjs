import assert from "node:assert/strict";
import test from "node:test";
import path from "node:path";
import { readFile, writeFile } from "node:fs/promises";
import { createDiskHarness } from "./disk-files.mjs";
import { openPlugin } from "./plugin-entry-harness.mjs";
import { createHostDirectoriesFixture } from "./host-directories-fixture.mjs";
import { loadModule, plain } from "./runtime.mjs";

// These explicit typed directory inputs isolate unit-test dependencies; they are not native-host configuration evidence.
const directoryInput = plain(loadModule("tests/host-directories-input.ts").hostDirectoriesTestInput);
const snapshotDirectoryMethods = ["Models.listSummaries", "Tts.listConfigs", "Catalog.readToolSources"];

/** Requires the real main callbacks to call exactly the declared SDK methods with their actual no-argument contract. */
function assertDirectoryCalls(settings, methods) {
  assert.deepEqual(settings.calls, methods.map(
    /** Preserves each expected actual callback invocation, including its order and zero arguments. */
    method => ({ method, args: [] }),
  ));
}

/** Compares the complete returned snapshot with independently read authoritative disk state and explicit host-test inputs. */
function assertCompleteSnapshot(snapshot, state) {
  const byId = values => [...values].sort((left, right) => left.id.localeCompare(right.id));
  const actual = plain(snapshot);
  assert.deepEqual(
    { ...actual, cards: byId(actual.cards), groups: byId(actual.groups), stores: byId(actual.stores), tags: byId(actual.tags) },
    { cards: byId(state.cards), groups: byId(state.groups), stores: byId(state.stores), tags: byId(state.tags), active: state.active,
      memoryOwnerKeys: state.owners.map(owner => owner.ownerKey), memoryPreferences: state.memoryPreferences, models: directoryInput.models, ttsConfigs: directoryInput.ttsConfigs, toolCatalog: directoryInput.toolCatalog },
  );
}

/** Rejects every file mutation rather than counting only successful state publications. */
function assertNoMutations(disk) {
  assert.deepEqual(disk.calls.filter(
    /** Matches the exact declared file mutation methods without guessing paths or API names. */
    call => call.method === "write" || call.method === "move" || call.method === "mkdir" || call.method === "deleteFile",
  ), []);
}

/** Publishes through actual registered providers, reads through actual Web IPC, and reopens a separate runtime owner. */
test("registered API command and Web IPC share actual file-backed character records across restart", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), plugin = openPlugin(disk);
  assert.equal(disk.calls.length, 0, "Registration must not initialize or synthesize business data");
  const created = await plugin.api("character.create", { values: { name: "真实 API 创建", description: "完整描述", otherContentVoice: "语音附加内容", advancedCustomPrompt: "完整高级提示", marks: "完整备注", toolAccessConfig: { enabled: true, allowedBuiltinTools: ["explicit-builtin", "use_package"], allowedPackages: ["explicit-package"], allowedSkills: ["explicit-skill"], allowedMcpServers: ["explicit-mcp"] } } });
  const read = await plugin.web({ action: "getCharacter", id: created.id });
  assert.deepEqual(plain(read), plain(created));
  const changed = await plugin.command("character", ["update", created.id, "description", "实际命令修改"]);
  assert.equal(Object.hasOwn(changed, "stderr"), false, JSON.stringify(plain(changed)));
  const viaApi = await plugin.api("character.get", { id: created.id });
  assert.equal(viaApi.description, "实际命令修改"); assert.equal(viaApi.otherContentVoice, created.otherContentVoice);
  assert.deepEqual(plain(await plugin.web({ action: "getCharacter", id: created.id })), plain(viaApi));
  const file = path.join(disk.directory, "character-memory", "state.json"), state = JSON.parse(await disk.stateBytes().toString("utf8"));
  assert.deepEqual(state.cards.find(
    /** Locates the actual generated identity in the independently read authoritative bytes. */
    card => card.id === created.id,
  ), plain(viaApi));
  const reopened = openPlugin(disk);
  assert.deepEqual(plain(await reopened.api("character.get", { id: created.id })), plain(viaApi));
  assert.deepEqual(plain(await reopened.web({ action: "getCharacter", id: created.id })), plain(viaApi));
});

/** An incomplete synchronized peer must not prevent edits to a healthy character. */
test("registered service isolates a missing peer memory owner and refreshes external changes", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" });
  await loadModule("src/storage/database.ts", disk.globals).DatabaseCharacterRepository.open();
  disk.storage.inspectPreferences("cards", values => {
    values.record_pending = { ...values.record_default, id: "pending" };
  });
  disk.clearCalls();
  const plugin = openPlugin(disk);
  assert.deepEqual(plain(await plugin.api("character.list", {})).map(card => card.id).sort(), ["default", "pending"]);
  assertNoMutations(disk);
  assert.equal((await plugin.api("character.update", { id: "default", changes: { name: "Healthy edit" } })).name, "Healthy edit");
  disk.clearCalls();
  assert.equal((await plugin.api("memory.settings.read", { ownerKey: "character:pending" })).autoSaveIntervalMinutes, 5);
  assertNoMutations(disk);
  disk.storage.inspectPreferences("cards", values => { delete values.record_pending; });
  assert.deepEqual(plain(await plugin.api("character.list", {})).map(card => card.id), ["default"]);
  assert.equal((await plugin.api("character.update", { id: "default", changes: { name: "Synchronized" } })).name, "Synchronized");
});

/** All entrypoints decode the same defaults without performing a repair write. */
test("registered API command and Web IPC read partial current cards without startup writes", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" });
  await loadModule("src/storage/database.ts", disk.globals).DatabaseCharacterRepository.open();
  disk.storage.inspectPreferences("cards", values => {
    delete values.record_default.createdAt;
    delete values.record_default.toolAccessConfig;
    values.record_default.memoryBindingMode = "BROKEN";
  });
  disk.clearCalls(); const plugin = openPlugin(disk);
  const cards = plain(await plugin.api("character.list", {}));
  const card = plain(await plugin.web({ action: "getCharacter", id: "default" }));
  assert.deepEqual(card, cards[0]);
  assert.equal(card.createdAt, 0); assert.equal(card.memoryBindingMode, "CHARACTER");
  assert.equal(card.toolAccessConfig.enabled, false);
  const command = await plugin.command("character", ["list"]);
  assert.deepEqual(plain(command.json), cards);
  assert.equal(disk.storage.inspectPreferences("cards", values => values.record_default.memoryBindingMode), "BROKEN");
  assertNoMutations(disk);
});

/** Executes real main and file-backed snapshot logic with explicit SDK directory inputs, not native-host integration. */
test("registered management Web IPC preserves a full file-backed snapshot with explicit host directory test inputs", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), settings = createHostDirectoriesFixture(disk, directoryInput), plugin = openPlugin(settings.harness);
  assert.equal(settings.calls.length, 0, "Registration must not read configured directories");
  assert.equal(disk.calls.length, 0, "Registration must not open plugin files");
  const managementRoute = "toolpkg:com.operit.character_cards:ui:main", attachmentRoute = "toolpkg:com.operit.character_cards:ui:memory-attachment";
  assert.equal(plugin.routes.length, 9);
  assert.deepEqual(plain(plugin.routes.map(
    /** Inspects the actual route identities and lifetimes without rendering either screen or synthesizing a host. */
    route => ({ id: route.id, route: route.route, runtime: route.runtime, keepAlive: route.keepAlive }),
  )), [
    { id: "main", route: managementRoute, runtime: "compose_dsl", keepAlive: true },
    { id: "memory-attachment", route: attachmentRoute, runtime: "compose_dsl", keepAlive: false },
    { id: "chat-sidebar", route: "toolpkg:com.operit.character_cards:ui:chat-sidebar", runtime: "compose_dsl", keepAlive: true },
    { id: "chat-input-menu", route: "toolpkg:com.operit.character_cards:ui:chat-input-menu", runtime: "compose_dsl", keepAlive: false },
    { id: "selection", route: "toolpkg:com.operit.character_cards:ui:selection", runtime: "compose_dsl", keepAlive: false },
    { id: "group-execution", route: "toolpkg:com.operit.character_cards:ui:group-execution", runtime: "compose_dsl", keepAlive: false },
    { id: "memory", route: "toolpkg:com.operit.character_cards:ui:memory", runtime: "compose_dsl", keepAlive: true },
    { id: "chat-input-memory", route: "toolpkg:com.operit.character_cards:ui:chat-input-memory", runtime: "compose_dsl", keepAlive: false },
    { id: "memory-status", route: "toolpkg:com.operit.character_cards:ui:memory-status", runtime: "compose_dsl", keepAlive: false },
  ]);
  assert.equal(typeof plugin.routes[0].screen, "function"); assert.equal(typeof plugin.routes[1].screen, "function");
  assert.notEqual(plugin.routes[0].screen, plugin.routes[1].screen);
  for (const route of plugin.routes) assert.equal(typeof route.screen, "function");
  assert.equal(new Set(plugin.routes.map(
    /** Requires actual independent screen identity rather than accepting a reused editor callback. */
    entry => entry.screen,
   )).size, 9);
  assert.equal(plugin.navigation.length, 7);
  const sidebar = plugin.navigation.filter(
    /** Requires one actual sidebar entry rather than accepting any route that happens to match it. */
    entry => entry.surface === "main_sidebar_plugins",
  );
  assert.equal(sidebar.length, 2); assert.equal(sidebar[0].route, managementRoute);
  const attachment = plugin.navigation.filter(
    /** Requires exactly one formal attachment registration published by the actual main module. */
    entry => entry.surface === "chat_attachments",
  );
  assert.equal(attachment.length, 1);
  assert.deepEqual(plain(attachment[0]), { id: "memory-attachment", route: attachmentRoute, surface: "chat_attachments", title: { zh: "记忆附件", en: "Memory attachment" }, icon: "Memory", order: 150, params: { mode: "memory-attachment", ownerKey: null, folderPath: null } });
  assert.equal(Object.hasOwn(attachment[0], "action"), false);
  const snapshot = await plugin.web({ action: "snapshot" });
  assert.ok(Array.isArray(snapshot.cards)); assert.ok(Array.isArray(snapshot.models)); assert.ok(Array.isArray(snapshot.ttsConfigs));
  assert.ok(snapshot.cards.length > 0);
  const file = path.join(disk.directory, "character-memory", "state.json"), state = JSON.parse(await disk.stateBytes().toString("utf8"));
  assertDirectoryCalls(settings, snapshotDirectoryMethods);
  assertCompleteSnapshot(snapshot, state);
  settings.clearCalls(); disk.clearCalls();
  assertCompleteSnapshot(await plugin.api("snapshot", {}), state);
  assertDirectoryCalls(settings, snapshotDirectoryMethods); assertNoMutations(disk);
  settings.clearCalls(); disk.clearCalls();
  const reopened = openPlugin(settings.harness);
  assertCompleteSnapshot(await reopened.web({ action: "snapshot" }), state);
  assertDirectoryCalls(settings, snapshotDirectoryMethods); assertNoMutations(disk);
});

/** Executes actual staged Web save with explicit SDK directory inputs and one real state-file publication. */
test("actual Web card save commits the complete staged tag change set once", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), settings = createHostDirectoriesFixture(disk, directoryInput), plugin = openPlugin(settings.harness);
  assert.equal(settings.calls.length, 0, "Actual main registration must remain lazy");
  const card = await plugin.api("character.create", { values: { name: "Web 原角色" } });
  const removed = await plugin.api("tag.create", { values: { name: "旧标签", description: "", promptContent: "旧提示", tagType: "CUSTOM" } });
  const updated = await plugin.api("tag.create", { values: { name: "保留标签", description: "", promptContent: "旧提示", tagType: "TONE" } });
  const before = path.join(disk.directory, "character-memory", "state.json"); disk.clearCalls();
  const snapshot = await plugin.web({ action: "saveCharacter", create: false, card: { ...plain(card), description: "Web 更新", ttsConfigId: directoryInput.ttsConfigs[0].id, attachedTagIds: ["draft-created", updated.id] }, tagChanges: { created: [{ draftId: "draft-created", values: { name: "新标签", description: "新描述", promptContent: "新提示", tagType: "CUSTOM" } }], updated: [{ id: updated.id, name: updated.name, description: "修改描述", promptContent: "修改提示", tagType: updated.tagType }], deleted: [removed.id] } });
  const configurationWrites = disk.calls.filter(call => call.method === "storage.preferences.edit" && /\/(?:cards|tags)\.preferences\.json$/u.test(call.args[0]));
  assert.equal(configurationWrites.length, 2);
  assert.equal(new Set(configurationWrites.map(call => call.args[0])).size, 2);
  const state = JSON.parse(await disk.stateBytes().toString("utf8"));
  const byId = values => [...values].sort((left, right) => left.id.localeCompare(right.id));
  assert.deepEqual(byId(state.cards), byId(plain(snapshot.cards))); assert.deepEqual(byId(state.tags), byId(plain(snapshot.tags)));
  assertCompleteSnapshot(snapshot, state);
  assertDirectoryCalls(settings, ["Tts.listConfigs", ...snapshotDirectoryMethods]);
  const newTags = snapshot.tags.filter(
    /** Identifies the real staged creation by its explicit unique input name. */
    tag => tag.name === "新标签",
  );
  assert.equal(newTags.length, 1); assert.equal(typeof newTags[0].id, "string"); assert.notEqual(newTags[0].id, "draft-created");
  assert.deepEqual({ name: newTags[0].name, description: newTags[0].description, promptContent: newTags[0].promptContent, tagType: newTags[0].tagType },
    { name: "新标签", description: "新描述", promptContent: "新提示", tagType: "CUSTOM" });
  const edited = snapshot.tags.find(
    /** Resolves the exact retained identity after the staged update. */
    tag => tag.id === updated.id,
  );
  assert.equal(edited.description, "修改描述"); assert.equal(edited.promptContent, "修改提示");
  assert.equal(snapshot.tags.some(
    /** Requires that the exact staged deletion is absent from the complete returned state. */
    tag => tag.id === removed.id,
  ), false);
  const current = await plugin.api("character.get", { id: card.id }); assert.equal(current.description, "Web 更新");
  assert.equal(current.attachedTagIds.length, 2); assert.equal(current.attachedTagIds.indexOf("draft-created"), -1);
  assert.equal(current.ttsConfigId, directoryInput.ttsConfigs[0].id);
  assert.deepEqual(plain(current.attachedTagIds), [newTags[0].id, updated.id]);
  settings.clearCalls(); disk.clearCalls();
  const reopened = openPlugin(settings.harness); assert.deepEqual(plain(await reopened.api("character.get", { id: card.id })), plain(current));
  assertCompleteSnapshot(await reopened.web({ action: "snapshot" }), state);
  assertDirectoryCalls(settings, snapshotDirectoryMethods); assertNoMutations(disk);
});

/** Preserves the original IO-only harness capability boundary even after opt-in directory fixtures are available. */
test("IO-only file entrypoints reject undeclared SoftwareSettings instead of supplying an empty snapshot", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), plugin = openPlugin(disk);
  await plugin.api("character.list", {});
  const file = path.join(disk.directory, "character-memory", "state.json"), before = await disk.stateBytes();
  disk.clearCalls();
  assert.throws(
    /** Requires the original unmodified Tools proxy to reject the undeclared capability directly. */
    () => disk.globals.Tools.SoftwareSettings,
    { message: "Disk harness permits Files and Storage only: SoftwareSettings" },
  );
  await assert.rejects(plugin.web({ action: "snapshot" }), /Disk harness permits Files and Storage only: (Models|Tts|Catalog)/);
  await assert.rejects(plugin.api("snapshot", {}), /Disk harness permits Files and Storage only: (Models|Tts|Catalog)/);
  assertNoMutations(disk); assert.deepEqual(await disk.stateBytes(), before);
});

/** Keeps the explicit directory fixture narrow and immutable without treating it as native-host evidence. */
test("explicit host directory test inputs preserve values and reject undeclared host methods", async t => {
  const disk = await createDiskHarness(t), supplied = plain(directoryInput), settings = createHostDirectoriesFixture(disk, supplied);
  assert.equal(settings.harness.globals.Tools.Files, disk.files);
  const api = settings.harness.globals.Tools;
  assert.throws(
    /** Rejects the legacy caller bridge even though directory read inputs have been explicitly installed. */
    () => api.Models.exec,
    { message: "Undeclared Models fixture capability: exec" },
  );
  assert.throws(
    /** Rejects unrelated host business capabilities rather than manufacturing a successful manager. */
    () => settings.harness.globals.Tools.Memory,
    { message: "Undeclared Tools fixture capability: Memory" },
  );
  await assert.rejects(api.Models.listSummaries("unexpected"), { message: "Host directory fixture requires the SDK's zero-argument directory call: Models.listSummaries" });
  assert.equal(settings.calls.length, 0);
  supplied.models[0].capabilities.toolCall = false;
  supplied.ttsConfigs[0].headers[0].value = "mutated-supplied-header";
  supplied.toolCatalog.mcpServers[0].description = "mutated-supplied-source";
  const models = (await api.Models.listSummaries()).models, speech = (await api.Tts.listConfigs()).configs, catalog = await api.Catalog.readToolSources();
  assert.deepEqual(models, directoryInput.models); assert.deepEqual(speech, directoryInput.ttsConfigs); assert.deepEqual(catalog, directoryInput.toolCatalog);
  models[0].providerName = "mutated-returned-model"; speech[0].responsePipeline[0].path = "mutated-returned-path";
  catalog.builtinTools[0].name = "mutated-returned-tool";
  assert.deepEqual((await api.Models.listSummaries()).models, directoryInput.models);
  assert.deepEqual((await api.Tts.listConfigs()).configs, directoryInput.ttsConfigs);
  assert.deepEqual(await api.Catalog.readToolSources(), directoryInput.toolCatalog);
  assertDirectoryCalls(settings, [...snapshotDirectoryMethods, ...snapshotDirectoryMethods]);
  assert.equal(disk.calls.length, 0, "Directory test inputs must not initialize or manufacture plugin records");
  assert.deepEqual((await disk.entries()).sort(), ["config", "local"]);
  assert.deepEqual((await disk.files.list(disk.directory + "/config")).entries, []);
  assert.deepEqual((await disk.files.list(disk.directory + "/local")).entries, []);
});

for (const method of snapshotDirectoryMethods) {
  /** Propagates one exact SDK directory rejection through real API/Web service calls and aborts staged business writes. */
  test("actual entrypoints propagate " + method + " read errors without publishing staged card or tags", async t => {
    const disk = await createDiskHarness(t, { legacyIdentity: "default" }), settings = createHostDirectoriesFixture(disk, directoryInput), plugin = openPlugin(settings.harness);
    const card = await plugin.api("character.create", { values: { name: "失败读取前角色", description: "保存前描述" } });
    const updated = await plugin.api("tag.create", { values: { name: "错误前保留标签", description: "保留描述", promptContent: "保留提示", tagType: "TONE" } });
    const removed = await plugin.api("tag.create", { values: { name: "错误前删除标签", description: "删除前描述", promptContent: "删除前提示", tagType: "CUSTOM" } });
    assert.equal(card.ttsConfigId, null, "The injected failure must occur in the full snapshot after tag/card staging");
    const file = path.join(disk.directory, "character-memory", "state.json"), before = await disk.stateBytes(), state = JSON.parse(before.toString("utf8"));
    const original = new Error("Explicit test directory read failure: " + method);

    /** Requires the supplied original rejection, all real callback attempts and unchanged authoritative disk bytes. */
    async function rejectsWithoutPublication(invoke) {
      disk.clearCalls(); settings.clearCalls(); settings.failNext(method, original);
      await assert.rejects(invoke(),
        /** Rejects replacement errors, swallowed failures and fulfilled error-shaped return values. */
        error => error === original,
      );
      assertDirectoryCalls(settings, snapshotDirectoryMethods);
      assertNoMutations(disk); assert.deepEqual(await disk.stateBytes(), before);
    }

    await rejectsWithoutPublication(
      /** Calls the actual IPC-registered full snapshot request, not a mocked snapshot function. */
      () => plugin.web({ action: "snapshot" }),
    );
    await rejectsWithoutPublication(
      /** Calls the actual main-registered public snapshot provider with its declared payload. */
      () => plugin.api("snapshot", {}),
    );
    await rejectsWithoutPublication(
      /** Stages all three tag mutations and a complete card update before the actual snapshot callback rejects. */
      () => plugin.web({
        action: "saveCharacter", create: false,
        card: { ...plain(card), description: "不得写入的修改", attachedTagIds: ["failed-draft", updated.id] },
        tagChanges: {
          created: [{ draftId: "failed-draft", values: { name: "不得写入的新标签", description: "不得写入", promptContent: "不得写入", tagType: "CUSTOM" } }],
          updated: [{ ...plain(updated), description: "不得写入的标签修改", promptContent: "不得写入的提示" }],
          deleted: [removed.id],
        },
      }),
    );
    assert.deepEqual(plain(await plugin.api("character.get", { id: card.id })), plain(card));
    assert.deepEqual(plain(await plugin.api("tag.list", {})), state.tags);
    settings.clearCalls(); disk.clearCalls();
    assertCompleteSnapshot(await plugin.web({ action: "snapshot" }), state);
    assertDirectoryCalls(settings, snapshotDirectoryMethods); assertNoMutations(disk);
    settings.clearCalls(); disk.clearCalls();
    const reopened = openPlugin(settings.harness);
    assertCompleteSnapshot(await reopened.api("snapshot", {}), state);
    assertDirectoryCalls(settings, snapshotDirectoryMethods); assertNoMutations(disk);
  });
}

/** The native main runtime evaluates the bundle independently of registration-only capture. */
test("independently evaluated main API connects lazy directory readers without calling registerToolPkg", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), calls = [];
  const failure = new Error("EXACT_NATIVE_DIRECTORY_REJECTION");
  const globals = {
    ...disk.globals,
    Tools: {
      Files: disk.files, Storage: disk.storage,
      Models: {
        /** Records the real directory read attempt and rejects instead of simulating production success. */
        async listSummaries() { calls.push("Models.listSummaries"); throw failure; }
  }, Tts: {
        /** Rejects another real dependency without inventing a configured TTS directory. */
        async listConfigs() { calls.push("Tts.listConfigs"); throw failure; }
  }, Catalog: {
        /** Rejects another real dependency without inventing a complete tool catalog. */
        async readToolSources() { calls.push("Catalog.readToolSources"); throw failure; }
  },
    },
    ToolPkg: {
      ...disk.globals.ToolPkg,
      ipc: {
        /** Accepts module channel declaration only; no successful service response is supplied. */
        on() {},
      },
    },
  };
  const main = loadModule("src/main.ts", globals);
  assert.equal(disk.calls.length, 0, "Evaluation must not open business files");
  assert.deepEqual(calls, [], "Evaluation must not read host settings eagerly");
  await assert.rejects(
    /** Invokes the actual exported provider on the independent runtime, bypassing registration-only capture. */
    main.snapshotApi({ callerPackage: "host", payload: {} }),
    /** Requires the original host rejection, not the missing-reader failure caught by native CLI testing. */
    error => error === failure,
  );
  assert.deepEqual(calls, ["Models.listSummaries", "Tts.listConfigs", "Catalog.readToolSources"]);
});


/** Public API invocation evaluates a fresh module, not the old registration runtime's globals. */
test("fresh exported chat UI APIs retain package routes without replaying registration", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" });
  const settings = createHostDirectoriesFixture(disk, directoryInput);
  const registered = openPlugin(settings.harness);
  await registered.api("character.list", {});
  const fresh = loadModule("src/main.ts", {
    ...settings.harness.globals,
    ToolPkg: { ...settings.harness.globals.ToolPkg, ipc: { on() {} } },
  });
  const event = { callerPackage: "host", payload: { chatId: null } };
  const menu = plain(await fresh.chatContextActionsApi(event));
  const registeredRouteIds = registered.routes.map(route => "toolpkg:com.operit.character_cards:ui:" + route.id);
  assert.equal(Object.hasOwn(menu, "selectors"), false);
  const menuEntries = registered.navigation.filter(
    /** Requires the single registered DSL surface rather than host-projected selector metadata. */
    entry => entry.surface === "chat_input_menu",
  );
  assert.equal(menuEntries.length, 1);
  assert.ok(registeredRouteIds.includes(menuEntries[0].route));
  const sections = plain(await fresh.chatListSectionsApi({ callerPackage: "host", payload: { chats: [] } }));
  assert.ok(Array.isArray(sections.sections));
});


test("sidebar preparation supplies avatar paths without binary reads or opening a UI", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), settings = createHostDirectoriesFixture(disk, directoryInput);
  const avatar = path.join(disk.directory, "prepared-avatar.png");
  await writeFile(avatar, Buffer.from("iVBORw0KGgo=", "base64"));
  const extensionReads = [];
  let binaryReads = 0;
  const harness = { ...settings.harness, globals: { ...settings.harness.globals,
    Tools: { ...settings.harness.globals.Tools, Files: { ...settings.harness.globals.Tools.Files, readBinary: async () => { binaryReads++; throw new Error("Preparation must not read avatar bytes"); } }, Chat: { readExtension: async request => { extensionReads.push(request); return { extension: null }; } } },
    ToolPkg: { ...settings.harness.globals.ToolPkg, readResource: async (key, file) => {
      assert.equal(key, "character_default_avatar"); assert.equal(file, "operit-avatar.png"); return avatar;
    } },
  } };
  const plugin = openPlugin(harness);
  assert.equal(disk.calls.length, 0, "Registration must stay lazy");
  await assert.rejects(plugin.apis.get("chat.sidebar.prepare").function({ callerPackage: "other", payload: { chats: [] } }), /authenticated host/);
  const chats = [{ id: "prepared-chat", title: "提前加载", updatedAt: "1", displayOrder: 0,
    workspaceId: null, workspaceName: null, locked: false, pinned: false, group: null, parentChatId: null }];
  const result = plain(await plugin.api("chat.sidebar.prepare", { chats }));
  assert.equal(result.entries.length, 1);
  assert.equal(result.entries[0].entryId, "sidebar-characters");
  const prepared = result.entries[0].data;
  assert.equal(prepared.context, JSON.stringify({ input: { view: "characters" }, chats }));
  assert.equal(prepared.data.view, "characters");
  assert.ok(prepared.data.sections.some(section => section.kind === "card"));
  assert.equal(prepared.defaultAvatar, avatar);
  assert.equal(binaryReads, 0);
  assert.equal(extensionReads.length, 0);
  assert.equal(prepared.data.sections.find(section => section.kind === "unbound").chats[0].id, "prepared-chat");
});
