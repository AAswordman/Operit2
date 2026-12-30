import { composeStreamFixture } from '../../../../../tools/tests/support/compose_stream_fixture.mjs';
import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { readFile } from "node:fs/promises";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { buildMainScript, buildUiScreenScripts } from "../scripts/build.mjs";
import { packageRuntime, sdkScript } from "./package-runtime.mjs";
import { fixture } from "./fixtures.mjs";

/** Runs actual main registration through the SDK; the only transport adapter records lazy IPC handlers. */
function registeredPackage(modules, registrationOnly = false) {
  const channels = new Map();
  const runtime = packageRuntime(modules, {}, registrationOnly);
  let main;
  runtime.context.__operitCurrentCallId = "compose-route-registration";
  runtime.context.__operitGetCallState = () => ({ params: { __operit_toolpkg_api_version: "2.0.0", toolPkgId: "com.operit.character_cards" } });
  runtime.context.__operitGetActiveModuleExports = () => main;
  runtime.context.__operitExpose = (name, value) => { runtime.context[name] = value; };
  vm.runInContext(sdkScript("ToolPkgApiRuntimeScript.rs"), runtime.context);
  vm.runInContext(sdkScript("ToolPkgRegistrationBridge.rs").replace("__OPERIT_TOOLPKG_REGISTRATION_ONLY__", "true"), runtime.context);
  runtime.context.ToolPkg.ipc = { on(name, callback) {
    assert.equal(channels.has(name), false, "Duplicate IPC registration: " + name);
    channels.set(name, callback);
  } };
  main = runtime.load("dist/main.js");
  assert.equal(main.registerToolPkg(), true);
  const routes = JSON.parse(vm.runInContext("JSON.stringify(__operitToolPkgRegistrationCapture.uiRoutes.map(JSON.parse))", runtime.context));
  const apis = JSON.parse(vm.runInContext("JSON.stringify(__operitToolPkgRegistrationCapture.publicApis.map(JSON.parse))", runtime.context));
  const promptHooks = JSON.parse(vm.runInContext("JSON.stringify(__operitToolPkgRegistrationCapture.systemPromptComposeHooks.map(JSON.parse))", runtime.context));
  assert.equal(promptHooks.find(hook => hook.id === "character-active-memory")?.function, "activeMemoryPrompt");
  return { ...runtime, main, routes, apis };
}

/** Renders a captured path using both actual SDK scripts, not a direct call to a named main export. */
function renderRoute(modules, route, state) {
  const runtime = packageRuntime(modules);
  runtime.context.module = { exports: runtime.load(route.screen) };
  vm.runInContext(sdkScript("ToolPkgComposeDslBridge.rs"), runtime.context);
  const wrapper = sdkScript("ToolPkgComposeDslRuntimeScript.rs");
  vm.runInContext(wrapper, runtime.context);
  composeStreamFixture(runtime.context).adapt();
  return runtime.context.__operit_render_compose_dsl({ theme: fixture().theme, state, moduleSpec: route });
}

/** Traverses only serialized tree nodes to verify which actual screen was rendered. */
function nodes(node) { return [node, ...node.children.flatMap(nodes)]; }

/** Reproduces the native path-only registration boundary instead of directly calling main.screen in-process. */
test("registered Compose routes retain nine independent executable module paths", async () => {
  const modules = { "dist/main.js": await buildMainScript(), ...await buildUiScreenScripts() };
  const plugin = registeredPackage(modules);
  assert.equal(plugin.routes.length, 9);
  assert.equal(new Set(plugin.routes.map(route => route.screen )).size, 9,
    "Path-only SDK registration must not collapse distinct named main exports to dist/main.js");
  for (const route of plugin.routes) {
    assert.equal(route.screen, `dist/ui/${route.id}/index.ui.js`);
    assert.ok(Object.hasOwn(modules, route.screen), route.screen);
    const exports = plugin.load(route.screen);
    assert.equal(typeof exports.default, "function", "Compose runtime requires a default screen entry: " + route.screen);
  }
});

/** Supplies explicit route inputs and checks each independent entry reaches the intended Compose tree. */
test("the SDK Compose wrapper renders every serialized character route with its own entry", async t => {
  const modules = { "dist/main.js": await buildMainScript(), ...await buildUiScreenScripts() };
  const plugin = registeredPackage(modules);
  const cases = {
    main: { state: {}, type: "Box", key: "management-root" },
    memory: { state: {}, type: "Box", key: "management-root" },
    "memory-attachment": { state: { presentation: { requestId: "attachment-route-test", input: { mode: "memory-attachment", ownerKey: null, folderPath: null } } }, type: "Dialog", key: "memory-attachment-root" },
    "chat-sidebar": { state: { input: { view: "characters" }, chatSidebar: { chats: [], currentChatId: null, activeStreamingChatIds: [] } }, type: "LazyColumn", key: "native-character-sidebar" },
    "chat-input-menu": { state: { chatId: null, input: {} }, type: "Box", key: "current-character-loading" },
    "chat-input-memory": { state: { chatId: null, input: {} }, type: "Box", key: "memory-menu-loading" },
    "memory-status": { state: { presentation: { requestId: "status-route-test", input: { description: "Actual queue status" } } }, type: "AlertDialog", key: "memory-status" },
    selection: { state: { presentation: { requestId: "selection-route-test", input: { mode: "select", kind: "all", selected: null, chatId: null } } }, type: "Dialog", key: "character-selection" },
    "group-execution": { state: { presentation: { requestId: "group-route-test", input: { mode: "group-execution", chatId: "explicit-chat-test" } } }, type: "Dialog", key: "group-execution-dialog" },
  };
  for (const route of plugin.routes) await t.test(route.id, async () => {
    const expected = cases[route.id];
    const result = await renderRoute(modules, route, expected.state);
    assert.equal(result.tree.type, expected.type);
    if (expected.key !== undefined) assert.equal(result.tree.props.key, expected.key);
    if (expected.text !== undefined) assert.ok(nodes(result.tree).some(node => node.props.text === expected.text));
  });
});

/** Presented entities are native DSL surfaces; management remains a normal WebView page. */
test("preview and edit routes own a single untitled plugin Dialog", async t => {
  const modules = { "dist/main.js": await buildMainScript(), ...await buildUiScreenScripts() };
  const route = registeredPackage(modules).routes.find(route => route.id === "main");
  for (const mode of ["preview", "edit"]) await t.test(mode, async () => {
    const result = await renderRoute(modules, route, { presentation: { requestId: mode + "-surface", input: { mode, entity: "card", id: "test-card" } } });
    assert.equal(result.tree.type, "Dialog");
    assert.equal(result.tree.props.key, "character-presentation");
    assert.equal(result.tree.props.title, undefined);
    assert.equal(nodes(result.tree).filter(node => node.type === "Dialog" || node.type === "AlertDialog").length, 1);
    assert.equal(nodes(result.tree).filter(node => node.type === "WebView").length, 0);
    assert.equal(result.tree.props.closeOnDismissRequest, false);
    assert.equal(result.tree.props.properties.dismissOnClickOutside, false);
    assert.equal(typeof result.tree.props.onLoad.__actionId, "string");
    assert.equal(typeof result.tree.props.onDismissRequest.__actionId, "string");
  });
});

/** Checks installed/Core archives and each screen's bytes, not just an in-memory source bundle. */
test("installed and Core production archives contain the executable registered screen modules", async () => {
  const require = createRequire(import.meta.url);
  const { unzipSync } = require("fflate");
  const packaged = await readFile(new URL("../dist/character_cards.toolpkg", import.meta.url));
  const production = await readFile(new URL("../../../../../core/crates/runtime/application/assets/plugins/buildin/character_cards.toolpkg", import.meta.url));
  assert.equal(Buffer.compare(packaged, production), 0, "Core must install the rebuilt package archive");
  const modules = unzipSync(packaged), plugin = registeredPackage(modules);
  assert.equal(plugin.apis.find(api => api.id === "chat.model.selection")?.function, "chatModelSelectionApi",
    "Model selection must register through the exported main handler in the installed archive");
  const currentScreens = await buildUiScreenScripts();
  assert.equal(new Set(plugin.routes.map(route => route.screen )).size, 9);
  for (const route of plugin.routes) {
    assert.ok(Object.hasOwn(currentScreens, route.screen), "Undeclared installed screen: " + route.screen);
    const installed = await readFile(new URL("../" + route.screen, import.meta.url));
    assert.equal(Buffer.compare(Buffer.from(modules[route.screen]), installed), 0, route.screen);
    assert.equal(Buffer.compare(installed, Buffer.from(currentScreens[route.screen])), 0, "Stale installed screen: " + route.screen);
    assert.equal(typeof plugin.load(route.screen).default, "function");
  }
});

/** Exercises the engine's real registration-only placeholders without evaluating or even supplying UI bundles. */
test("registration-only main resolves independent UI placeholders without evaluating screens", async () => {
  const plugin = registeredPackage({ "dist/main.js": await buildMainScript() }, true);
  assert.equal(plugin.routes.length, 9);
  assert.equal(new Set(plugin.routes.map(route => route.screen )).size, 9);
  for (const route of plugin.routes) assert.equal(route.screen, `dist/ui/${route.id}/index.ui.js`);
});

/** Ensures standalone modal entries do not silently turn a missing presentation into the management editor. */
test("independent modal entries preserve explicit presentation validation", async () => {
  const modules = { "dist/main.js": await buildMainScript(), ...await buildUiScreenScripts() };
  const plugin = registeredPackage(modules);
  const errors = { "memory-attachment": /explicit attachment presentation/, selection: /explicit select presentation/, "group-execution": /group control presentation 必须是对象/ };
  for (const route of plugin.routes) if (Object.hasOwn(errors, route.id)) assert.throws(() => renderRoute(modules, route, {}), errors[route.id]);
});

/** UI runtimes only call main-runtime IPC; retaining its lazy factory dragged the entire backend into every screen. */
test("UI bundles omit the file repository and memory job backend", async () => {
  const screens = await buildUiScreenScripts();
  for (const [screen, bytes] of Object.entries(screens)) {
    const script = Buffer.from(bytes).toString("utf8");
    assert.doesNotMatch(script, /DatabaseCharacterRepository|MemoryJobRunner|function createServiceRuntime/, screen);
  }
  assert.ok(screens["dist/ui/chat-sidebar/index.ui.js"].length < 110_000,
    "Keep the native sidebar lightweight instead of bundling the management backend");
});

/** Executes a user's edit to the installed screen JS through runtime compilation without rebuilding the UI. */
test("editing packaged UI JavaScript changes the rendered text without build-time Compose compilation", async () => {
  const require = createRequire(import.meta.url);
  const { unzipSync } = require("fflate");
  const modules = unzipSync(await readFile(new URL("../dist/character_cards.toolpkg", import.meta.url)));
  const route = registeredPackage(modules).routes.find(route => route.id === "main");
  const source = Buffer.from(modules[route.screen]).toString("utf8");
  const originalText = "尚未读取成功，请重试", editedText = "用户直接修改了界面 JS：请重试";
  assert.doesNotMatch(source, /^\/\/ @operit-compose-artifact /u);
  assert.match(source, /\.UI\.[A-Za-z_$]/u);
  const original = await renderRoute(modules, route, {});
  assert.ok(nodes(original.tree).some(node => node.props.text === originalText));
  const edited = source.replace(originalText, editedText);
  assert.ok(edited !== source, "The installed UI must expose readable UTF-8 text");
  const updated = await renderRoute({ ...modules, [route.screen]: Buffer.from(edited) }, route, {});
  assert.ok(nodes(updated.tree).some(node => node.props.text === editedText));
  assert.equal(nodes(updated.tree).some(node => node.props.text === originalText), false);
});
