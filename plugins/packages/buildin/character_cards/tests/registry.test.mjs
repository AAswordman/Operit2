import assert from "node:assert/strict";
import test from "node:test";
import { fixture } from "./fixtures.mjs";
import { interfaceMembers, loadModule, plain } from "./runtime.mjs";

const roots = ["character", "group", "tag", "active-prompt", "memory"];

/** Keeps input-menu layout out of public display metadata now that the actual DSL route owns rendering. */
test("chat context projection publishes display data while its menu renders through DSL", async () => {
  const api = loadModule("src/ui-contributions.ts"), directory = fixture().snapshot;
  const routes = { editor: "editor-route", selection: "selection-route", execution: "execution-route" };
  for (const selection of [null, "model:chat", "card:missing", "group:missing", "card:operit", "card:travel", "group:group-one"]) {
    const context = plain(await api.contextActions(routes, { chatId: "explicit-chat", selection }, directory));
    assert.deepEqual(Object.keys(context).sort(), context.identity ? ["avatars", "backgroundUri", "identity"] : ["backgroundUri", "identity"]);
    if (selection === null || selection === "model:chat" || selection.endsWith(":missing")) assert.equal(context.identity, null);
    else {
      assert.deepEqual(Object.keys(context.identity).sort(), ["avatarAction", "avatarUri", "title"]);
      assert.equal(Object.hasOwn(context.identity, "action"), false, "Display titles must not publish a generic click action");
      assert.equal(context.identity.avatarAction.routeId, routes.editor);
      if (selection === "card:operit") assert.equal(context.identity.title, "Operit");
    }
  }
  const bindings = ["card:missing", "group:missing", "model:chat", "card:operit"].map((selection, index) => ({ chatId: "chat-" + index, selection }));
  const sections = plain(api.listSections(routes.editor, directory, bindings, [...bindings.map(binding => binding.chatId), "unbound-chat"])).sections;
  assert.deepEqual(sections.find(section => section.id === "model:chat").chatIds, ["chat-0", "chat-1", "chat-2", "unbound-chat"]);
  assert.deepEqual(sections.find(section => section.id === "card:operit").chatIds, ["chat-3"]);
});

/** Exercises stored composites, device-local presets, group isolation and removal. */
test("chat avatar settings follow frame changes and member selection", async () => {
  const api = loadModule("src/ui-contributions.ts", {
    ToolPkg: { readResource: async key => `/exports/${key}.webp` },
  });
  const directory = fixture().snapshot, [card, other] = directory.cards;
  const transform = { scale: 110, offsetX: 5, offsetY: -8 };
  card.userName = "Alex";
  card.userAvatar = { avatarUri: "user.gif", avatarSourceUri: "photo.png", avatarFrameUri: "frame.webp", avatarFrameTransform: transform };
  Object.assign(card, { avatarUri: "ai.gif", avatarSourceUri: "shared.png", avatarFrameUri: "resources/frames/moon.webp",
    avatarFrameTransform: { scale: 100, offsetX: 0, offsetY: 0 } });
  other.avatarUri = "shared.png";
  /** Reads the same selection projection as the host. */
  async function avatars(selection) {
    return plain(await api.contextActions({ editor: "edit" }, { chatId: null, selection }, directory)).avatars;
  }
  const operit = { uri: "shared.png", frame: { uri: "/exports/avatar_frame_moon.webp", scale: 100, offsetX: 0, offsetY: 0 } };
  const travel = { uri: "shared.png", frame: null };
  assert.deepEqual(await avatars("card:operit"), {
    userName: "Alex", user: { uri: "photo.png", frame: { uri: "frame.webp", ...transform } },
    participants: { operit }, previewParticipantId: "operit",
  });
  assert.deepEqual(await avatars("group:group-one"), {
    userName: null, user: null, participants: { operit, travel }, previewParticipantId: null,
  });
  assert.deepEqual((await avatars("card:travel")).participants, { travel });
  card.avatarFrameUri = null;
  card.avatarUri = "shared.png";
  assert.deepEqual((await avatars("card:operit")).participants.operit, travel);
});

/** Builds a real SDK-shaped command event for parser/help checks without business persistence. */
function commandEvent(name, args) {
  return { event: "core_command", eventName: "core_command", eventPayload: { commandId: name, commandName: name, args, json: true } };
}

/** Captures provider registrations only; it implements no production business operations. */
test("plugin registers exactly the transferred provider roots using the actual generic SDK signature", async () => {
  const definitions = [];
  const registry = { registerCoreCommand:
    /** Records only the actual registration definition published by the plugin. */
    definition => definitions.push(definition),
  };
  const api = loadModule("src/commands.ts", { ToolPkg: registry });
  api.registerDomainCommands();
  assert.deepEqual(definitions.map(
    /** Compares declared root names without constructing caller command arrays. */
    definition => definition.name,
  ), roots);
  const fields = interfaceMembers("../../../../types/v201/toolpkg.d.ts", "CoreCommandRegistration");
  for (const definition of definitions) {
    assert.deepEqual(Object.keys(definition).sort(), fields.filter(field => field !== "args" || Object.hasOwn(definition, field)).sort());
    assert.equal(definition.id, definition.name); assert.equal(typeof definition.function, "function");
    const result = await definition.function(commandEvent(definition.name, ["help"]));
    assert.ok(result.stdout.length > 0); assert.ok(result.json.usage.length > 0);
    assert.equal(Object.hasOwn(result.json, "ok"), false);
  }
});

/** Requires public registrations to cover the typed plugin domain catalog without calling dependency APIs. */
test("every declared domain method is published as a provider registerApi callback", () => {
  const definitions = [], registry = { registerApi:
    /** Records a provider callback without emulating its business service. */
    definition => definitions.push(definition),
  };
  const api = loadModule("src/public-api.ts", { ToolPkg: registry });
  api.registerDomainApis();
  const declared = [...interfaceMembers("../src/api.ts", "DomainOperations"), "memory.query",
    "chat.configuration.draft.resolve", "chat.configuration.draft.commit", "chat.configuration.draft.abort", "chat.configuration.delete", "chat.groupTurn", "avatar.default", "chat.identity", "chat.presentation"].sort();
  const names = definitions.map(
    /** Preserves each stable published method name. */
    definition => definition.name,
  );
  assert.equal(new Set(names).size, names.length);
  assert.deepEqual([...names].sort(), declared);
  for (const definition of definitions) assert.deepEqual(Object.keys(definition).sort(), ["function", "name"]);
  for (const definition of definitions) assert.equal(typeof definition.function, "function");
});

/** Verifies command-provider parsing retains the complete record and creates a domain invocation, not a caller. */
test("full-record character update parses to one typed domain invocation", () => {
  const api = loadModule("src/commands.ts"), record = fixture().snapshot.cards[1];
  record.ttsConfigId = "tts-one";
  record.toolAccessConfig = { enabled: true, allowedBuiltinTools: ["builtin"], allowedPackages: ["package"], allowedSkills: ["skill"], allowedMcpServers: ["mcp"] };
  record.sharedMemoryMounts = [{ sharedMemoryId: "shared-main", readable: true, writable: false }];
  const parsed = api.parseCharacterCommand(["update", record.id, "--record", JSON.stringify(record)]);
  const { id, ...changes } = record;
  assert.equal(parsed.kind, "domain"); assert.equal(parsed.operation, "character.update");
  assert.deepEqual(plain(parsed.payload), { id, changes }); assert.equal(typeof parsed.execute, "function");
});

/** Verifies memory provider parsing keeps the exact selected owner and title-addressed repository query. */
test("memory command provider retains exact shared owner scope", () => {
  const api = loadModule("src/commands.ts");
  const parsed = api.parseMemoryCommand(["shared", "shared-main", "item", "search", "不需要子串命中"]);
  assert.equal(parsed.kind, "domain"); assert.equal(parsed.operation, "memory.search");
  assert.deepEqual(plain(parsed.payload), { ownerKey: "shared:shared-main", query: "不需要子串命中" });
  assert.throws(() => api.parseMemoryCommand(["character", "wrong:id", "graph"]), /character:<id> or shared:<id>/);
});

/** Verifies the import command keeps pasted JSON inline and defers a file path without reading it during parsing. */
test("memory import accepts pasted JSON or a file path", () => {
  const api = loadModule("src/commands.ts");
  const inline = api.parseMemoryCommand(["character", "operit", "import", "SKIP", '{"version":"2.0"}']);
  assert.equal(inline.kind, "domain"); assert.equal(inline.operation, "memory.import");
  assert.deepEqual(plain(inline.payload), { ownerKey: "character:operit", strategy: "SKIP", content: '{"version":"2.0"}' });
  const file = api.parseMemoryCommand(["character", "operit", "import", "UPDATE", "/home/test/backup.json"]);
  assert.equal(file.kind, "deferred"); assert.equal(typeof file.execute, "function");
  assert.throws(() => api.parseMemoryCommand(["character", "operit", "import", "REPLACE", "/home/test/backup.json"]), /SKIP \| UPDATE \| CREATE_NEW/);
});

/** Verifies invalid host command events remain explicit failures in text and structured outputs. */
test("invalid command events report errors instead of empty successful results", async () => {
  const api = loadModule("src/commands.ts");
  const result = await api.onCharacterCommand(commandEvent("memory", ["list"]));
  assert.equal(result.json.ok, false); assert.equal(result.json.error.code, "invalid_arguments");
  assert.match(result.stderr, /does not match character/);
  const args = await api.onMemoryCommand(commandEvent("memory", ["shared", "shared-main", "graph", "trailing"]));
  assert.equal(args.json.ok, false); assert.equal(args.json.error.code, "invalid_arguments");
  assert.equal(Object.hasOwn(args.json, "items"), false);
});

/** Verifies four distinct route handlers and exact registered surfaces without launching UI or opening storage. */
test("one character-and-memory package registers native selection, embedded sidebar, management and attachment routes", () => {
  const routes = [], navigation = [], ipc = [];
  const registry = {
    /** Captures the route without constructing a browser host. */
    registerUiRoute: definition => routes.push(definition),
    /** Captures the exact host navigation surface. */
    registerNavigationEntry: definition => navigation.push(definition),
    ipc: {
      /** Captures the package-owned operation channel. */
      on: (name, handler) => ipc.push({ name, handler }),
    },
  };
  const api = loadModule("src/host.ts", { ToolPkg: registry });
  /** Provides only a named management screen callback for registration metadata inspection. */
  const screen = () => { throw new Error("Registration tests do not render production UI"); };
  /** Supplies a distinct attachment callback so its registration cannot accidentally reuse the management screen. */
  const attachmentScreen = () => { throw new Error("Registration tests do not render production attachment UI"); };
  /** Supplies the independently embedded sidebar handler instead of reusing the editor. */
  const sidebarScreen = () => { throw new Error("Registration tests do not render the embedded sidebar"); };
  /** Supplies the compact native selector handler instead of a management or attachment WebView. */
  const selectionScreen = () => { throw new Error("Registration tests do not render the native selector"); };
  /** Supplies a distinct native execution-controls screen for its actual route registration. */
  const groupExecutionScreen = () => { throw new Error("Registration tests do not render group controls"); };
  const memoryScreen = () => { throw new Error("Registration tests do not render memory UI"); };
  /** Supplies the independent embedded input-menu renderer. */
  const inputMenuScreen = () => { throw new Error("Registration tests do not render input-menu UI"); };
  const memoryMenuScreen = () => { throw new Error("Registration does not render memory controls"); };
  const memoryStatusScreen = () => { throw new Error("Registration does not render memory status"); };
  assert.equal(api.register({ id: "com.operit.character_cards", title: "角色卡", icon: "Badge", order: 150 }, screen, attachmentScreen, sidebarScreen, selectionScreen, groupExecutionScreen, memoryScreen, inputMenuScreen, memoryMenuScreen, memoryStatusScreen), true);
  api.registerUiRequestChannel();
  const managementRoute = "toolpkg:com.operit.character_cards:ui:main";
  const attachmentRoute = "toolpkg:com.operit.character_cards:ui:memory-attachment";
  assert.equal(routes.length, 9);
  assert.deepEqual(plain(routes), [
    { id: "main", route: managementRoute, runtime: "compose_dsl", keepAlive: true, title: { zh: "角色卡", en: "Characters" } },
    { id: "memory-attachment", route: attachmentRoute, runtime: "compose_dsl", keepAlive: false, title: { zh: "记忆附件", en: "Memory attachment" } },
    { id: "chat-sidebar", route: "toolpkg:com.operit.character_cards:ui:chat-sidebar", runtime: "compose_dsl", keepAlive: true, title: { zh: "会话侧边栏", en: "Chat sidebar" } },
    { id: "chat-input-menu", route: "toolpkg:com.operit.character_cards:ui:chat-input-menu", runtime: "compose_dsl", keepAlive: false, title: { zh: "当前角色卡", en: "Current character" } },
    { id: "selection", route: "toolpkg:com.operit.character_cards:ui:selection", runtime: "compose_dsl", keepAlive: false, title: { zh: "切换角色卡或群组", en: "Switch character or group" } },
    { id: "group-execution", route: "toolpkg:com.operit.character_cards:ui:group-execution", runtime: "compose_dsl", keepAlive: false, title: { zh: "群组执行", en: "Group execution" } },
    { id: "memory", route: "toolpkg:com.operit.character_cards:ui:memory", runtime: "compose_dsl", keepAlive: true, title: { zh: "记忆", en: "Memory" } },
    { id: "chat-input-memory", route: "toolpkg:com.operit.character_cards:ui:chat-input-memory", runtime: "compose_dsl", keepAlive: false, title: { zh: "记忆", en: "Memory" } },
    { id: "memory-status", route: "toolpkg:com.operit.character_cards:ui:memory-status", runtime: "compose_dsl", keepAlive: false, title: { zh: "记忆状态", en: "Memory status" } },
  ]);
  assert.equal(routes[0].screen, screen); assert.equal(routes[1].screen, attachmentScreen);
  assert.equal(routes[2].screen, sidebarScreen); assert.equal(routes[3].screen, inputMenuScreen); assert.equal(routes[4].screen, selectionScreen); assert.equal(routes[5].screen, groupExecutionScreen); assert.equal(routes[6].screen, memoryScreen);
  assert.equal(new Set(routes.map(
    /** Requires five independent real screen callbacks, not aliases of the management page. */
    entry => entry.screen,
  )).size, 9);
  assert.equal(navigation.length, 7);
  assert.deepEqual(plain(navigation.filter(
    /** Requires exactly one directly embedded input-menu registration. */
    entry => entry.surface === "chat_input_menu",
  )), [{ id: "current-character", route: "toolpkg:com.operit.character_cards:ui:chat-input-menu", surface: "chat_input_menu", title: { zh: "当前角色卡", en: "Current character" }, order: 150, params: {} }]);
  assert.deepEqual(plain(navigation.filter(
    /** Validates the single legacy role tab and their exact opaque input on the shared registered sidebar route. */
    entry => entry.surface === "chat_sidebar_tabs",
  )), [
    { id: "sidebar-characters", route: "toolpkg:com.operit.character_cards:ui:chat-sidebar", surface: "chat_sidebar_tabs", title: { zh: "角色卡", en: "Characters" }, icon: "Badge", order: 150, params: { view: "characters" } },
  ]);
  const sidebar = navigation.filter(
    /** Requires exactly the host's sidebar extension surface. */
    definition => definition.surface === "main_sidebar_plugins",
  );
  assert.equal(sidebar.length, 2);
  assert.deepEqual(plain(sidebar[0]), { id: "sidebar", route: managementRoute, surface: "main_sidebar_plugins", title: { zh: "角色卡", en: "Characters" }, icon: "Badge", order: 150 });
  assert.deepEqual(plain(sidebar[1]), { id: "memory-settings", route: "toolpkg:com.operit.character_cards:ui:memory", surface: "main_sidebar_plugins", title: { zh: "记忆", en: "Memory" }, icon: "Memory", order: 151 });
  const toolbox = navigation.filter(
    /** Keeps the existing toolbox entry separate from attachment registration. */
    definition => definition.surface === "toolbox",
  );
  assert.equal(toolbox.length, 1); assert.equal(toolbox[0].route, managementRoute);
  const attachments = navigation.filter(
    /** Selects the formal plus-menu registration rather than a public API source. */
    definition => definition.surface === "chat_attachments",
  );
  assert.equal(attachments.length, 1);
  assert.deepEqual(plain(attachments[0]), { id: "memory-attachment", route: attachmentRoute, surface: "chat_attachments", title: { zh: "记忆附件", en: "Memory attachment" }, icon: "Memory", order: 150, params: { mode: "memory-attachment", ownerKey: null, folderPath: null } });
  assert.equal(Object.hasOwn(attachments[0], "action"), false);
  assert.deepEqual(ipc.map(
    /** Requires UI, domain and independent initialization recovery channels exactly once. */
    entry => entry.name,
  ), ["character-memory.request", "character-memory.domain", "character-memory.initialization"]);
  assert.equal(ipc[0].handler, api.receiveUiRequest);
  assert.equal(ipc[1].handler, api.receiveDomainRequest);
  assert.equal(ipc[2].handler, api.receiveInitializationRecovery);
});

/** Executes registered negative paths without installing production data, business globals, or a successful host. */
test("unconnected registered business providers surface dependency failures rather than fixture records", async () => {
  const definitions = [], registry = { registerApi:
    /** Captures genuine provider functions without implementing the missing persistence boundary. */
    definition => definitions.push(definition),
  };
  const api = loadModule("src/public-api.ts", { ToolPkg: registry });
  api.registerDomainApis();
  const provider = definitions.find(
    /** Selects the exact full-record catalog method registered by the actual plugin. */
    definition => definition.name === "character.list",
  );
  assert.notEqual(provider, undefined);
  await assert.rejects(provider.function({ payload: {} }),
    /** Requires a real dependency failure and never treats it as successful application loading. */
    error => typeof error.message === "string" && error.message.length > 0,
  );
  const commands = loadModule("src/commands.ts");
  const result = await commands.onCharacterCommand(commandEvent("character", ["list"]));
  assert.equal(result.json.ok, false);
  assert.equal(result.json.error.code, "domain_operation_failed");
  assert.equal(result.stderr.trim(), result.json.error.message);
  assert.ok(result.json.error.message.length > 0);
  assert.equal(Object.hasOwn(result.json, "items"), false);
  assert.equal(Object.hasOwn(result.json, "cards"), false);
});
