import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { compileComposeModule } from "../../../../../plugins/tools/compile_compose_module.mjs";
import { composeContextScript, wrapComposeScript } from "../../../../tools/compose_scripts.mjs";
import { composeStreamFixture } from "../../../../../tools/tests/support/compose_stream_fixture.mjs";
import { copy, flush, harness, modules, part } from "./runtime.mjs";

/** Supplies native chat ownership and DataStore preferences without any database API. */
function chatHost() {
  const records = new Map(), parents = new Map(), observers = new Set(), commits = [];
  const values = new Map();
  const preferences = {
    async data() { return values; },
    async edit(change) { change(values); return values; },
  };
  const Chat = {
    /** Stores only metadata and wakes pending native watches. */
    async writeExtension(target, value) {
      assert.equal(target.kind, "chat");
      assert.equal(Object.hasOwn(value, "messages"), false);
      assert.equal(Object.hasOwn(value, "parentChatId"), false);
      if (value.result) assert.equal(value.result.response, null);
      records.set(target.chatId, copy(value));
      commits.push(target.chatId);
      for (const wake of observers) wake();
    },
    /** Projects the host's own chat identity and parent on every update. */
    watchExtensions(query) {
      let stopped = false, dirty = true, wake = null;
      const notify = () => { dirty = true; if (wake) wake(); };
      observers.add(notify);
      return {
        [Symbol.asyncIterator]() { return this; },
        async next() {
          if (!dirty && !stopped) await new Promise(resolve => { wake = resolve; });
          if (stopped) return { done: true };
          dirty = false;
          const entries = [...records].map(([chatId, value]) => ({
            chatId, parentChatId: parents.has(chatId) ? parents.get(chatId) : "parent", value:copy(value),
          }));
          return { done:false, value:entries.filter(item => !query.parentChatId || item.parentChatId === query.parentChatId) };
        },
        async return() { stopped = true; observers.delete(notify); notify(); return { done:true }; },
      };
    },
  };
  return { tools: { Chat, Storage: { dataStore: { async open() { return preferences; } } } }, commits, parents, observers };
}

/** The host controls reparenting and promotion without a second plugin-owned index. */
test("native metadata watches follow parent ownership and release pending pulls", async () => {
  const h = harness(); const one = await h.spawn(); const two = await h.spawn();
  const storage = chatHost();
  const { Repository, watchParent, watchAgent } = modules({ Tools:storage.tools }).load("./storage");
  const repository = new Repository();
  assert.deepEqual(copy(await repository.load()), []);
  await Promise.all([...h.repository.records.values()].map(agent => repository.save(agent)));
  const controller = new AbortController();
  const stream = watchParent("parent", controller.signal);
  assert.deepEqual(copy((await stream.next()).value.agents.map(agent => agent.id)), [one.id, two.id]);
  storage.parents.set(one.id, null);
  await repository.save(h.repository.records.get(one.id));
  assert.deepEqual(copy((await stream.next()).value.agents.map(agent => agent.id)), [two.id]);
  await assert.rejects(watchAgent("other", two.id, controller.signal).next(), /identity mismatch/);
  const pending = stream.next();
  controller.abort();
  assert.equal((await pending).done, true);
  assert.equal(storage.observers.size, 0);
});

/** A new repository instance reads the same validated space setting. */
test("concurrency settings survive repository recreation", async () => {
  const storage = chatHost();
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents" },
    Tools: storage.tools,
  });
  const { Repository } = runtime.load("./storage");
  const first = new Repository();
  assert.equal(await first.loadLimit(), 8);
  await first.saveLimit(3);
  assert.equal(await new Repository().loadLimit(), 3);
  await first.saveSettings({defaultWaitMs: 10000, allowNested: false, expandPanel: true});
  assert.deepEqual(copy(await new Repository().loadSettings()), {defaultWaitMs: 10000, allowNested: false, expandPanel: true});
  await assert.rejects(first.saveLimit(0), /integer/);
  assert.equal(await first.loadLimit(), 3);
});

/** Loads the real tool exports and their actual IPC client while recording authenticated execution context. */
test("tool entry captures host origin before IPC and uses the current participant", async () => {
  const requests = [];
  let chatId = "actual-parent";
  const runtime = modules({
    getChatId: () => chatId,
    getCallerParticipantId: () => "actual-participant",
    ToolPkg: { ipc: { async call(channel, payload, options) { requests.push(copy({ channel, payload, options })); return channel === "subagents.capacity" ? {defaultWaitMs: 15000} : payload; } } },
  });
  const tools = runtime.load("./tools");
  const result = tools.spawn_agent({ name: "Inspect", task: "source task", parentChatId: "spoofed" });
  chatId = "changed-parent";
  await result;
  assert.deepEqual(requests[0], {
    channel: "subagents.control", options: { targetRuntime: "main" },
    payload: { action: "spawn", parentChatId: "actual-parent", name: "Inspect", task: "source task", participantId: "actual-participant" },
  });
  await tools.wait_agent({ agent_ids: ["child"] });
  assert.equal(requests[2].payload.timeoutMs, 15000);
  await tools.send_input({ agent_id: "child", message: "hello" });
  assert.equal(requests[3].payload.interrupt, false);
  chatId = undefined;
  await assert.rejects(tools.list_agents(), /authenticated chatId/);
  assert.equal(requests.length, 4);
});

/** Exercises real main registration while denying accidental storage reads and model sends. */
test("main evaluation registers IPC and the composer slot without opening a business store", () => {
  const handlers = [];
  const slots = [], routes = [], entries = [], settings = [];
  const runtime = modules({
    ToolPkg: { ipc: { on(channel, handler) { handlers.push({ channel, handler }); } }, registerChatComposerSlot(slot) { slots.push(slot); }, registerUiRoute(route) { routes.push(route); }, registerNavigationEntry(entry) { entries.push(entry); }, registerToolboxUiModule(entry) { settings.push(entry); }, registerApi() {} },
    Tools: new Proxy({}, { get() { throw new Error("registration must not call host tools"); } }),
  });
  const main = runtime.load("./main");
  assert.equal(handlers.length, 2);
  assert.equal(handlers[0].channel, "subagents.control");
  assert.equal(handlers[1].channel, "subagents.capacity");
  assert.equal(main.registerToolPkg(), true);
  assert.equal(slots.length, 1);
  assert.equal(slots[0].slot, "above_input");
  assert.equal(slots[0].keepAlive, true);
  assert.equal(typeof slots[0].screen, "function");
  assert.equal(routes.length, 1);
  assert.equal(routes[0].keepAlive, true);
  assert.equal(typeof routes[0].screen, "function");
  assert.equal(entries.length, 1);
  assert.equal(entries[0].surface, "workspace");
  assert.equal(entries[0].route, routes[0].route);
  assert.equal(settings.length, 1);
  assert.equal(typeof settings[0].screen, "function");
  assert.equal(main.test_connection().passed, true);
});

/** Rejects malformed IPC input before creating any native task or silently changing operation semantics. */
test("service validates discriminated operations and authored parameter types", () => {
  const runtime = modules(); const { decodeRequest } = runtime.load("./service");
  for (const value of [null, [], {}, { action: "list", parentChatId: "" }, { action: "wait", parentChatId: "parent", agentIds: [1], timeoutMs: 1 },
    { action: "send", parentChatId: "parent", agentId: "child", message: "hello", interrupt: "true" },
    { action: "spawn", parentChatId: "parent", name: "n", task: "t" }]) {
    assert.throws(() => decodeRequest(value));
  }
  assert.equal(decodeRequest({ action: "list", parentChatId: "parent" }).parentChatId, "parent");
  assert.equal(decodeRequest({action:"close_if_completed", parentChatId:"parent", agentId:"child"}).action,"close_if_completed");
  assert.throws(() => decodeRequest({action:"close_if_completed", parentChatId:"parent", agentId:""}));
});

/** Proves that corrupt native or persisted outcomes cannot become apparently successful agent state. */
test("durable record validation rejects unsupported schemas and unknown outcomes", async () => {
  const h = harness(); const agent = await h.spawn();
  const { parseAgent } = h.load("./model"); const saved = h.repository.records.get(agent.id);
  assert.throws(() => parseAgent({ ...saved, schemaVersion: 9 }), /schema version/);
  assert.throws(() => parseAgent({ ...saved, result: { response: null, outcome: { type: "made-up" } } }), /outcome/);
  assert.throws(() => parseAgent({ ...saved, result: { response: null, outcome: { type: "committed", status: "pretend" } } }), /status/);
});

/** Renders the real Compose screen with retained keyed state and effect cleanup. */
function composition(screen, initialState = {}) {
  const state = new Map(Object.entries(initialState));
  const refs = new Map();
  const effects = new Map();
  const pending = [];
  const errors = [], navigations = [];
  const UI = new Proxy({}, {
    /** Retains concrete DSL props and child trees so tests invoke actual authored UI actions. */
    get(_target, type) { return (props = {}, children = []) => ({ type, props, children: Array.isArray(children) ? children : [children] }); },
  });
  const ctx = {
    async navigate(route, args) { navigations.push(copy({ route, args })); },
    UI, MaterialTheme: { colorScheme: { surfaceVariant: "surface", error: "error" } },
    /** Retains the initial host-injected chat identity and the screen's own keyed state. */
    useState(key, initial) { if (!state.has(key)) state.set(key, initial); return [state.get(key), value => state.set(key, value)]; },
    /** Preserves the mutable selected-agent identity across rerenders. */
    useRef(key, initial) { if (!refs.has(key)) refs.set(key, { current: initial }); return refs.get(key); },
    /** Starts effect work only after the current render and releases its previous dependency set. */
    useEffect(key, setup, dependencies) {
      const current = effects.get(key);
      if (current !== undefined && current.dependencies.length === dependencies.length && dependencies.every((value, index) => value === current.dependencies[index])) return;
      if (current !== undefined) current.cleanup();
      pending.push(() => effects.set(key, { dependencies, cleanup: setup() }));
    },
    /** Records failures that the actual screen forwards to host diagnostics. */
    reportError(error) { errors.push(error); },
  };
  /** Renders one actual production screen pass and commits its effects. */
  function render() { const tree = screen(ctx); for (const effect of pending.splice(0)) effect(); return tree; }
  /** Locates one exact DSL key without string guessing against rendered contents. */
  function find(tree, key) {
    if (tree.props.key === key) return tree;
    for (const child of tree.children) { const value = find(child, key); if (value !== null) return value; }
    return null;
  }
  /** Disposes every mounted effect just as closing a composer contribution does. */
  function dispose() { for (const effect of effects.values()) effect.cleanup(); }
  return { state, errors, navigations, render, find, dispose };
}

/** Settings controls call the actual owner and reflect the committed result on one screen. */
test("settings page commits behavior controls through the owner", async () => {
  const h = harness();
  const runtime = modules({ToolPkg: {ipc: {async call(_channel, request) {
    if (request.action === "get") return h.manager.capacity();
    if (request.action === "get_settings") return h.manager.getSettings();
    if (request.action === "set_settings") return h.manager.setSettings(request.settings);
    if (request.action === "set") return h.manager.setLimit(request.limit);
    throw new Error("unexpected request");
  }}}});
  const ui = composition(runtime.load("./ui/settings.ui").default);
  ui.render(); await flush();
  const tree = ui.render();
  /** Collects rendered controls without depending on visual positioning. */
  function nodes(node, type) { return [...(node.type === type ? [node] : []), ...node.children.flatMap(child => nodes(child, type))]; }
  const switches = nodes(tree, "Switch");
  assert.equal(switches.length, 2);
  switches[0].props.onCheckedChange(false); await flush();
  assert.equal((await h.manager.getSettings()).allowNested, false);
  assert.equal(ui.errors.length, 0);
  ui.dispose();
});

/** Any non-Chinese host locale renders the English subagent UI text instead of Chinese. */
test("non-Chinese locales render English subagent settings text instead of Chinese", async () => {
  const h = harness();
  const runtime = modules({ getLang: () => "en", ToolPkg: { ipc: { async call(_channel, request) {
    if (request.action === "get") return h.manager.capacity();
    if (request.action === "get_settings") return h.manager.getSettings();
    if (request.action === "set_settings") return h.manager.setSettings(request.settings);
    if (request.action === "set") return h.manager.setLimit(request.limit);
    throw new Error("unexpected request");
  }}}});
  const ui = composition(runtime.load("./ui/settings.ui").default);
  ui.render(); await flush();
  const tree = ui.render();
  /** Flattens every authored string prop so locale assertions read actual rendered text. */
  function strings(node) { return [...Object.values(node.props).filter(value => typeof value === "string"), ...node.children.flatMap(strings)]; }
  const rendered = strings(tree).join("\n");
  assert.match(rendered, /Concurrency/);
  assert.match(rendered, /Concurrent subagents/);
  assert.match(rendered, /Refresh run status/);
  assert.doesNotMatch(rendered, /并发执行/);
  assert.doesNotMatch(rendered, /同时运行的子代理/);
  assert.equal(ui.errors.length, 0);
  ui.dispose();
});

/** Exercises real task identities and workspace navigation without a manual creation or modal path. */
test("composer opens stable per-agent workspace identities without dialogs or creation controls", async () => {
  const h = harness(); const child = await h.spawn(); const other = await h.spawn({ name: "Other child" });
  const storage = chatHost();
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents", ipc: { async call(channel, request) { return channel === "subagents.capacity" ? h.manager.getSettings() : h.manager.request(request); } } },
    Tools: storage.tools,
  });
  const { Repository } = runtime.load("./storage"); const repository = new Repository(); await repository.load();
  for (const record of h.repository.records.values()) await repository.save(record);
  const ui = composition(runtime.load("./ui/panel.ui").default, { chatId: "parent" });
  ui.render(); await flush();
  let tree = ui.render();
  assert.equal(ui.find(tree, "agent-" + child.id), null, "the initial header stays compact");
  assert.equal(ui.find(tree, "subagents.create"), null);
  ui.find(tree, "subagents.expand").props.onClick(); tree = ui.render();
  const open = ui.find(tree, "agent-" + child.id).props.onClick;
  await Promise.all([open(), open(), open()]);
  assert.equal(ui.navigations.length, 3);
  assert.deepEqual(ui.navigations[0], {
    route: "toolpkg:com.operit.subagents:ui:conversation",
    args: { parentChatId: "parent", agentId: child.id, workspaceTabId: JSON.stringify(["parent", child.id]), workspaceTabTitle: child.name },
  });
  assert.deepEqual(ui.navigations[0], ui.navigations[1]);
  await ui.find(tree, "agent-" + other.id).props.onClick();
  assert.notEqual(ui.navigations[0].args.workspaceTabId, ui.navigations[3].args.workspaceTabId);
  tree = ui.render();
  assert.equal(ui.find(tree, "subagents.detail-dialog"), null);
  assert.equal(ui.find(tree, "subagents.create-dialog"), null);
  assert.equal(ui.find(tree, "subagents.execution"), null);
  ui.dispose(); await flush();
  assert.equal(h.chat.cancellations.length, 0);
  assert.equal(storage.observers.size, 0);
  assert.equal(ui.errors.length, 0);
});

/** Keeps the selected transcript and manager controls bound to navigation input after the main chat changes. */
test("workspace embeds the native child chat and disposes observers without cancelling agents", async () => {
  const h = harness(); const child = await h.spawn();
  const storage = chatHost(), requests = [];
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents", ipc: { async call(_channel, request) {
      requests.push(copy(request));
      if (request.action === "send") return copy(h.repository.records.get(child.id));
      return h.manager.request(request);
    } } },
    Tools: storage.tools,
  });
  const { Repository } = runtime.load("./storage"); const repository = new Repository(); await repository.load();
  await repository.save(h.repository.records.get(child.id));
  const ui = composition(runtime.load("./ui/conversation.ui").default, {
    chatId: "different-main-chat", input: { parentChatId: "parent", agentId: child.id },
  });
  ui.render(); await flush();
  let tree = ui.render();
  assert.ok(ui.find(tree, "subagents.conversation"));
  assert.equal(ui.find(tree, "subagents.detail-dialog"), null);
  const execution = ui.find(tree, "subagents.execution");
  assert.equal(execution.type, "AiChat");
  assert.equal(execution.props.chatId, child.chatId);
  assert.equal(execution.props.showInput, false);
  ui.state.set("subagents.message", "Follow up");
  tree = ui.render();
  assert.equal(ui.find(tree, "subagents.send"), null);
  assert.equal(ui.find(tree, "subagents.interrupt").props.enabled, true);
  assert.equal(ui.find(tree, "subagents.wait").props.enabled, true);
  await ui.find(tree, "subagents.interrupt").props.onClick();
  assert.deepEqual(requests.at(-1), { action: "send", parentChatId: "parent", agentId: child.id, message: "Follow up", interrupt: true });
  const completed = copy(h.repository.records.get(child.id)); completed.status = "completed";
  await repository.save(completed); await flush();
  ui.state.set("subagents.message", "Next turn"); tree = ui.render();
  assert.equal(ui.find(tree, "subagents.execution").props.chatId, child.chatId);
  assert.equal(ui.find(tree, "subagents.send").props.enabled, true);
  assert.equal(ui.find(tree, "subagents.interrupt"), null);
  await ui.find(tree, "subagents.send").props.onClick();
  assert.deepEqual(requests.at(-1), { action: "send", parentChatId: "parent", agentId: child.id, message: "Next turn", interrupt: false });
  const closed = { ...completed, status: "closed" };
  await repository.save(closed); await flush();
  ui.state.set("subagents.message", "Cannot send"); tree = ui.render();
  assert.equal(ui.find(tree, "subagents.send").props.enabled, false);
  assert.equal(ui.find(tree, "subagents.interrupt"), null);
  const writesBeforeDispose = storage.commits.length;
  ui.dispose(); await flush();
  assert.equal(h.chat.cancellations.length, 0);
  assert.equal(storage.commits.length, writesBeforeDispose);
  assert.equal(storage.observers.size, 0);
  assert.equal(ui.errors.length, 0);
});

/** Exercises the real service adapter to distinguish native parent identity from configuration inheritance. */
test("service creates a native child with an independent transcript", async () => {
  const storage = chatHost(), creations = [];
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents" },
    Tools: { ...storage.tools, Chat: { ...storage.tools.Chat,
      /** Records the exact SDK creation options used by the production service. */
      async createNew(options) { creations.push(copy(options)); return { chatId: "native-child" }; },
      /** Completes the original send without subscribing to intermediate content. */
      async sendMessage() { return { chatId: "native-child", outcome: { type: "not_persisted", status: "completed" } }; },
    } },
  });
  const result = await runtime.load("./service").receive({ action: "spawn", parentChatId: "parent",
    name: "worker", task: "independent task", participantId: null });
  await flush();
  assert.deepEqual(creations, [{ setAsCurrentChat: false, sourceChatId: "parent", parentChatId: "parent" }]);
  assert.equal(result.chatId, "native-child");
});

/** Reopens a completed native task using only its exact revision and a compact extension. */
test("long native turns commit only task transitions and restore from the original revision", async () => {
  const host = chatHost();
  const final = Promise.withResolvers();
  let sends = 0;
  const reads = [];
  const output = "visible".repeat(20000);
  const tools = {
    ...host.tools,
    Chat: {
      ...host.tools.Chat,
      async createNew() { return {chatId:"native"}; },
      async sendMessage() { sends++; return final.promise; },
      async getMessageRevision(chatId, locator) {
        reads.push([chatId, copy(locator)]);
        return {chatId, messages:[{timestamp:21,variantIndex:3,content:output,
          parts:Array.from({length:1413}, (_, i) => part(String(i), "markdown", "x".repeat(420)))}]};
      },
    },
  };
  const open = () => modules({Tools:tools,ToolPkg:{getSpaceDataDir:()=>"/space"}}).load("./service");
  const service = open();
  const parentChatId = "parent";
  await service.receive({action:"spawn",parentChatId,name:"test",task:"long",participantId:null});
  assert.equal(host.commits.length, 1);
  final.resolve({chatId:"native",aiResponse:output,outcome:{type:"committed",status:"completed",
    assistant:{messageTimestamp:21,variantIndex:3}}});
  const wait = {action:"wait",parentChatId,agentIds:["native"],timeoutMs:1000};
  assert.equal((await service.receive(wait)).agents[0].result.response, output);
  assert.equal(host.commits.length, 2);
  const subscription = tools.Chat.watchExtensions({parentChatId});
  const [entry] = (await subscription.next()).value;
  await subscription.return();
  assert.ok(JSON.stringify(entry.value).length < 1024);
  assert.equal((await open().receive(wait)).agents[0].result.response, output);
  assert.equal(sends, 1);
  assert.deepEqual(reads, Array(2).fill(["native",{messageTimestamp:21,variantIndex:3}]));
});

/** Verifies collapse remains interactive during a wait and storage updates never force it open. */
test("running agents can be collapsed while waiting without cancelling their execution", async () => {
  const h = harness(); const child = await h.spawn();
  const storage = chatHost();
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents", ipc: { async call(channel, request) { return channel === "subagents.capacity" ? h.manager.getSettings() : h.manager.request(request); } } },
    Tools: storage.tools,
  });
  const { Repository } = runtime.load("./storage"); const repository = new Repository(); await repository.load();
  await repository.save(h.repository.records.get(child.id));
  const ui = composition(runtime.load("./ui/panel.ui").default, { chatId: "parent" });
  ui.render(); await flush();
  let tree = ui.render();
  ui.find(tree, "subagents.expand").props.onClick(); tree = ui.render();
  assert.ok(ui.find(tree, "agent-" + child.id));
  ui.state.set("subagents.waiting", true); ui.state.set("subagents.busy", true);
  tree = ui.render();
  const toggle = ui.find(tree, "subagents.expand");
  assert.notEqual(toggle.props.enabled, false);
  toggle.props.onClick(); tree = ui.render();
  assert.equal(ui.find(tree, "agent-" + child.id), null);
  const writes = storage.commits.length;
  const update = copy(h.repository.records.get(child.id)); update.status = "running";
  await repository.save(update); await flush(); tree = ui.render();
  assert.equal(ui.find(tree, "agent-" + child.id), null);
  ui.find(tree, "subagents.header").props.onClick(); tree = ui.render();
  assert.ok(ui.find(tree, "agent-" + child.id));
  assert.equal(storage.commits.length, writes + 1);
  assert.equal(h.chat.cancellations.length, 0);
  ui.dispose(); await flush();
});

/** Verifies visibility and live updates using the production Compose compiler and retained SDK. */
test("real Compose hides idle history and updates across active and terminal states", async () => {
  const h = harness();
  const storage = chatHost();
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents", ipc: { async call(channel, request) { return channel === "subagents.capacity" ? h.manager.getSettings() : h.manager.request(request); } } },
    Tools: storage.tools,
  },
  /** Applies the same artifact transformation the host uses for the authored screen. */
  (source, file) => file.endsWith("panel.ui.ts") ? compileComposeModule(source, file) : source);
  const { Repository } = runtime.load("./storage");
  const repository = new Repository(); await repository.load();
  const Screen = runtime.load("./ui/panel.ui").default;
  runtime.sandbox.module = { exports: { default: Screen } };
  runtime.sandbox.exports = runtime.sandbox.module.exports;
  vm.runInContext(composeContextScript(), runtime.sandbox);
  vm.runInContext(wrapComposeScript(), runtime.sandbox);
  const fixture = composeStreamFixture(runtime.sandbox);
  fixture.adapt();
  const render = runtime.sandbox.__operit_render_compose_dsl;
  await render({ executionContextKey: "subagents-parent", state: { chatId: "parent" } });
  await flush();
  assert.equal(fixture.root.children.length, 0);
  const child = await h.spawn();
  await repository.save(h.repository.records.get(child.id)); await flush();
  assert.ok([...fixture.nodes.values()].some(node => node.props.key === "subagents.surface"), "a committed agent must reveal the compact header");
  assert.ok(![...fixture.nodes.values()].some(node => node.props.key === "agent-" + child.id), "task rows start collapsed");
  const history = [...fixture.nodes.values()].find(node => node.props.key === "subagents.history");
  await runtime.sandbox.__operit_dispatch_compose_dsl_action({ actionId: history.props.onClick.__actionId });
  await flush();
  const row = [...fixture.nodes.values()].find(node => node.props.key === "agent-" + child.id);
  assert.ok(row, "history reveals the task list inside the queue surface");
  await runtime.sandbox.__operit_dispatch_compose_dsl_action({ actionId: row.props.onClick.__actionId });
  await flush();
  assert.ok(![...fixture.nodes.values()].some(node => node.nodeType === "Dialog" || node.nodeType === "AiChat"));
  const completed = copy(h.repository.records.get(child.id));
  completed.status = "completed";
  await repository.save(completed); await flush();
  assert.equal(fixture.root.children.length, 0, "completion removes the composer while workspace owns the transcript");
  assert.equal(fixture.root.props.paddingHorizontal, 0);
  for (const status of ["starting", "running", "closing", "completed", "cancelled", "failed", "closed", "interrupted"]) {
    const record = copy(completed);
    record.status = status;
    await repository.save(record); await flush();
    const active = ["starting", "running", "closing"].includes(status);
    assert.equal([...fixture.nodes.values()].some(node => node.props.key === "agent-" + child.id), active, status);
    if (!active) {
      assert.equal(fixture.root.children.length, 0, status + " must take zero composer height");
      assert.equal(fixture.root.props.paddingHorizontal, 0);
      assert.equal(fixture.root.props.paddingBottom, 0);
    }
  }
  assert.equal(fixture.errors.length, 0);
  await render({ executionContextKey: "subagents-other", state: { chatId: "other" } });
  await flush();
  assert.equal(fixture.root.children.length, 0);
  assert.equal(storage.observers.size, 1, "only the new parent watch stays attached");
  await repository.save(completed); await flush();
  assert.equal(fixture.root.children.length, 0, "the previous chat must not leak into the new composer");
  const other = await h.spawn({}, "other");
  storage.parents.set(other.id, "other");
  await repository.save(h.repository.records.get(other.id)); await flush();
  assert.ok([...fixture.nodes.values()].some(node => node.props.key === "subagents.surface"));
  assert.ok(![...fixture.nodes.values()].some(node => node.props.key === "agent-" + other.id), "the new chat starts with a compact header");
  assert.ok(![...fixture.nodes.values()].some(node => node.props.key === "agent-" + child.id));
  runtime.sandbox.OperitComposeReactive.dispose(runtime.sandbox.__operit_compose_bundle.ctx);
  await flush();
  assert.equal(storage.observers.size, 0);
  assert.equal(h.chat.cancellations.length, 0);
});

/** Reports initial observation failures to host diagnostics without exposing an idle composer. */
test("composer reports a failed initial read and disposes without opening a storage observer", async () => {
  const storage = chatHost();
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents", ipc: { async call(channel) { if (channel === "subagents.capacity") return {expandPanel:false}; throw new Error("initial read failed"); } } },
    Tools: storage.tools,
  });
  const ui = composition(runtime.load("./ui/panel.ui").default, { chatId: "parent" });
  assert.equal(ui.render().children.length, 0);
  await flush();
  assert.equal(ui.render().children.length, 0);
  assert.equal(ui.errors.length, 1);
  assert.equal(String(ui.errors[0]), "Error: initial read failed");
  assert.equal(storage.observers.size, 0);
  ui.dispose();
});

/** Compiles the workspace screen through the actual Compose pipeline and retains its selected native transcript. */
test("real Compose workspace preserves the child transcript after parent switching and completion", async () => {
  const h = harness(); const child = await h.spawn();
  const storage = chatHost();
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents", ipc: { async call(_channel, request) { return h.manager.request(request); } } },
    Tools: storage.tools,
  }, (source, file) => file.endsWith("conversation.ui.ts") ? compileComposeModule(source, file) : source);
  const repository = new (runtime.load("./storage").Repository)(); await repository.load();
  await repository.save(h.repository.records.get(child.id));
  runtime.sandbox.module = { exports: { default: runtime.load("./ui/conversation.ui").default } };
  runtime.sandbox.exports = runtime.sandbox.module.exports;
  vm.runInContext(composeContextScript(), runtime.sandbox);
  vm.runInContext(wrapComposeScript(), runtime.sandbox);
  const fixture = composeStreamFixture(runtime.sandbox); fixture.adapt();
  const input = { parentChatId: "parent", agentId: child.id };
  await runtime.sandbox.__operit_render_compose_dsl({ executionContextKey: "agent-workspace", state: { chatId: "parent", input } });
  await flush();
  assert.ok([...fixture.nodes.values()].some(node => node.nodeType === "AiChat" && node.props.chatId === child.chatId));
  assert.ok(![...fixture.nodes.values()].some(node => node.nodeType === "Dialog"));
  await runtime.sandbox.__operit_render_compose_dsl({ executionContextKey: "agent-workspace", state: { chatId: "another-parent", input } });
  const completed = copy(h.repository.records.get(child.id)); completed.status = "completed";
  await repository.save(completed); await flush();
  assert.ok([...fixture.nodes.values()].some(node => node.nodeType === "AiChat" && node.props.chatId === child.chatId));
  assert.ok([...fixture.nodes.values()].some(node => node.nodeType === "Text" && node.props.text === "已完成 · 第 1 轮"));
  runtime.sandbox.OperitComposeReactive.dispose(runtime.sandbox.__operit_compose_bundle.ctx);
  await flush();
  assert.equal(storage.observers.size, 0);
  assert.equal(h.chat.cancellations.length, 0);
  assert.equal(fixture.errors.length, 0);
});
/** An explicit model choice is carried into native creation and its selection marker. */
test("service creates a model-constrained child with an explicit binding", async () => {
  const storage = chatHost(), creations = [];
  const runtime = modules({
    ToolPkg: { getSpaceDataDir: () => "/space/subagents" },
    Tools: { ...storage.tools, Chat: { ...storage.tools.Chat,
      async createNew(options) { creations.push(copy(options)); return { chatId: "native-child" }; },
      async sendMessage() { return { chatId: "native-child", outcome: { type: "not_persisted", status: "completed" } }; },
    } },
  });
  await runtime.load("./service").receive({ action: "spawn", parentChatId: "parent", name: "worker", task: "independent task", participantId: null, providerId: "provider-a", modelId: "model-b" });
  await flush();
  assert.deepEqual(creations, [{
    setAsCurrentChat: false, sourceChatId: "parent", parentChatId: "parent",
    modelBinding: { providerId: "provider-a", modelId: "model-b" },
    input: { "com.operit.character_cards": { version: 1, selection: "model:chat" } },
  }]);
});
/** Half-specified bindings never silently fall back to the inherited model. */
test("service rejects a half-specified model binding", () => {
  const runtime = modules(); const { decodeRequest } = runtime.load("./service");
  assert.throws(() => decodeRequest({ action: "spawn", parentChatId: "parent", name: "n", task: "t", participantId: null, providerId: "provider-a" }), /together/);
  assert.deepEqual(copy(decodeRequest({ action: "spawn", parentChatId: "parent", name: "n", task: "t", participantId: null, providerId: "provider-a", modelId: "model-b" })), { action: "spawn", parentChatId: "parent", task: "t", name: "n", participantId: null, providerId: "provider-a", modelId: "model-b" });
});
/** The tool forwards the explicit model pair after authenticated origin capture. */
test("spawn_agent forwards an explicit model identity", async () => {
  const requests = [];
  const runtime = modules({
    getChatId: () => "parent",
    getCallerParticipantId: () => undefined,
    ToolPkg: { ipc: { async call(channel, payload) { requests.push(copy(payload)); return payload; } } },
  });
  const tools = runtime.load("./tools");
  await tools.spawn_agent({ name: "Inspect", task: "task", provider_id: "provider-a", model_id: "model-b" });
  assert.deepEqual(requests[0], { action: "spawn", parentChatId: "parent", name: "Inspect", task: "task", participantId: null, providerId: "provider-a", modelId: "model-b" });
  await assert.rejects(tools.spawn_agent({ name: "Inspect", task: "task", provider_id: "provider-a" }), /together/);
});
