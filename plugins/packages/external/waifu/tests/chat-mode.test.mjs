import assert from "node:assert/strict";
import test from "node:test";
import { load, plain, clock, settle } from "./harness.mjs";

/** Boots the actual plugin once with isolated SDK ports and real cross-module handlers. */
function runtime(options = {}) {
  const time = clock(), configs = new Map(), handlers = {}, apis = {}, channels = new Map(), records = [], requests = [], toasts = [];
  const bindings = { alice: "card:alice", bob: "card:bob", ...options.bindings };
  const ToolPkg = {
    getLocalDataDir: () => "/device/waifu",
    ipc: { on(name, handler) { channels.set(name, handler); }, async call(name, payload) { return channels.get(name)(payload); } },
    async callDependency(owner, method, input) {
      assert.equal(owner, "com.operit.character_cards");
      switch (method) {
        case "activePrompt.get": return { CharacterCard: { id: "alice" } };
        case "character.get": return { id: input.id, name: "Alice" };
        case "character.list": return [{ id: "bob", name: "Bob" }, { id: "alice", name: "Alice", avatarUri: "/alice.png" }];
        case "group.list": return [{ id: "bob", name: "Team" }];
        case "chat.configuration.binding.find": {
          if (options.bindingError) throw options.bindingError;
          const selection = bindings[input.chatId];
          return selection === undefined ? null : { chatId: input.chatId, selection };
        }
        default: throw new Error(`Unexpected dependency: ${method}`);
      }
    },
    async readResource(key) { return `/host/resources/${key}.jpg`; },
    registerApi({ name, function: handler }) { apis[name] = handler; },
    registerInputMenuTogglePlugin({ function: handler }) { handlers.menu = handler; },
    registerChatResponseHook({ function: handler }) { handlers.response = handler; },
    registerChatInputHook({ function: handler }) { handlers.input = handler; },
    registerChatLifecycleHook({ function: handler }) { handlers.lifecycle = handler; },
    registerSystemPromptComposeHook({ function: handler }) { handlers.prompt = handler; },
    registerToolboxUiModule({ screen }) { handlers.screen = screen; },
  };
  const Tools = { Storage: { dataStore: { async open() {
    return {
      async data() { return configs; },
      async edit(change) { change(configs); },
    };
  } } }, Chat: {
    ...options.chat,
    /** Cancels only the explicit controlled native send used by truncation tests. */
    async cancel(chatId) {
      if (options.cancel === undefined) throw new Error("Unprovided native cancellation");
      return options.cancel(chatId);
    },
    /** Persists every record separately and resolves continuations against the latest row in that chat. */
    async sendMessage(request) {
      if (request.kind === "submit") {
        const decision = await handlers.input(input(request.input.text, { chatId: request.chatId, source: "Sequence" }));
        assert.equal(decision, undefined, "A native send must not re-enter the merge queue");
        if (request.turn.kind === "record_only") {
          if (options.record) return options.record(request);
          records.push(plain(request));
          return { outcome: { type: "committed", status: "completed", userMessageTimestamp: 100 + records.length } };
        }
      } else {
        const index = records.findLastIndex(record => record.chatId === request.chatId);
        assert.ok(index >= 0);
        assert.equal(request.userMessageTimestamp, 101 + index);
      }
      requests.push(plain(request));
      if (options.send) return options.send(request, requests.length);
      return { outcome: { type: "committed", status: "completed" } };
    },
  }, System: { async toast(message) { toasts.push(message); } } };
  const PluginConfig = { async use(name, defaults) { if (!configs.has(name)) configs.set(name, defaults); return configs.get(name); }, async flush() {} };
  load("main", { ToolPkg, Tools, PluginConfig, getLang: () => options.lang ?? "zh-CN", ...time }).registerToolPkg();
  return { handlers, apis, time, configs, records, requests, toasts, bindings, ToolPkg,
    admin: request => channels.get("waifu.settings")(request),
    async enable(changes = {}) {
      const context = await channels.get("waifu.settings")({ action: "mode.get" });
      const mode = { ...context.mode, ...changes, enabled: true };
      await channels.get("waifu.settings")({ action: "mode.set", selection: context.target.selection, mode });
      return mode;
    },
  };
}

/** Constructs the exact complete semantic markdown part consumed by production response hooks. */
function part(content, kind = "markdown") { return { partId: kind, sequence: 0, kind, content, toolCallId: null, toolName: null, attributes: {} }; }

/** Creates one native response lifecycle event with a stable revision identity. */
function response(event, content = "", chatId = "alice", parts = [part(content)]) {
  return { event, eventName: event, eventPayload: { chatId, messageTimestamp: 10, variantIndex: 0, parts } };
}

/** Preserves the complete native input context when checking merge behavior. */
function input(text, changes = {}) {
  return { event: "submit_requested", eventPayload: { chatId: "alice", runtime: "main", notifyReply: true, source: "Classic", text,
    attachments: [], attachmentCount: 0, hasAttachments: false, replyToMessageTimestamp: null, ...changes } };
}

test("ordinary Waifu starts disabled and its switch is bound to the actual character", async () => {
  const r = runtime();
  assert.equal(await r.handlers.response(response("started")), false);
  const context = await r.admin({ action: "mode.get" });
  assert.equal(context.target.name, "Alice"); assert.equal(context.mode.enabled, false);
  assert.equal(context.mode.mergeDelayMs, 5000); assert.equal(context.mode.settings.charDelayMs, 250);
  assert.match(context.mode.settings.customPrompt, /你必须遵守/); assert.match(context.mode.settings.selfiePrompt, /kipfel vrchat/);
  await r.handlers.menu({ eventPayload: { action: "toggle", chatId: "alice", toggleId: "waifu.mode" } });
  assert.equal(await r.handlers.response(response("started")), true);
  assert.equal(await r.handlers.response(response("started", "", "bob")), false);
  const menu = await r.handlers.menu({ eventPayload: { action: "create", chatId: "alice" } });
  assert.equal(menu.toggles[0].title, "Waifu 模式");
  assert.equal(menu.toggles[0].isChecked, true);
});

test("enabling character cards after chat creation leaves unbound conversations untouched", async () => {
  const r = runtime(); await r.enable({ mergeSend: true });
  const chatId = "created-without-character-plugin";
  const attachments = [{ path: "/host/image.jpg", name: "image.jpg", type: "image/jpeg" }];
  const event = input("这是什么", { chatId, attachments, attachmentCount: 1, hasAttachments: true });
  assert.equal(await r.handlers.input(event), undefined);
  assert.deepEqual(event.eventPayload.attachments, attachments);
  assert.equal(await r.handlers.input(input("普通文字", { chatId })), undefined);
  assert.equal(await r.handlers.input(input("引用回复", { chatId, replyToMessageTimestamp: 42 })), undefined);
  assert.equal(await r.handlers.menu({ eventPayload: { action: "create", chatId } }), undefined);
  assert.equal(await r.handlers.menu({ eventPayload: { action: "toggle", chatId, toggleId: "waifu.mode" } }), undefined);
  assert.deepEqual(plain(await r.apis["mode.status"]({ payload: { chatId } })), { enabled: false });
  assert.equal(await r.handlers.prompt({ event: "after_compose_system_prompt", eventPayload: { chatId, systemPrompt: "Original prompt" } }), undefined);
  assert.equal(await r.handlers.response(response("started", "", chatId)), false);
  r.time.advance(15000); await settle();
  assert.deepEqual(r.requests, []);
  assert.deepEqual(Object.keys(r.configs.get("mode").bindings), ["card:alice"]);

  // An explicit later binding activates the selected role's existing settings.
  r.bindings[chatId] = "card:alice";
  assert.deepEqual(plain(await r.apis["mode.status"]({ payload: { chatId } })), { enabled: true });
  assert.equal(await r.handlers.response(response("started", "", chatId)), true);
});

test("an explicitly bound model chat keeps its own Waifu settings separate from unbound chats", async () => {
  const r = runtime({ bindings: { model: "model:chat" } });
  await r.handlers.menu({ eventPayload: { action: "toggle", chatId: "model", toggleId: "waifu.mode" } });
  assert.deepEqual(plain(await r.apis["mode.status"]({ payload: { chatId: "model" } })), { enabled: true });
  assert.deepEqual(plain(await r.apis["mode.status"]({ payload: { chatId: "unbound" } })), { enabled: false });
  assert.deepEqual(plain(await r.apis["mode.status"]({ payload: { chatId: "alice" } })), { enabled: false });
  assert.deepEqual(Object.keys(r.configs.get("mode").bindings), ["model:chat"]);
});

test("binding storage errors still stop hooks instead of being treated as an unbound chat", async () => {
  const r = runtime({ bindingError: new Error("Character storage read failed") });
  await assert.rejects(r.handlers.input(input("hello")), /Character storage read failed/);
  await assert.rejects(r.handlers.menu({ eventPayload: { action: "create", chatId: "alice" } }), /Character storage read failed/);
  await assert.rejects(r.handlers.prompt({ event: "after_compose_system_prompt", eventPayload: { chatId: "alice", systemPrompt: "Original prompt" } }), /Character storage read failed/);
  await assert.rejects(r.handlers.response(response("started")), /Character storage read failed/);
});

test("ordinary chat receives prompt rules, stable sentences and real emotion images without QQBot", async () => {
  const r = runtime(), mode = await r.enable();
  await r.enable({ settings: { ...mode.settings, enableEmoticons: true } });
  const prompt = await r.handlers.prompt({ event: "after_compose_system_prompt", eventPayload: { chatId: "alice", systemPrompt: "Character prompt" } });
  assert.match(prompt.systemPrompt, /^Character prompt/); assert.match(prompt.systemPrompt, /<emotion>/);
  await r.handlers.response(response("started"));
  const delta = await r.handlers.response(response("snapshot", "你好。<emotion>happy</emotion>后面"));
  assert.equal(delta.bubbles.length, 2); assert.equal(delta.bubbles[0].parts[0].content, "你好。"); assert.equal(delta.bubbles[0].delayMs, 0);
  assert.equal(delta.bubbles[1].parts[0].attributes.imageRole, "sticker");
  assert.match(delta.bubbles[1].parts[0].content, /!\[happy\]\(<\/host\/resources\/emoji_happy_/);
  const final = await r.handlers.response(response("finished", "你好。<emotion>happy</emotion>后面也很好。"));
  assert.equal(final.bubbles.length, 1); assert.equal(final.bubbles[0].delayMs, 1500);
  await r.handlers.response(response("closed"));
  await assert.rejects(r.handlers.response(response("snapshot", "hello")), /does not exist/);
});

test("thinking and structured tool output cannot become ordinary Waifu sentences", async () => {
  const r = runtime(); await r.enable(); await r.handlers.response(response("started"));
  const parts = [part("private thinking!", "thinking"), part("secret tool payload!", "tool_result"), part("你好。"), part("done", "status")];
  const delta = await r.handlers.response(response("finished", "", "alice", parts));
  assert.deepEqual(plain(delta.bubbles.map(bubble => bubble.parts[0].content)), ["你好。"]);
});

test("native response bubbles pass arbitrary XML unchanged to the host plugin render pipeline", async () => {
  const r = runtime(), mode = await r.enable();
  await r.enable({ settings: { ...mode.settings, removePunctuation: true, enableEmoticons: true } });
  await r.handlers.response(response("started"));
  const custom = '<custom_widget title="a > b！"><emotion>插件自己的内容</emotion>\n  **保持原样。**\n</custom_widget>';
  const voice = '<voice src="/storage/emulated/0/Download/voice_bar_voices/48f5a039.wav" dur="5.0" text="你好。" hash="48f5a039">';
  const first = await r.handlers.response(response("snapshot", `前文。${custom}${voice}`));
  assert.deepEqual(plain(first.bubbles.map(bubble => bubble.parts[0].content)), ['前文', custom]);
  assert.equal(first.bubbles[1].delayMs, 0);
  const final = await r.handlers.response(response("finished", `前文。${custom}${voice}`));
  assert.deepEqual(plain(final.bubbles.map(bubble => bubble.parts[0].content)), [voice]);
  assert.equal(final.bubbles[0].parts[0].kind, 'markdown');
  assert.equal(final.bubbles[0].delayMs, 0);
  await r.handlers.response(response("closed"));
});

test("dependency consumers keep their own profiles and do not enter the native presentation queue", async () => {
  const r = runtime(); await r.enable();
  const session = await r.apis["session.open"]({ callerPackage: "qqbot", payload: { chatId: "alice", profile: "default" } });
  assert.equal(await r.handlers.response(response("started")), false);
  const chunks = await r.apis["session.feed"]({ callerPackage: "qqbot", payload: { sessionId: session.sessionId, messageTimestamp: 10, snapshot: "外部插件。", final: true } });
  assert.deepEqual(plain(chunks), [{ kind: "text", text: "外部插件。" }]);
  await r.apis["session.close"]({ callerPackage: "qqbot", payload: { sessionId: session.sessionId } });
  assert.equal(await r.handlers.response(response("started")), true);
});

test("native response settings remain stable while the next reply can use edited settings", async () => {
  const r = runtime(), mode = await r.enable();
  await r.handlers.response(response("started"));
  await r.enable({ settings: { ...mode.settings, removePunctuation: true } });
  const delta = await r.handlers.response(response("finished", "保留句号。"));
  assert.equal(delta.bubbles[0].parts[0].content, "保留句号。");
  await r.handlers.response(response("closed")); await r.handlers.response(response("started"));
  const next = await r.handlers.response(response("finished", "移除句号。"));
  assert.equal(next.bubbles[0].parts[0].content, "移除句号");
});

test("three sends immediately persist three bubbles and trigger one reply after the last pause", async () => {
  const r = runtime(); await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  const texts = ["许愿一个美萌的老婆呀！", "可爱捏", "喜欢你呀！！"];
  for (const [index, text] of texts.entries()) {
    if (index > 0) await r.time.advance(400);
    const result = await r.handlers.input(input(text));
    assert.equal(result.action, "Consume"); assert.equal(result.clearInput, true);
    assert.equal(result.metadata.queuedMessages, index + 1);
    assert.deepEqual(r.records[index], { kind: "submit", chatId: "alice", runtime: "main", notifyReply: false,
      input: { text, attachments: [], replyToMessageTimestamp: null }, turn: { kind: "record_only" } });
  }
  await r.time.advance(499); assert.equal(r.requests.length, 0);
  await r.time.advance(1); assert.equal(r.records.length, 3);
  assert.deepEqual(r.requests, [{ kind: "continue", chatId: "alice", runtime: "main", userMessageTimestamp: 103,
    participantId: "alice", notifyReply: true, summaryPolicy: "after_reply" }]);
  assert.equal(r.time.pending(), 0); assert.deepEqual(r.toasts, []);
});

test("model chat continues as its bound participant and group input stays with the character plugin", async () => {
  const r = runtime({ bindings: { model: "model:chat", group: "group:friends" } });
  const mode = await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  for (const selection of ["model:chat", "group:friends"]) await r.admin({ action: "mode.set", selection, mode });
  assert.equal(await r.handlers.input(input("群聊", { chatId: "group" })), undefined);
  await r.handlers.input(input("模型对话", { chatId: "model", runtime: "floating", notifyReply: false }));
  await r.time.advance(500);
  assert.equal(r.records.length, 1);
  assert.deepEqual(r.requests, [{ kind: "continue", chatId: "model", runtime: "floating", userMessageTimestamp: 101,
    participantId: "model:chat", notifyReply: false, summaryPolicy: "after_reply" }]);
});

test("failed user persistence does not consume the draft or start a reply", async () => {
  const r = runtime({ record: async () => ({ outcome: { type: "blocked", message: "blocked" } }) });
  await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  await assert.rejects(r.handlers.input(input("保留草稿")), /blocked/);
  await r.time.advance(500); assert.deepEqual(r.requests, []);
});

test("attachments and reply targets preserve their native submission after accepted text is drained", async () => {
  const r = runtime(); await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  await r.handlers.input(input("先说一句"));
  const attachments = [{ filePath: "/host/photo.png", nodeId: "origin", fileName: "photo.png", mimeType: "image/png", fileSize: 4, content: "inline" }];
  assert.equal((await r.handlers.input(input("看图", { attachments, attachmentCount: 1, hasAttachments: true, replyToMessageTimestamp: 77 }))).action, "Consume");
  await settle();
  assert.equal(r.requests.length, 2); assert.equal(r.records[0].input.text, "先说一句");
  assert.equal(r.requests[0].userMessageTimestamp, 101);
  assert.deepEqual(r.requests[1].input, { text: "看图", attachments, replyToMessageTimestamp: 77 });
  assert.equal(r.time.pending(), 0);
});

/** Builds the exact native lifecycle boundary emitted before rollback and edit/resend. */
function truncate(chatId = "alice") {
  return { eventName: "before_history_truncate", eventPayload: { eventName: "before_history_truncate", chatId, firstDeletedMessageTimestamp: 10 } };
}

test("rollback cancels the pending Waifu reply while keeping other chats intact", async () => {
  const r = runtime({ bindings: { bob: "card:alice" } }); await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  await r.handlers.input(input("旧对话未发送内容"));
  await r.handlers.input(input("另一个对话", { chatId: "bob" }));
  assert.deepEqual(plain(await r.handlers.lifecycle(truncate())), { extension: null });
  await r.handlers.input(input("回退后重新发送"));
  await r.time.advance(500); await settle();
  assert.equal(r.time.pending(), 0);
  assert.deepEqual(r.requests.map(request => request.userMessageTimestamp).sort(), [102, 103]);
  assert.deepEqual(r.toasts, []);
});

test("rollback awaits native cancellation and drops queued Waifu deliveries before accepting a fresh send", async () => {
  let complete, cancelled = false;
  const r = runtime({
    /** Holds only the active pre-rollback native send. */
    send: (_request, index) => index === 1 ? new Promise(resolve => { complete = resolve; }) : Promise.resolve({ outcome: { type: "committed", status: "completed" } }),
    /** Records the actual cancellation boundary without settling the controlled receipt early. */
    async cancel(chatId) { assert.equal(chatId, "alice"); cancelled = true; return { chatId, cancelRequested: true }; },
  });
  await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  await r.handlers.input(input("旧对话正在生成")); await r.time.advance(500);
  await r.handlers.input(input("旧队列里的一条")); await r.time.advance(500);
  let truncated = false;
  const stopping = r.handlers.lifecycle(truncate()).then(() => { truncated = true; });
  await settle(); assert.equal(cancelled, true); assert.equal(truncated, false); assert.equal(r.requests.length, 1);
  complete({ outcome: { type: "committed", status: "cancelled" } }); await stopping;
  assert.equal(r.requests.length, 1); assert.deepEqual(r.toasts, []);
  await r.handlers.input(input("回退后的新消息")); await r.time.advance(500); await settle();
  assert.deepEqual(r.records.map(request => request.input.text), ["旧对话正在生成", "回退后的新消息"]);
  assert.deepEqual(r.requests.map(request => request.userMessageTimestamp), [101, 102]);
});

/** Creates a minimal persistent native Compose context with inspectable actual nodes. */
function context() {
  const values = new Map(), refs = new Map();
  const ctx = {
    useState(key, initial) { if (!values.has(key)) values.set(key, initial); return [values.get(key), value => values.set(key, value)]; },
    useRef(key, initial) { if (!refs.has(key)) refs.set(key, { current: initial }); return refs.get(key); },
    Theme: { getCurrent: () => ({ brightness: "light" }) },
    MaterialTheme: { colorScheme: new Proxy({}, { get(_target, key) { return { key, copy: props => ({ key, ...props }) }; } }) },
    Modifier: { padding() { return this; }, border() { return this; }, clip() { return this; }, alpha() { return this; } },
    UI: new Proxy({}, { get(_target, type) { return (props, children = []) => ({ type, props, children: Array.isArray(children) ? children : [children] }); } }),
  };
  return ctx;
}

/** Flattens the real native node tree for UI interaction assertions. */
function nodes(tree) { return [tree, ...tree.children.flatMap(nodes)]; }

test("delay sliders use whole time marks and accept precise integer milliseconds", async () => {
  const r = runtime(), ctx = context();
  const view = () => nodes(r.handlers.screen(ctx));
  const control = key => view().find(node => node.props.key === key).props;
  await r.handlers.screen(ctx).props.onLoad();
  await control("role-card:bob").onClick();
  control("merge-enabled").onCheckedChange(true);
  for (const [key, step, tick] of [["merge-delay", 500, 1000], ["typing-delay", 50, 100]]) {
    const { min, max, divisions } = control(key);
    assert.equal((max - min) / divisions, step);
    const row = view().find(node => node.props.key === `${key}-row`);
    const { commands } = nodes(row).find(node => node.type === "Canvas").props;
    const marks = commands.filter(c => c.type === "Line" && c.y2 === row.children[0].props.height);
    assert.equal(marks.length, max / tick - 1 - Math.floor(min / tick));
    for (const mark of marks) assert.equal(Math.round(min + mark.x1.value * (max - min)) % tick, 0);
    assert.equal(control(`${key}-input`).keyboardType, "number");
    control(key).onValueChange(min + step);
    assert.equal(control(`${key}-input`).value, String(min + step));
  }
  const save = control("save-role").onClick;
  control("merge-delay-input").onValueChange("");
  assert.equal(control("merge-delay-input").value, "");
  assert.equal(control("merge-delay").value, 1000);
  control("typing-delay-input").onValueChange("250.5");
  control("merge-delay-input").onValueChange("10001");
  assert.equal(control("merge-delay-input").isError, true);
  control("merge-delay-input").onValueChange("4321");
  assert.equal(control("merge-delay").value, 4321);
  assert.equal(control("save-role").enabled, false);
  await save();
  assert.deepEqual(Object.keys(r.configs.get("mode").bindings), []);
  control("typing-delay-input").onValueChange("275");
  assert.equal(control("save-role").enabled, true);
  await save();
  await control("edit-card:bob").onClick();
  assert.equal(control("merge-delay-input").value, "4321");
  assert.equal(control("typing-delay").value, 275);
});

test("role picker pins the active card and saves only the selected role across all three tabs", async () => {
  const r = runtime(), ctx = context();
  const view = () => nodes(r.handlers.screen(ctx));
  const control = key => view().find(node => node.props.key === key).props;
  await r.handlers.screen(ctx).props.onLoad();
  const labels = view().map(node => node.props.text).filter(Boolean);
  for (const label of ["角色卡设置", "当前使用 · 已关闭", "角色组设置", "Team", "模型对话"]) assert.ok(labels.includes(label), label);
  assert.ok(!labels.includes("AI 分段对话"));
  assert.ok(labels.indexOf("Alice") < labels.indexOf("Bob"));
  assert.ok(view().some(node => node.props.uri === "/alice.png"));
  assert.ok(!labels.some(label => /QQBot|JSON|配置名称|打字速度/.test(label)));
  const bindings = () => r.configs.get("mode").bindings;
  await control("role-card:bob").onClick();
  assert.ok(view().some(node => node.props.text === "Bob · Waifu 设置"));
  assert.equal(control("typing-delay").min, 200); assert.equal(control("typing-delay").max, 1000);
  control("waifu-enabled").onCheckedChange(true);
  control("reply-mode-ai").onClick();
  control("custom-prompt").onValueChange("Bob only");
  await control("tab-stickers").onClick();
  assert.ok(view().some(node => node.type === "Image" && node.props.uri.startsWith("/host/resources/")));
  assert.ok(view().some(node => node.props.text === "从设备导入图片"));
  control("stickers-enabled").onCheckedChange(true);
  view().find(node => node.props.text === "移除").props.onClick();
  control("tab-selfie").onClick();
  assert.ok(!view().some(node => node.props.label === "角色外貌关键词"));
  control("selfie-enabled").onCheckedChange(true);
  control("selfie-prompt").onValueChange("blue eyes");
  assert.deepEqual(Object.keys(bindings()), []);
  await control("save-role").onClick();
  assert.deepEqual(Object.keys(bindings()), ["card:bob"]);
  const bob = bindings()["card:bob"];
  assert.equal(bob.replyMode, "ai");
  assert.ok(view().some(node => node.props.text === "AI 自主分段"));
  assert.equal(bob.enabled, true); assert.equal(bob.settings.customPrompt, "Bob only");
  assert.equal(bob.settings.enableEmoticons, true); assert.equal(bob.settings.emojis.happy.length, 4);
  assert.equal(bob.settings.selfiePrompt, "blue eyes");
  assert.equal(control("switch-card:bob").checked, true);
  assert.equal(control("switch-card:alice").checked, false);
  await control("switch-card:bob").onCheckedChange(false);
  assert.equal(bindings()["card:bob"].enabled, false);
  await control("edit-card:bob").onClick();
  assert.equal(control("custom-prompt").value, "Bob only");
  control("custom-prompt").onValueChange("unsaved");
  view().find(node => node.type === "Dialog").props.onDismissRequest();
  assert.equal(bindings()["card:bob"].settings.customPrompt, "Bob only");
  await control("switch-group:bob").onCheckedChange(true);
  await control("switch-model:chat").onCheckedChange(true);
  assert.equal(bindings()["group:bob"].enabled, true); assert.equal(bindings()["model:chat"].enabled, true);
  assert.equal(bindings()["card:bob"].enabled, false);
  assert.equal((await r.admin({ action: "mode.get" })).target.selection, "card:alice");
});

test("non-Chinese locales render English Waifu settings text instead of Chinese", async () => {
  const r = runtime({ lang: "en" }), ctx = context();
  await r.handlers.screen(ctx).props.onLoad();
  const view = () => nodes(r.handlers.screen(ctx));
  await view().find(node => node.props.key === "role-card:alice").props.onClick();
  const texts = view().map(node => node.props.text).filter(Boolean);
  for (const label of ["Character cards", "Alice · Waifu settings", "Merged sending", "Typing speed", "Custom Waifu prompt", "Selfie"]) assert.ok(texts.includes(label), label);
  assert.ok(!texts.some(text => /Waifu 模式|角色卡设置|合并发送|打字速度|自拍/.test(text)));
  const menu = await r.handlers.menu({ eventPayload: { action: "create", chatId: "alice" } });
  assert.equal(menu.toggles[0].title, "Waifu Mode");
});


test("busy native chat retains its guide or interrupt action instead of merging it", async () => {
  const r = runtime(); await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  assert.equal(await r.handlers.input(input("等一下，先别改", { isProcessing: true })), undefined);
  await r.time.advance(600); assert.equal(r.requests.length, 0);
});

test("one failed queued delivery does not silently discard a later accepted message", async () => {
  let rejectFirst; const r = runtime({send: (_request, index) => index === 1 ? new Promise((_resolve, reject) => { rejectFirst = reject; }) : Promise.resolve({outcome:{type:"committed",status:"completed"}})});
  await r.enable({ mergeSend: true, mergeDelayMs: 500 });
  await r.handlers.input(input("第一句")); await r.time.advance(500);
  await r.handlers.input(input("第二句")); await r.time.advance(500);
  rejectFirst(new Error("network lost")); await settle(); await settle();
  assert.equal(r.requests.length,2); assert.equal(r.records[1].input.text,"第二句");
  assert.equal(r.requests[1].userMessageTimestamp, 102);
  assert.equal(r.toasts.length,1); assert.match(r.toasts[0],/network lost/);
});


test("public mode status follows role and external session without exposing settings", async () => {
  const r = runtime();
  const status = chatId => r.apis["mode.status"]({ callerPackage: "companion", payload: { chatId } });
  assert.deepEqual(plain(await status("alice")), { enabled: false });
  await r.enable();
  assert.deepEqual(plain(await status("alice")), { enabled: true });
  assert.deepEqual(plain(await status("bob")), { enabled: false });
  const session = await r.apis["session.open"]({ callerPackage: "qqbot", payload: { chatId: "bob", profile: "default" } });
  assert.deepEqual(plain(await status("bob")), { enabled: true });
  await r.apis["session.close"]({ callerPackage: "qqbot", payload: { sessionId: session.sessionId } });
  assert.deepEqual(plain(await status("bob")), { enabled: false });
});

test('continuous short messages are sent after a bounded wait in their original order', async () => {
 const r=runtime();await r.enable({mergeSend:true,mergeDelayMs:5000});
 for(let i=0;i<5;i++){await r.handlers.input(input(`片段${i}`));await r.time.advance(2900);}
 assert.equal(r.requests.length,0);await r.time.advance(500);await settle();
 assert.equal(r.requests.length,1);assert.deepEqual(r.records.map(record => record.input.text), ['片段0','片段1','片段2','片段3','片段4']);
 assert.equal(r.requests[0].userMessageTimestamp,105);assert.equal(r.time.pending(),0);
});

test('a large batch flushes promptly without dropping subsequent messages', async () => {
 const r=runtime();await r.enable({mergeSend:true,mergeDelayMs:5000});
 for(let i=0;i<20;i++)await r.handlers.input(input(`消息${i}`));await settle();
 assert.equal(r.requests.length,1);assert.equal(r.records.length,20);assert.equal(r.requests[0].userMessageTimestamp,120);
 await r.handlers.input(input('下一条'));await r.time.advance(5000);await settle();
 assert.equal(r.requests.length,2);assert.equal(r.records[20].input.text,'下一条');assert.equal(r.requests[1].userMessageTimestamp,121);assert.equal(r.time.pending(),0);
});

test("native response hook accepts structured JSON containing arrays", async () => {
  const r = runtime(); await r.enable(); await r.handlers.response(response("started"));
  const json = '{"publicQuestions":[],"publicGuidance":["check_extension","reload"]}';
  const result = await r.handlers.response(response("finished", json));
  assert.equal(result.bubbles.map(bubble => bubble.parts[0].content).join(""), json);
});

/** Exercises merged input, role prompts and publication in one real response lifecycle. */
test("AI replies use the role, merge user bubbles and append only explicit tool batches", async () => {
  const r = runtime(), chatId = "alice";
  const { mode } = await r.admin({ action: "mode.get" });
  await r.enable({ replyMode: "ai", mergeSend: true, mergeDelayMs: 500,
    settings: { ...mode.settings, customPrompt: "role rules", removePunctuation: true, enableEmoticons: true, enableSelfie: true } });
  const menu = await r.handlers.menu({ eventPayload: { action: "create", chatId } });
  assert.deepEqual(plain(menu.toggles.map(item => item.id)), ["waifu.mode"]);
  assert.equal((await r.handlers.input(input("hello", { toolsEnabled: false }))).action, "Block");
  for (const message of ["在吗", "下班了", "好累"]) assert.equal((await r.handlers.input(input(message))).metadata.waifuMerged, true);
  await r.time.advance(500); await settle();
  assert.deepEqual(r.records.map(item => item.input.text), ["在吗", "下班了", "好累"]);
  assert.equal(r.requests.length, 1); assert.equal(r.requests[0].kind, "continue");
  assert.deepEqual(plain(await r.handlers.response(response("started"))), { bubblesOnly: true });
  const { systemPrompt } = await r.handlers.prompt({ event: "after_compose_system_prompt", eventPayload: { chatId, systemPrompt: "Role", toolsEnabled: true } });
  for (const value of ["role rules", "<emotion>", mode.settings.selfiePrompt, "waifu:show_messages"]) assert.ok(systemPrompt.includes(value));
  const session_id = /session_id 固定为 ([^；]+)/.exec(systemPrompt)[1];
  const tool = load("tools", { ToolPkg: r.ToolPkg, getChatId: () => chatId });
  const batch = { session_id, message_id: "one", segments_json: JSON.stringify([{ text: "你好。辛苦啦！" }, { text: "<emotion>happy</emotion>" }, { text: "抱抱！" }]) };
  const wrong = load("tools", { ToolPkg: r.ToolPkg, getChatId: () => "bob" });
  await assert.rejects(wrong.show_messages(batch), /当前聊天/);
  assert.deepEqual(plain(await tool.show_messages(batch)), { queued: 3 });
  await tool.show_messages(batch);
  await assert.rejects(tool.show_messages({ ...batch, segments_json: '[{"text":"different"}]' }), /message_id/);
  const snapshot = response("snapshot", "", chatId, [part("原始正文"), part("工具记录", "tool_result")]);
  const { bubbles } = await r.handlers.response(snapshot);
  assert.equal(bubbles.length, 3); assert.equal(bubbles[0].parts[0].content, "你好。辛苦啦");
  assert.equal(bubbles[1].parts[0].attributes.imageRole, "sticker");
  assert.deepEqual(plain(bubbles.map(item => item.delayMs)), [0, 0, 500]);
  assert.equal((await r.handlers.response(snapshot)).bubbles.length, 0);
  await tool.show_messages({ session_id, message_id: "two", segments_json: '[{"text":"再见！","delayMs":60}]' });
  const last = await r.handlers.response(response("finished", "不展示的原始总结"));
  assert.equal(last.bubbles.length, 1); assert.equal(last.bubbles[0].parts[0].content, "再见"); assert.equal(last.bubbles[0].delayMs, 60);
  await r.handlers.response(response("closed"));
  await assert.rejects(tool.show_messages(batch), /当前聊天/);
  assert.equal(r.configs.has("state"), false);
});

/** Verifies that pre-selector roles retain their settings and current chat history. */
test("legacy roles keep automatic sentence splitting and leave old child transcripts alone", async () => {
  const r = runtime();
  const settings = load("settings").defaultSettings();
  r.configs.set("mode", { bindings: { "card:alice": { enabled: true, mergeSend: true, mergeDelayMs: 700, settings } } });
  const oldState = { rules: [{ chatId: "alice", originalChatId: "old-child", enabled: true }] };
  r.configs.set("state", oldState);
  const { mode } = await r.admin({ action: "mode.get" });
  assert.equal(mode.replyMode, "sentence"); assert.equal(mode.mergeDelayMs, 700);
  assert.equal(await r.handlers.response(response("started")), true);
  assert.equal((await r.handlers.response(response("finished", "你好。再见。"))).bubbles.length, 2);
  assert.equal(r.configs.get("state"), oldState);
});
