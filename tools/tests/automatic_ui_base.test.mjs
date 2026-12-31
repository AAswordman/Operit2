import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import test from 'node:test';
import vm from 'node:vm';
import { readSdkScript, wrapComposeScript } from '../../plugins/tools/compose_scripts.mjs';
import { composeStreamFixture } from './support/compose_stream_fixture.mjs';

const require = createRequire(new URL('../../plugins/packages/buildin/workflow/package.json', import.meta.url));
const ts = require('typescript');
const root = new URL('../../plugins/packages/buildin/automatic_ui_base/', import.meta.url);
const manifest = JSON.parse(readFileSync(new URL('manifest.json', root), 'utf8'));
const source = readFileSync(new URL('src/tools.ts', root), 'utf8');
const metadata = JSON.parse(source.split('/* METADATA')[1].split('*/')[0]);
const compiled = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS },
}).outputText;

/** Loads the migrated package with recorded system calls and real completion behavior. */
function runtime(tools = {}, call = async () => { throw new Error('Unexpected tool call'); }, { chatId, ipc = async () => {} } = {}) {
  const results = [];
  const context = vm.createContext({ exports: {}, require(name) { assert.equal(name, "./freefall"); return implementation; }, sendIntermediateResult() {}, Tools: tools, toolCall: call, getChatId: () => chatId, ToolPkg: { ipc: { call: ipc, on: () => () => {} } }, complete: result => results.push(result) });
  const implementation = {};
  const script = ts.transpileModule(readFileSync(new URL('src/freefall.ts', root), 'utf8'), {
    compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS },
  }).outputText;
  vm.runInContext('(function(exports){' + script + '\n})', context)(implementation);
  vm.runInContext(compiled, context);
  return { context, tools: context.exports, results };
}

/** Runs the production IPC dispatcher with an explicit native-owned call context. */
function installIpc(context, kind = 'main', invoke) {
  context.__operitCurrentCallId = 'automation-test';
  context.__operitGetCallState = () => ({ toolPkgContext: {
    packageTarget: manifest.toolpkg_id,
    contextKey: `toolpkg_main:${manifest.toolpkg_id}`,
    runtime: kind,
  } });
  context.__operitNativeInvokeToolPkgIpc = invoke;
  context.__operitInvokeHostAsync = async (binding, args, decode) => decode(await binding(...args));
  vm.runInContext(readFileSync(new URL('../../core/crates/plugin/javascript-bridge/src/javascript/JsToolPkgIpc.script.js', import.meta.url), 'utf8'), context);
  context.ToolPkg.ipc = context.__operitToolPkgIpc;
}

/** Converts values crossing the VM boundary into ordinary test objects. */
function plain(value) {
  return JSON.parse(JSON.stringify(value));
}

test('the ToolPkg preserves the existing namespace, default disabled state and tool display metadata', () => {
  assert.equal(manifest.toolpkg_id, 'com.operit.ui_automation');
  assert.equal(manifest.api_version, '2.0.1');
  assert.equal(metadata.api_version, manifest.api_version);
  assert.equal(manifest.enabled_by_default, false);
  assert.deepEqual(manifest.subpackages, [{ id: 'Automatic_ui_base', entry: 'dist/tools.js' }]);
  assert.throws(() => readFileSync(new URL('../automatic_ui_base.ts', root)), { code: 'ENOENT' });
  assert.equal(metadata.name, 'Automatic_ui_base');
  assert.equal(metadata.enabledByDefault, true);
  assert.equal(metadata.tools.length, 17);
  const { tools } = runtime();
  for (const tool of metadata.tools) {
    assert.ok(tool.display.label.zh.trim(), tool.name);
    assert.ok(tool.display.label.en.trim(), tool.name);
    assert.ok(tool.display.icon.trim(), tool.name);
    if (!tool.advice) assert.equal(typeof tools[tool.name], 'function', tool.name);
  }
  assert.equal(metadata.tools.find(tool => tool.name === 'get_page_info').parameters[0].name, 'window_id');
});

test('window discovery and focus preserve identities while model results contain only the compact summary', async () => {
  const calls = [];
  const page = {windowId: 'native:42', scope: 'window', truncated: false, summary: 'Button "Save" id="save" [0,0][10,10]', uiElements: {children: Array.from({length: 4501}, (_, index) => ({text: `node-${index}`}))}};
  const {tools, results} = runtime({UI: {
    async listWindows() { calls.push(['list']); return {windows: [{windowId: 'native:42'}]}; },
    async focusWindow(id) { calls.push(['focus', id]); return {}; },
    async getPageInfo(id) { calls.push(['tree', id]); return page; },
  }});
  await tools.list_windows({});
  await tools.focus_window({window_id: 'native:42'});
  await tools.get_page_info({window_id: 'native:42'});
  assert.deepEqual(calls, [['list'], ['focus', 'native:42'], ['tree', 'native:42']]);
  assert.equal(page.uiElements.children.at(-1).text, 'node-4500');
  assert.equal(results[2].data.uiElements, undefined);
  assert.equal(results[2].data.summary, page.summary);
  assert.equal(results[2].data.windowId, 'native:42');
  assert.match(results[2].data.coordinateNote, /window-local coordinates/);
  assert.match(results[2].data.coordinateNote, /scroll clipped or offscreen/i);
});

test('swipe duration, input clearing and element criteria reach the v2 UI provider', async () => {
  const calls = [];
  const { tools, results } = runtime({ UI: {
    async swipe(...args) { calls.push(['swipe', ...args]); return {}; },
    async setText(...args) { calls.push(['setText', ...args]); return {}; },
    async clickElement(params) { calls.push(['clickElement', params]); return {}; },
  } });
  await tools.swipe({ start_x: -20, start_y: 10, end_x: 100, end_y: 200, duration: 765 });
  await tools.set_input_text({ text: '', resource_id: 'editor' });
  await tools.click_element({ text: 'Save', contentDesc: 'Save file', partialMatch: true, index: 1 });
  assert.deepEqual(plain(calls), [
    ['swipe', -20, 10, 100, 200, 765, null], ['setText', '', 'editor', null],
    ['clickElement', { text: 'Save', contentDesc: 'Save file', partialMatch: true, index: 1 }],
  ]);
  assert.ok(results.every(result => result.success));
});

test('explicit input and screenshots carry the target without a focus round trip', async () => {
  const calls = [];
  const path = '/operitapp/data/temp/clean_on_exit/screenshots/test.png';
  const { tools, results } = runtime({ UI: {
    async screenshot(id) { calls.push(['capture', id]); return path; },
    async tap(x, y, id) { calls.push(['tap', id]); return {}; },
    async clickElement(params) { calls.push(['element', params.window_id]); return {}; },
  }, System: { async sleep() {} }, Media: {
    async registerFromPath(params) { calls.push(plain(params)); return { link: 'image:test' }; },
  } });
  await tools.get_page_screenshot_image({window_id:'a'});
  await tools.double_tap({x:1, y:2, window_id:'b'});
  await tools.click_element({text:'Permission', window_id:'c'});
  assert.deepEqual(calls, [['capture', 'a'], { type: 'image', path }, ['tap','b'], ['tap','b'], ['element','c']]);
  assert.deepEqual(plain(results[0].data), { file_path: path, image_link: 'image:test' });
});

test('clearing selection returns the packaged tools and indicator to the main surface', async () => {
  const plugin = indicatorRuntime({ nativeWindows: [nativeWindow('selected')] });
  const focused = [];
  const instance = runtime({ UI: {
    async focusWindow(id) { focused.push(id); return {}; },
    async getPageInfo() { return {windowId: 'active', scope: 'desktop', summary: 'Main surface'}; },
  } }, undefined, { chatId: 'chat', async ipc(channel, payload) {
    if (channel === 'ui_automation.begin') return plugin.context.ToolPkg.ipc.call(channel, payload);
    return plugin.complete(payload.chatId, payload.closeWindows);
  } });
  await instance.tools.focus_window({window_id: 'selected'});
  await instance.tools.focus_window({});
  await instance.tools.get_page_info({});
  assert.deepEqual(focused, ['selected', undefined]);
  assert.equal(plugin.windows.get('automation-activity').fill, true);
  assert.ok(![...plugin.windows.keys()].some(id => id.startsWith('automation-activity-window-')));
  assert.match(instance.results.at(-1).data.coordinateNote, /No window is selected/);
  assert.equal(plugin.timers.size, 0);
  await instance.tools.complete_ui_operation({});
});

test('app launch reports failure without listing or launching other apps', async () => {
  const calls = [];
  const operation = { success: false, details: 'Application is unavailable' };
  const { tools, results } = runtime({ System: {
    async startApp(name) { calls.push(name); return operation; },
    async listApps() { assert.fail('Unexpected installed-app discovery'); },
  } });
  await tools.app_launch({ package_name: 'missing.app' });
  assert.deepEqual(calls, ['missing.app']);
  assert.deepEqual(plain(results[0]), { success: false, message: operation.details, data: { operation, code: "UI_LAUNCH_FAILED", retryable:false } });
});

test('provider failures remain errors and package main performs no input', async () => {
  const { tools, results } = runtime({ UI: {
    async getPageInfo() { throw new Error('Whole-device automation is unsupported'); },
  } });
  await tools.get_page_info({});
  assert.equal(results[0].success, false);
  assert.match(results[0].message, /Whole-device automation is unsupported/);
  await tools.main();
  assert.equal(results[1].success, true);
});

/** Loads the actual plugin modules with a recorded floating-window host. */
function indicatorRuntime({ scope = 'system', permissionGranted = true, closeFailures = 0, screenCloseFailures = 0, register = true, nativeWindows = [], onQuery } = {}) {
  const routes = new Map();
  const navigation = new Map();
  const hooks = new Map();
  const windows = new Map([['other-surface', { id: 'other-surface' }]]);
  const commands = [];
  const screenCalls = [];
  const timers = new Map();
  let timerSerial = 0;
  const context = vm.createContext({ console,
    setTimeout(callback) { const id = ++timerSerial; timers.set(id, callback); return id; },
    clearTimeout(id) { timers.delete(id); },
    Tools: { UI: {
      async listWindows() { await onQuery?.(); return { windows: nativeWindows }; },
      async focusWindow(id, closeWindows) {
        screenCalls.push([id, closeWindows]);
        if (screenCloseFailures > 0) { screenCloseFailures--; throw new Error('Native screen close failed'); }
      },
    } },
    ToolPkg: {
    registerApi(definition) { hooks.set(definition.name, definition.function); },
    registerInputMenuTogglePlugin(definition) { hooks.set('input_menu', definition.function); },
    registerUiRoute(definition) { routes.set(definition.id, definition); },
    registerNavigationEntry(entry) { navigation.set(entry.surface, entry.route); },
    registerAppLifecycleHook(definition) { hooks.set(definition.event, definition.function); },
    registerChatRuntimeHook(definition) { hooks.set('state_changed', definition.function); },
    registerToolLifecycleHook(definition) { hooks.set('tool_lifecycle', definition.function); },
    ui: { floatingWindows: {
      async list() { return [...windows.values()]; },
      async capabilities() { return { scope, permissionGranted, supported: scope !== 'unsupported', clickThrough: true }; },
      async requestPermission() { assert.fail('Lifecycle cannot prompt for permission'); },
      async open(request) {
        assert.ok(!windows.has(request.id));
        windows.set(request.id, request);
        commands.push(['open', plain(request)]);
      },
      async close(id) {
        if (closeFailures > 0) { closeFailures--; throw new Error('Host close failed'); }
        assert.ok(windows.delete(id));
        commands.push(['close', id]);
      },
      async update(id, options, state) {
        assert.ok(windows.has(id));
        windows.get(id).options = { ...windows.get(id).options, ...plain(options) };
        commands.push(['update', id, plain(options), ...(state ? [plain(state)] : [])]);
      },
      async hide(id) { assert.ok(windows.has(id)); commands.push(['hide', id]); },
      async show(id) { assert.ok(windows.has(id)); commands.push(['show', id]); },
    } },
  } });
  installIpc(context);
  const modules = new Map();

  /** Resolves the same relative imports used by the packaged CommonJS modules. */
  function load(moduleName) {
    if (modules.has(moduleName)) return modules.get(moduleName);
    const source = readFileSync(new URL(`src/${moduleName}.ts`, root), 'utf8');
    const script = ts.transpileModule(source, {
      compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS },
    }).outputText;
    const output = {};
    modules.set(moduleName, output);
    vm.runInContext(`(function(exports, require) { ${script}\n})`, context)(output, modulePath => load(modulePath.slice(2)));
    return output;
  }

  const main = load('main');
  if (register) assert.equal(main.registerToolPkg(), true);
  assert.deepEqual(commands, []);
  return { context, hooks, commands, screenCalls, routes, navigation, windows, timers, load,
    async poll() {
      assert.equal(timers.size, 1);
      const [id, callback] = timers.entries().next().value;
      timers.delete(id); callback();
      await new Promise(resolve => setImmediate(resolve));
    },
    begin(chatId, windowId) { return context.ToolPkg.ipc.call('ui_automation.begin', { chatId, ...(windowId !== undefined ? { windowId } : {}) }); },
    complete(chatId, closeWindows) { return context.ToolPkg.ipc.call('ui_automation.complete', { chatId, closeWindows }); },
    /** Delivers a normalized application lifecycle event. */
    app(state) {
      const eventName = `application_on_${state}`;
      return hooks.get(eventName)({ eventName });
    },
    /** Delivers the concrete tool identity and its authenticated turn context. */
    tool(toolName, chatId, eventName = 'tool_execution_started', parameters) {
      return hooks.get('tool_lifecycle')({ eventName, eventPayload: { toolName, parameters, runtimeContext: chatId ? { chatId } : null } });
    },
    /** Delivers the terminal state for one conversation. */
    finish(chatId) {
      return hooks.get('state_changed')({ eventPayload: { chatId, isActive: false } });
    },
  };
}

/** Drives the production dispatcher with a manually paced stream and synthetic window. */
function fastFixture() {
  const plugin = indicatorRuntime();
  const { AutomationSession, LineStream } = plugin.load('freefall');
  const page = { scope: 'window', windowId: 'w', packageName: 'editor', activityName: 'main', summary: 'Search' };
  const frame = { width: 400, height: 200, sourceWidth: 800, sourceHeight: 400, luma: Array(768).fill(80) };
  const actions = [], feeds = [], events = [];
  const ui = plugin.context.Tools.UI;
  plugin.context.Tools.System = {async sleep() {}};
  ui.getPageInfo = async () => ({ ...page });
  ui.captureFrame = async full => ({ ...frame, luma: [...frame.luma], ...(full ? { imageLink: '<link type="image" id="test"></link>' } : {}) });
  ui.tap = async (x, y) => { actions.push([x, y]); };
  ui.setText = async text => { actions.push(text); };
  ui.pressKey = async key => { actions.push(key); };
  ui.clickElement = async ({text}) => { actions.push(text); };
  plugin.context.Tools.Chat = {
    callStreaming(request) {
      assert.equal(request.functionType, 'UI_CONTROLLER');
      assert.match(request.turns.at(-1).content, /<link type="image" id="[^"]+"><\/link>/);
      let resolve, closed = false;
      const feed = {
        [Symbol.asyncIterator]() { return this; },
        next() { assert.ok(!resolve); return new Promise(done => { resolve = done; }); },
        emit(value) { assert.ok(resolve); const done = resolve; resolve = undefined; done({value, done:value === undefined}); },
        async return() { closed = true; if (resolve) feed.emit(); return {done:true}; },
        get closed() { return closed; },
      };
      feed.request = request;
      feeds.push(feed);
      return feed;
    }
  };
  const session = (preview = false, confirm = async () => true, mode = 'fast', role = mode === 'fast' ? 'UI_CONTROLLER' : 'CHAT', model, limit) => new AutomationSession('w', preview, line => events.push(line), confirm, mode, role, model, limit);
  return { session, LineStream, actions, feeds, page, frame, ui, plugin, events };
}

/** Flushes the VM's action and model promises without advancing its controlled frame timer. */
function settleFast() { return new Promise(resolve => setImmediate(resolve)); }

/** Creates one live view with exact text or description targets for a planned route. */
function navPanel(...labels) {
  return {children:labels.map((label, index) => ({
    ...(typeof label === 'string' ? {text:label} : label), isClickable:false,
    bounds:'['+index*40+',0]['+(index+1)*40+',40]', properties:{isVisible:true,isEnabled:true}, children:[],
  }))};
}

test('named navigation observes the next page before another line arrives and keeps one planner turn', async () => {
  const {session, feeds, actions, page, frame, ui, plugin} = fastFixture();
  page.uiElements = navPanel({contentDesc:'Preferences'});
  ui.clickElement = async selector => {
    actions.push(selector.text ?? selector.contentDesc);
    page.summary = ['Mode', 'Percent', 'Done'][actions.length-1];
    page.uiElements = navPanel(page.summary);
    frame.luma.fill(40*actions.length+100);
  };
  const active = session();
  const pending = active.run('Go to Preferences, Mode, Percent');
  await settleFast();
  feeds[0].emit('open "Preferences"\nopen "Mo');
  await settleFast();
  await plugin.poll();
  assert.deepEqual(actions,['Preferences']);
  feeds[0].emit('open "Preferences"\nopen "Mode"\nopen "Percent"\n');
  await settleFast();
  feeds[0].emit();
  await settleFast();
  assert.deepEqual(actions,['Preferences','Mode','Percent']);
  feeds[1].emit('done "verified"\n');
  assert.equal(await pending,'verified');
  assert.equal(active.metrics.longestBatch,3);
  assert.equal(active.metrics.observations,2);
  assert.equal(plugin.timers.size,0);
});

test('a live route discards the rest on an unexpected app, dialog, duplicate or stale page', async () => {
  for (const kind of ['app','dialog','duplicate','stale','late','mixed']) {
    const {session, feeds, actions, page, ui} = fastFixture();
    page.uiElements = navPanel('Menu');
    ui.clickElement = async ({text}) => {
      actions.push(text);
      if (kind === 'stale') return;
      if (kind === 'app') page.packageName = 'another';
      page.summary = 'Next';
      page.uiElements = kind === 'duplicate' ? navPanel('Next','Next') : navPanel(kind === 'dialog' ? 'Confirm' : 'Next');
    };
    const active = session();
    const pending = active.run('Menu then Next');
    await settleFast();
    feeds[0].emit('open "Menu"\n');
    await settleFast();
    if (kind === 'late') page.summary = 'Dialog';
    if (!feeds[0].closed) feeds[0].emit('open "Menu"\n' + (kind === 'mixed' ? 'click 1 2\n' : 'open "Next"\n'));
    await settleFast();
    assert.deepEqual(actions,['Menu'],kind);
    assert.equal(feeds[0].closed,true,kind);
    feeds[1].emit('ask "stopped"\n');
    assert.match(await pending,/任务暂停.*stopped/);
  }
});

test('stopping during a page transition never dispatches the queued destination', async () => {
  const {session, feeds, actions, page, ui, plugin} = fastFixture();
  page.uiElements = navPanel('Menu');
  ui.clickElement = async ({text}) => {
    actions.push(text);
    page.summary = 'Next';
    page.uiElements = navPanel('Next');
  };
  let release;
  plugin.context.Tools.System.sleep = () => new Promise(resolve => { release = resolve; });
  const active = session();
  const pending = active.run('Menu then Next');
  await settleFast();
  feeds[0].emit('open "Menu"\nopen "Next"\n');
  await settleFast();
  await active.stop();
  release();
  assert.equal(await pending,'已停止');
  assert.deepEqual(actions,['Menu']);
  assert.equal(plugin.timers.size,0);
});

test('a model cannot add an unrequested destination to a named route', async () => {
  const {session, feeds, actions, page} = fastFixture();
  page.uiElements = navPanel('Other');
  const pending = session().run('Open Menu');

  await settleFast();
  feeds[0].emit('open "Other"\n');
  await settleFast();
  assert.deepEqual(actions,[]);
  assert.match(feeds[1].request.turns[0].content, /rejected before input/);
  for (const index of [1,2,3]) {
    feeds[index].emit('open "Other"\n');
    await settleFast();
  }
  assert.match(await pending, /任务暂停.*未执行无效指令/);
  assert.deepEqual(actions,[]);
});

test('keypad presses reject clipped, off-window and hidden buttons before the first tap', async () => {
  for (const bounds of ['[1,1][2,20]', '[-1,1][20,20]', '[1,1][810,21]', '[0,0][0,0]', 'hidden']) {
    const {session, feeds, actions, page} = fastFixture();
    page.uiElements = navPanel('1','2');
    if (bounds === 'hidden') page.uiElements.children[1].properties.isVisible = false;
    else page.uiElements.children[1].bounds = bounds;
    const pending = session().run('press both');

    await settleFast();
    assert.match(feeds[0].request.turns[0].content, /ALREADY running/);
    feeds[0].emit('keys "12"\n');
    await settleFast();
    feeds[1].emit('ask "keys unavailable"\n');
    assert.match(await pending,/keys unavailable/);
    assert.deepEqual(actions,[]);
  }
});

test('window key capabilities constrain prompts, shortcuts and streamed keys', async () => {
  const {session, feeds, actions, page} = fastFixture();
  page.uiElements = {...navPanel('Return'), properties: {systemKeys: ['ENTER','TAB','ESCAPE','BACKSPACE']}};
  const pending = session().run('back');
  await settleFast();
  const prompt = feeds[0].request.turns[0].content;
  assert.match(prompt, /press ENTER\|TAB\|ESCAPE/);
  assert.match(prompt, /ENTER requires user confirmation/);
  assert.doesNotMatch(prompt, /press DOWN|press UP/);
  assert.doesNotMatch(prompt, /BACK|\{pressKeys\}/);

  feeds[0].emit('press BACK\nclick 1 2\n');
  await settleFast();
  feeds[1].emit('ask "no key"\n');
  assert.match(await pending,/no key/);
  assert.deepEqual(actions, []);
});

test('a streamed BACK ends the old frame before any speculative keys are checked', async () => {
  const {session, feeds, actions, page, ui} = fastFixture();
  page.uiElements = navPanel('Settings');
  ui.pressKey = async key => {
    actions.push(key);
    page.summary = 'Keypad';
    page.uiElements = navPanel('1','−','2','=');
  };
  const active = session();
  const pending = active.run('return and calculate');
  await settleFast();
  assert.doesNotMatch(feeds[0].request.turns[0].content,/keys "sequence"/);
  // The rejected suffix must not consume the current frame's 16-action budget.
  feeds[0].emit('press BACK\nkeys "11111111111111111"\n' + 'click 1 2\n'.repeat(20));
  await settleFast();
  assert.equal(feeds[0].closed,true);
  assert.deepEqual(actions,['BACK']);
  assert.match(feeds[1].request.turns[0].content,/keys "sequence"/);
  assert.match(feeds[1].request.turns.at(-1).content,/just returned one level/);
  feeds[1].emit('keys "1 - 2 ="\n');
  await settleFast();
  assert.equal(feeds[1].closed,true);
  feeds[2].emit('done "checked"\n');
  assert.equal(await pending,'checked');
  assert.deepEqual(actions,['BACK',[20,20],[60,20],[100,20],[140,20]]);
});

test('compact keypad commands retain per-key interruption and the expanded action budget', async () => {
  for (const kind of ['ok','moved','limit','missing']) {
    const {session, feeds, actions, page, ui} = fastFixture();
    page.uiElements = navPanel('1','2','+','=');
    const active = session();
    ui.tap = async (x,y) => {
      assert.equal(y,20);
      actions.push(['1','2','+','='][(x-20)/40]);
      if (kind === 'moved') {
        page.uiElements = navPanel('1','2','+','=');
        page.uiElements.children[2].bounds = '[0,80][40,120]';
      }
    };
    const pending = active.run('press keys');
    await settleFast();
    if (kind === 'limit' || kind === 'missing') {

      feeds[0].emit(kind === 'limit' ? 'keys "11111111111111111"\n' : 'keys "1+3="\n');
      await settleFast();
      feeds[1].emit('ask "no input"\n');
      assert.match(await pending, /no input/);
      assert.deepEqual(actions,[]);
      continue;
    }
    feeds[0].emit('keys "1+22="\n');
    await settleFast();
    if (!feeds[0].closed) feeds[0].emit();
    await settleFast();
    assert.deepEqual(actions,kind === 'ok' ? ['1','+','2','2','='] : ['1']);
    feeds[1].emit('done "read"\n');
    assert.equal(await pending,'read');
  }
});

test('live tool input invalidates queued actions and replans on the fresh screen', async () => {
  const {session, feeds, actions, ui} = fastFixture();
  const active = session();
  let release;
  ui.clickElement = async ({text}) => {
    actions.push(text);
    await new Promise(resolve => { release = resolve; });
  };
  const running = active.run('fill in the form');
  await settleFast();
  feeds[0].emit('click "A"\nclick "B"\n');
  await settleFast();
  assert.deepEqual(actions, ['A']);
  assert.equal(await active.guide('只要 A，取消 B'), true);
  assert.equal(feeds[0].closed, true);
  release();
  await settleFast();
  assert.deepEqual(actions, ['A']);
  assert.match(feeds[1].request.turns.map(item => item.content).join(), /只要 A，取消 B/);
  feeds[1].emit('done "verified"\n');
  assert.equal(await running, 'verified');
  assert.equal(await active.guide('late'), false);
});

test('registered voice input replaces a pending streamed click and verifies the corrected result', async () => {
  const {plugin, actions, feeds, ui} = fastFixture();
  const {context, hooks, load} = plugin;
  const call = payload => hooks.get('chat.voice.input')({callerPackage:'host', payload});
  const results = [];
  Object.assign(context, {
    getChatId: () => 'c',
    sendIntermediateResult() {},
    complete: result => results.push(result),
  });
  context.Tools.Models = {async listSummaries() {
    return {models:[{modelId:'vision',functions:['UI_CONTROLLER'],capabilities:{directImage:true}}]};
  }};
  const page = ui.getPageInfo;
  let release, paused = false;
  ui.getPageInfo = async () => {
    if (actions.length === 1 && !paused) {
      paused = true;
      await new Promise(resolve => { release = resolve; });
    }
    return page();
  };
  const running = load('tools').operate_ui({task:'clear then press five',window_id:'w'});
  await settleFast();
  const {id} = await call({chatId:'c'});
  assert.ok(id);
  feeds[0].emit('click "AC"\nclick "5"\n');
  await settleFast();
  assert.deepEqual(actions, ['AC']);
  assert.equal((await call({chatId:'c', id, phrase:'请点击数字七'})).accepted, true);
  assert.equal(feeds[0].closed, true);
  release();
  await settleFast();
  const turns = plain(feeds[1].request.turns);
  assert.deepEqual(turns.slice(2,-1), [
    {kind:'ASSISTANT',content:'click "AC"'},
    {kind:'USER',content:JSON.stringify({correction:'请点击数字七'})},
  ]);
  ui.clickElement = async selector => {
    assert.deepEqual(plain(selector), {resourceId:'calculator:id/digit_7', window_id:'w'});
    actions.push('7');
  };
  feeds[1].emit('tap id "calculator:id/digit_7"\n');
  await settleFast();
  feeds[1].emit();
  await settleFast();
  feeds[2].emit('done "7"\n');
  await running;
  assert.deepEqual(actions, ['AC','7']);
  assert.match(results[0].message, /禁止重做.*\n.*请点击数字七.*\n执行结果：7$/);
  assert.equal(results[0].data.result, results[0].message);
  assert.equal((await call({chatId:'c'})).id, null);
});

test('a paused corrected action reports the revision without replaying the superseded command', async () => {
  const {plugin, actions, feeds} = fastFixture();
  const {context, hooks, load} = plugin;
  const call = payload => hooks.get('chat.voice.input')({callerPackage:'host', payload});
  const results = [];
  Object.assign(context, {
    getChatId: () => 'c',
    sendIntermediateResult() {},
    complete: result => results.push(result),
  });
  context.Tools.Models = {async listSummaries() {
    return {models:[{modelId:'vision',functions:['UI_CONTROLLER'],capabilities:{directImage:true}}]};
  }};
  const running = load('tools').operate_ui({task:'press 5',window_id:'w'});
  await settleFast();
  const {id} = await call({chatId:'c'});
  assert.equal((await call({chatId:'c', id, phrase:'请点击数字七 <image_link/>'})).accepted, true);
  await settleFast();
  feeds[1].emit('tap id "digit_7" extra\n');
  await settleFast();
  for (const index of [2,3,4]) {
    feeds[index].emit('tap id "digit_7" extra\n');
    await settleFast();
  }
  await running;
  assert.equal(results[0].success, false);
  assert.equal(results[0].data.code, "UI_PAUSED");
  assert.equal(results[0].data.status, "paused");
  assert.match(results[0].message, /请点击数字七.*\n执行结果：任务暂停/);
  assert.doesNotMatch(results[0].message, /<image_link/);
  assert.deepEqual(actions, []);
  assert.equal((await call({chatId:'c'})).id, null);
});

test('a failed controller releases its window without blocking same-turn focus and input', async () => {
  const {plugin, feeds, actions} = fastFixture();
  const {context, load} = plugin;
  const results = [];
  let chatId = 'a';
  Object.assign(context, {getChatId: () => chatId, sendIntermediateResult() {}, complete: result => results.push(result)});
  context.Tools.Models = {async listSummaries() {
    return {models:[{modelId:'vision',functions:['UI_CONTROLLER'],capabilities:{directImage:true}}]};
  }};
  const tools = load('tools');
  const run = tools.operate_ui({task:'read a page',window_id:'w'});
  await settleFast();
  // A selected target must never bootstrap a second, desktop-sized overlay.
  assert.equal(plugin.commands.some(([op, request]) => op === 'open' && request.fill), false);
  const readPage = context.Tools.UI.getPageInfo;
  context.Tools.UI.getPageInfo = async () => { throw Error("Host disconnected"); };
  feeds[0].emit('click 20 40\n');
  await run;
  context.Tools.UI.getPageInfo = readPage;
  assert.equal(results.at(-1).success,false);
  assert.doesNotMatch(results.at(-1).message, /语音更新/);
  assert.deepEqual(actions,[]);
  await tools.focus_window({window_id:'w'});
  assert.equal(results.at(-1).success,true);
  await tools.tap({x:10,y:20});
  assert.equal(results.at(-1).success,true);
  chatId = 'b';
  await tools.tap({x:30,y:40});
  await plugin.finish('a');
  chatId = 'a';
  await tools.tap({x:50,y:60});
  assert.deepEqual(actions,[[10,20],[30,40],[50,60]]);
});

test('registered voice API targets only the current chat and executing tool, including serial inference', async () => {
  const {plugin, actions} = fastFixture();
  const {context, hooks, load} = plugin;
  const voice = hooks.get('chat.voice.input');
  const call = payload => voice({callerPackage: 'host', payload});
  assert.equal((await call({chatId:'c'})).id, null);
  const results = [], requests = [];
  let release;
  Object.assign(context, {
    getChatId: () => 'c',
    sendIntermediateResult() {},
    complete: result => results.push(result),
  });
  context.Tools.Models = {async listSummaries() {
    return {models:[{modelId:'text',functions:['CHAT'],capabilities:{directImage:false}}]};
  }};
  context.Tools.Chat.call = async request => {
    requests.push(request);
    if (requests.length === 1) return new Promise(resolve => { release = resolve; });
    return {text:'done "updated"'};
  };
  const tools = load('tools');
  const running = tools.operate_ui({task:'test old step',window_id:'w'});
  await settleFast();
  const {id} = await call({chatId:'c'});
  assert.ok(id);
  await assert.rejects(voice({callerPackage:'other',payload:{chatId:'c'}}), /host/);
  assert.equal((await call({chatId:'other',id,phrase:'test'})).accepted, false);
  assert.equal((await call({chatId:'c',id:'expired',phrase:'test'})).accepted, false);
  assert.equal((await call({chatId:'c',id,phrase:'改成八'})).accepted, true);
  await running;
  release({text:'click "7"'});
  await settleFast();
  assert.deepEqual(actions, []);
  assert.match(results[0].message, /改成八.*\n执行结果：updated$/);
  assert.match(requests[1].turns.map(item => item.content).join(), /改成八/);
  assert.equal((await call({chatId:'c',id,phrase:'late'})).accepted, false);
  assert.equal((await call({chatId:'c'})).id, null);
});

test('serial planner sees new text after each step, with neither screenshots nor streams', async () => {
  const { session, actions, feeds, page, ui, plugin } = fastFixture();
  ui.captureFrame = () => assert.fail('serial mode does not capture a frame');
  ui.clickElement = async ({text}) => { actions.push(text); page.summary = 'Result'; };
  const observations = [];
  plugin.context.Tools.Chat.call = async request => {
    assert.equal(request.functionType, 'CHAT');
    const input = JSON.parse(request.turns.at(-1).content.split('\n').at(-1));
    observations.push(input.elements);
    return { text: input.elements === 'Result' ? 'done "ok"' : 'click "Search"' };
  };
  assert.equal(await session(false, undefined, 'serial').run('open search'), 'ok');
  assert.deepEqual(observations, ['Search', 'Result']);
  assert.deepEqual(actions, ['Search']);
  assert.deepEqual(feeds, []);
});

test('a double press is possible without a readable display while a stalled loop is bounded', async () => {
  const { session, actions, page, ui, plugin } = fastFixture();
  ui.clickElement = async ({text}) => { actions.push(text); page.summary += text; };
  plugin.context.Tools.Chat.call = async () => ({ text: actions.length === 2 ? 'done "77"' : 'click "7"' });
  assert.equal(await session(false, undefined, 'serial').run('type 77'), '77');
  assert.deepEqual(actions, ['7', '7']);
  ui.clickElement = async ({text}) => { actions.push(text); };
  plugin.context.Tools.Chat.call = async () => ({text: 'click "8"'});
  assert.match(await session(false, undefined, 'serial').run('type 88'), /任务暂停.*没有带来变化/);
  assert.deepEqual(actions, ['7', '7', '8', '8']);
});

test('serial control uses the configured text UI model and a single explicit selector', async () => {
  const { session, actions, page, ui, plugin } = fastFixture();
  plugin.context.Tools.Models = {async listSummaries() {return {models:[
    {modelId:'chat', functions:['CHAT'], capabilities:{directImage:true}},
    {modelId:'text', functions:['UI_CONTROLLER'], capabilities:{directImage:false}},
  ]};}};
  const mode = await plugin.load('freefall').automationMode();
  assert.equal(mode.model, 'text');
  assert.equal(mode.mode, 'serial');
  plugin.context.Tools.Chat.call = async request => {
    assert.equal(request.functionType, 'UI_CONTROLLER');
    assert.match(request.turns[0].content, /click id "resourceId"/);
    return {text: actions.length ? 'done "7"' : 'click id "calc:id/digit_7"'};
  };
  ui.clickElement = async selector => { actions.push(plain(selector)); page.summary = '7'; };
  assert.equal(await session(false, undefined, mode.mode, mode.role).run('press seven'), '7');
  assert.deepEqual(actions, [{ resourceId: 'calc:id/digit_7', window_id:'w' }]);
});

test('serial mode rejects multiple commands and never applies an answer after stop', async () => {
  const { session, actions, plugin } = fastFixture();
  plugin.context.Tools.Chat.call = async () => ({text: 'click "Search"\npress BACK'});
  assert.match(await session(false, undefined, 'serial').run('test'), /任务暂停.*无效指令/);
  let release;
  plugin.context.Tools.Chat.call = () => new Promise(resolve => { release = resolve; });
  const active = session(false, undefined, 'serial');
  const pending = active.run('test');
  await settleFast();
  await active.stop();
  assert.equal(await pending, '已停止');
  release({text: 'click "Search"'});
  await settleFast();
  assert.deepEqual(actions, []);
});

test('stream guard commits each complete line once and rejects conflicting rewrites', () => {
  const { LineStream } = fastFixture();
  const lines = new LineStream(), output = [];
  const emit = line => output.push(line);
  lines.update('click 2', emit);
  lines.update('click 20 40\nty', emit);
  lines.update('click 20 40\nty', emit);
  assert.deepEqual(output, ['click 20 40']);
  assert.throws(() => lines.update('click 1 2\n', emit), /改写/);
  lines.update('click 20 40\ntype "hi"', emit);
  lines.finish(emit);
  assert.deepEqual(output, ['click 20 40', 'type "hi"']);
});

test('first click precedes stream end, scaled input stays ordered, and completion uses the next screen', async () => {
  const { session, actions, feeds, ui, plugin } = fastFixture();
  let release;
  ui.tap = (x,y) => { actions.push([x,y]); return new Promise(done => { release = done; }); };
  const run = session().run('search for a term');
  await settleFast();
  feeds[0].emit('click 30 40\nty');
  await settleFast();
  assert.deepEqual(actions, [[60,80]]);
  feeds[0].emit('click 30 40\ntype "example"\n');
  await settleFast();
  assert.equal(actions.length, 1);
  release();
  await settleFast();
  assert.deepEqual(actions, [[60,80], 'example']);
  feeds[0].emit();
  await settleFast();
  feeds[1].emit('done "found"\n');
  assert.equal(await run, 'found');
  assert.ok(feeds.every(feed => feed.closed));
  assert.equal(plugin.timers.size, 0);
});

test('streamed clicks publish native coordinates and source dimensions without extra captures', async () => {
  const { session, feeds, ui, plugin } = fastFixture();
  plugin.context.getChatId = () => 'fast';
  await plugin.begin('fast');
  ui.tap = async (x,y) => ({coordinates: [x,y]});
  const run = session().run('select first item');
  await settleFast();
  feeds[0].emit('click 30 40\n');
  await settleFast();
  assert.deepEqual(plugin.commands.filter(c => c[3]).map(c => c[3].cursor), [
    {sequence: 1, x: 60, y: 80, sourceWidth: 800, sourceHeight: 400},
  ]);
  feeds[0].emit();
  await settleFast();
  feeds[1].emit('done "selected"\n');
  assert.equal(await run, 'selected');
  await plugin.complete('fast');
});

test('Flash uses the same relative click, cursor, drag and verification across source geometries', async () => {
  for (const [width,height,sourceWidth,sourceHeight] of [
    [504,896,1080,1920], [896,504,1600,900], [896,660,1152,848],
  ]) {
    const {session, feeds, ui, plugin, frame, actions, page} = fastFixture();
    Object.assign(frame,{width,height,sourceWidth,sourceHeight});
    page.summary = 'Button "[0,0][42,42]" [0,0][' + sourceWidth + ',' + sourceHeight + '] clickable';
    plugin.context.getChatId = () => 'fast';
    await plugin.begin('fast');
    ui.tap = async (x,y) => {
      actions.push([x,y]);
      frame.luma[18 * 32 + 8] += 9;
      return {coordinates: [x,y]};
    };
    ui.swipe = async (...args) => {actions.push(args);};
    const active = session(false, undefined, 'fast', 'UI_CONTROLLER', 'deepseek-flash');
    const run = active.run('select and move');
    await settleFast();
    const first = feeds[0].request.turns;
    assert.match(first[0].content, /0 to 1000/);
    assert.doesNotMatch(first[0].content, /NEVER normalized|\{coordinates\}/);
    assert.match(first.at(-1).content, /\[0,0\]\[42,42\].*\[0,0\]\[1000,1000\]/);
    feeds[0].emit('click 250 750\nwait 200\n');
    await settleFast();
    feeds[0].emit();
    await settleFast();
    const x = sourceWidth / 4, y = sourceHeight * 3 / 4;
    assert.deepEqual(actions,[[x,y]]);
    assert.match(feeds[1].request.turns.at(-1).content, /\[250,750\][\s\S]*changed regions.*\[266,771\]/);
    feeds[1].emit('drag 250 750 750 250\n');
    await settleFast();
    feeds[1].emit();
    await settleFast();
    feeds[2].emit('done "checked"\n');
    assert.equal(await run, 'checked');
    assert.deepEqual(actions[1],[x,y,3*x,y/3,260,'w']);
    const cursors = plugin.commands.filter(c => c[3]).map(c => c[3].cursor);
    assert.equal(cursors.length,2);
    assert.deepEqual(cursors.map(c => [c.x,c.y,c.sourceWidth,c.sourceHeight]), [[x,y,sourceWidth,sourceHeight],[x,y,sourceWidth,sourceHeight]]);
    assert.deepEqual([cursors[1].endX,cursors[1].endY],[3*x,y/3]);
    await plugin.complete('fast');
  }
});

test('Flash accepts the grid boundaries but rejects out-of-bounds input before dispatch', async () => {
  for (const line of ['click 1001 0','drag 500 500 0 1001']) {
    const {session,feeds,actions} = fastFixture();
    const run = session(false, undefined, 'fast', 'UI_CONTROLLER', 'deepseek/deepseek-flash').run('pick');
    await settleFast();
    feeds[0].emit(line+'\n');
  await settleFast();
  feeds[1].emit('ask "outside"\n');
  assert.match(await run,/outside/);
    assert.deepEqual(actions,[]);
  }
  const {session,feeds,actions} = fastFixture();
  const run = session(false, undefined, 'fast', 'UI_CONTROLLER', 'deepseek-flash').run('pick');
  await settleFast();
  feeds[0].emit('click 0 0\nclick 1000 1000\n');
  await settleFast();
  assert.deepEqual(actions,[[0,0],[798,398]]);
  feeds[1].emit('done "checked"\n');
  await run;
});

test('a full keypad sequence stays in one turn and the next frame verifies without replay', async () => {
  const {session, feeds, actions, ui} = fastFixture();
  let num = 0;
  const capture = ui.captureFrame;
  ui.captureFrame = async full => {
    const frame = await capture(full);
    if (full) frame.imageLink = '<link type="image" id="frame-' + (++num) + '"></link>';
    return frame;
  };
  const labels = ['AC', '6', '8', '0', '−', '1', '5', '%', '+', '1', '2', '='];
  const plan = labels.map(key => 'click "' + key + '"').join('\n');
  const pending = session().run('clear and calculate');
  await settleFast();
  feeds[0].emit(plan + '\n');
  await settleFast();
  feeds[0].emit();
  await settleFast();
  assert.deepEqual(actions, labels);
  const turns = plain(feeds[1].request.turns);
  assert.deepEqual(turns.map(turn => turn.kind), ['SYSTEM', 'USER', 'ASSISTANT', 'USER']);
  assert.equal(turns[2].content, plan);
  assert.match(turns[3].content, /AFTER your executed commands/);
  assert.match(turns[3].content, /frame-2/);
  assert.doesNotMatch(turns[3].content, /clear and calculate|frame-1/);
  feeds[1].emit('done "590"\n');
  assert.equal(await pending, '590');
  assert.deepEqual(actions, labels);
});

test('visual clicks compare the previous frame and limit a batch to one pair', async () => {
  const {session, feeds, frame, ui, actions} = fastFixture();
  const capture = ui.captureFrame;
  let index = 0;
  ui.captureFrame = async full => {
    const next = await capture(full);
    if (full) next.imageLink = '<link type="image" id="shot-' + ++index + '"></link>';
    return next;
  };
  ui.tap = async (x, y) => {
    actions.push([x,y]);
    frame.luma[4 * 32 + 2] += 8;
  };
  const run = session().run('move a token');
  await settleFast();
  feeds[0].emit('click 30 36\nclick 45 36\nclick 48 39\n');
  await settleFast();
  assert.deepEqual(actions, [[60,72], [90,72]]);
  assert.match(feeds[1].request.turns.at(-1).content, /shot-1[\s\S]*changed regions[\s\S]*shot-2/);
  feeds[1].emit('done "moved"\n');
  assert.equal(await run, 'moved');
});

test('a wait between visual clicks keeps both frames and cannot mask failed input', async () => {
  const {session, feeds, actions, ui} = fastFixture();
  const active = session();
  let index = 0;
  const capture = ui.captureFrame;
  ui.captureFrame = async full => {
    const next = await capture(full);
    if (full) next.imageLink = '<link type="image" id="frame-' + ++index + '"></link>';
    return next;
  };
  const pending = active.run('move an item');
  await settleFast();
  feeds[0].emit('click 30 20\nwait 300\nclick 45 20\n');
  await settleFast();
  assert.deepEqual(actions, [[60,40],[90,40]]);
  assert.match(feeds[1].request.turns.at(-1).content, /frame-1[\s\S]*No clear change[\s\S]*frame-2/);
  feeds[1].emit('click 31 20\nwait 300\n');
  await settleFast();
  feeds[1].emit();
  await settleFast();
  assert.match(feeds[2].request.turns.at(-1).content,/no visible effect twice/);
  feeds[2].emit('ask "unable to verify"\n');
  assert.match(await pending,/unable to verify/);
  assert.equal(active.metrics.actions, 3);
  assert.equal(active.metrics.waits, 2);
  assert.equal(active.metrics.longestBatch, 2);
  assert.equal(active.metrics.visualChecks, 2);
  assert.equal(feeds.length, 3);
});

test('a wait alone rechecks the original click once the UI responds without adding a miss', async () => {
  const {session, feeds, frame, actions} = fastFixture();
  const active = session();
  const run = active.run('select item');
  await settleFast();
  feeds[0].emit('click 30 36\nwait 300\n');
  await settleFast();
  feeds[0].emit();
  await settleFast();
  assert.match(feeds[1].request.turns.at(-1).content, /No clear change/);
  feeds[1].emit('wait 200\n');
  await settleFast();
  feeds[1].emit();
  await settleFast();
  assert.match(feeds[2].request.turns.at(-1).content, /No clear change/);
  frame.luma[4 * 32 + 2] += 8;
  feeds[2].emit('wait 100\n');
  await settleFast();
  feeds[2].emit();
  await settleFast();
  assert.match(feeds[3].request.turns.at(-1).content, /changed regions/);
  feeds[3].emit('done "verified"\n');
  assert.equal(await run, 'verified');
  assert.deepEqual(actions, [[60,72]]);
  assert.equal(active.metrics.actions, 1);
  assert.equal(active.metrics.waits, 3);
});

test('changing coordinates does not bypass the limit on unresponsive targets', async () => {
  const {session, feeds, actions} = fastFixture();
  const pending = session().run('select token');
  await settleFast();
  feeds[0].emit('click 30 20\nclick 45 20\n');
  await settleFast();
  assert.match(feeds[1].request.turns.at(-1).content, /No clear change/);
  feeds[1].emit('click 31 20\nclick 46 20\n');
  await settleFast();
  feeds[2].emit('click 32 22\n');
  await settleFast();
  feeds[3].emit('ask "unclear"\n');
  assert.match(await pending, /任务暂停.*unclear/);
  assert.equal(actions.length, 4);
  assert.equal(feeds.length, 4);
});

test('frame change before first input discards only the old plan and reobserves', async () => {
  const { session, actions, feeds, frame, plugin } = fastFixture();
  const run = session().run('read an item');
  await settleFast();
  frame.luma.fill(180);
  await plugin.poll();
  assert.equal(feeds[0].closed, true);
  assert.equal(feeds.length, 2);
  assert.equal(actions.length, 0);
  feeds[1].emit('done "fresh"\n');
  assert.equal(await run, 'fresh');
  assert.equal(plugin.timers.size, 0);
});

test('a changed first page drops queued input and requests fresh coordinates on the same window', async () => {
  const { session, actions, feeds, page } = fastFixture();
  const active = session();
  const run = active.run('pick an item');
  await settleFast();
  page.summary = 'Updated list';
  feeds[0].emit('click 1 2\ntype "stale"\n');
  await settleFast();
  assert.deepEqual(actions, []);
  assert.equal(active.metrics.interruptions, 1);
  assert.deepEqual(plain(active.metrics.interruptionReasons), {page:1});
  assert.match(feeds[1].request.turns.at(-1).content, /Updated list/);
  feeds[1].emit('click 20 30\n');
  await settleFast();
  assert.deepEqual(actions, [[40, 60]]);
  await active.stop();
  assert.equal(await run, '已停止');
});

test('serial reobserves changed content but both modes stop on a window switch', async () => {
  for (const mode of ['serial', 'fast']) {
    const { session, actions, feeds, plugin, page } = fastFixture();
    let calls = 0;
    plugin.context.Tools.Chat.call = async () => {
      if (++calls === 1) page.summary = 'New page';
      else page.windowId = 'other';
      return { text: 'click "Search"' };
    };
    const run = session(false, undefined, mode).run('open search');

    if (mode === 'fast') {
      await settleFast();
      page.windowId = 'other';
      feeds[0].emit('click 1 2\n');
    }
    assert.match(await run, /任务暂停.*操作窗口已切换/);
    if (mode === 'serial') assert.equal(calls, 2);
    assert.deepEqual(actions, []);
  }
});

test('desktop static readouts allow live ID taps until they cover a control or it moves', async () => {
  for (const change of ['value', 'overlap', 'moved', 'label']) {
    const {session, actions, feeds, page, ui} = fastFixture();
    /** Keeps one native button below a resizing text label. */
    function render() {
      const changed = actions.length > 0;
      page.summary = String(actions.length);
      page.uiElements = {children: [
        {resourceId:'expression', properties:{isStaticText:true,isOffscreen:changed}, text:'expression',
          bounds:changed ? undefined : '[0,0][80,10]',children:[]},
        {resourceId:'value', properties:{isStaticText:true}, isClickable:true, text:page.summary,
          children:[{resourceId:'viewport', text:page.summary, bounds:'[0,10][80,32]', children:[
            {resourceId:'inner', text:page.summary, properties:{isStaticText:true}, bounds:'[0,10][40,32]', children:[]},
          ]}],bounds:changed && change === 'overlap' ? '[0,10][80,80]' : '[0,10][80,32]'},
        {resourceId:'next', isClickable:true, properties:{isEnabled:true}, text:'Next',
          children:[{resourceId:'caption',properties:{isStaticText:true},bounds:'[0,40][40,80]',
            text:changed && change === 'label' ? 'Cancel' : 'Next',children:[]}],
          bounds:changed && change === 'moved' ? '[40,40][80,80]' : '[0,40][40,80]'},
      ]};
    }
    render();
    ui.tap = async (x,y) => { actions.push([x,y]); render(); };
    ui.clickElement = async () => assert.fail('unexpected second selector traversal');
    const pending = session().run('press Next twice');
    await settleFast();
    feeds[0].emit('click id "next"\nclick id "next"\n');
    await settleFast();
    if (!feeds[0].closed) feeds[0].emit();
    await settleFast();
    assert.deepEqual(actions, change === 'value' ? [[20,60],[20,60]] : [[20,60]]);
    feeds[1].emit('done "checked"\n');
    assert.equal(await pending, 'checked');
  }
});

test('repeated input shares the active window indicator refresh loop', async () => {
  let queries = 0;
  const plugin = indicatorRuntime({nativeWindows:[nativeWindow('doc')], onQuery() { queries++; }});
  await plugin.begin('chat', 'doc');
  for (const tool of ['tap','get_page_info','press_key']) await plugin.tool(tool, 'chat');
  assert.equal(queries, 1);
  await plugin.poll();
  assert.equal(queries, 2);
  await plugin.complete('chat');
});

test('a static readout can change between clicks while a changed button invalidates the queue', async () => {
  for (const change of [false, true]) {
    const { session, actions, feeds, ui, page, events } = fastFixture();
    const tree = text => ({children: [
      {isClickable:false, text, children:[]},
      {isClickable:true, text:'7', bounds:'[0,0][40,40]', children:[]},
      {isClickable:true, text:change && text ? 'Cancel' : '8', bounds:'[40,0][80,40]', children:[]},
    ]});
    page.uiElements = tree('');
    ui.clickElement = async ({text}) => {
      actions.push(text);
      page.summary = actions.join('');
      page.uiElements = tree(page.summary);
    };
    const pending = session().run('press digits');
    await settleFast();
    feeds[0].emit('click "7"\nclick "8"\n');
    await settleFast();
    if (!feeds[0].closed) feeds[0].emit();
    await settleFast();
    assert.deepEqual(actions, change ? ['7'] : ['7','8']);
    assert.equal(events.includes('click "8"'), !change);
    feeds[1].emit('done "verified"\n');
    assert.equal(await pending, 'verified');
  }
});

test('streamed keypad input survives visual readout churn during and between host clicks', async () => {
  const {session, actions, feeds, frame, plugin, page, ui, events} = fastFixture();
  const values = ['6','8','0','−','1','5','%','+','1','2','='];
  const keys = [...new Set(values)];
  /** Models a fixed set of buttons below a readout that gains and loses nodes. */
  function render() {
    page.summary = actions.join('');
    page.uiElements = {isClickable:false,children:[
      ...(actions.length % 2 ? [{isClickable:false, text:page.summary, children:[]}] : []),
      // Android can switch from null to an empty string while drawing the value itself.
      {isClickable:true,resourceId:'formula',text:actions.length ? '' : null,bounds:actions.length % 2 ? '[0,30][40,45]' : '[0,30][40,55]',
        properties:{isEditable:true},children:[]},
      {isClickable:false,resourceId:'result',text:actions.length >= 4 ? '' : null,bounds:actions.length % 2 ? '[0,45][40,80]' : '[0,55][40,80]',
        properties:{isEditable:true},children:[]},
      ...keys.map((text,i) => ({
        text, isClickable:false, resourceId:'k'+i, bounds:'['+i+',0]['+(i+1)+',20]',
        properties:{isEnabled:true,isFocused:text === actions.at(-1)}, children:[],
      })),
    ]};
    frame.luma.fill(actions.length % 2 ? 157 : 80, 0, 40);
  }
  render();
  let release;
  ui.clickElement = async ({text}) => {
    actions.push(text);
    render();
    if (actions.length === 1) await new Promise(resolve => { release = resolve; });
  };
  const active = session();
  const pending = active.run('enter the sequence');
  await settleFast();
  let stream = '';
  for (const [index, value] of values.entries()) {
    stream += 'click "' + value + '"\n';
    feeds[0].emit(stream);
    await settleFast();
    await plugin.poll();
    if (!index) { release(); await settleFast(); }
    assert.equal(feeds[0].closed, false);
    assert.deepEqual(actions,values.slice(0,index+1));
  }
  feeds[0].emit();
  await settleFast();
  feeds[1].emit('done "590"\n');
  assert.equal(await pending,'590');
  assert.deepEqual(plain(active.metrics), {observations:2,actions:11,waits:0,visualChecks:0,longestBatch:11,interruptions:0,interruptionReasons:{}});
  assert.equal(events.includes('界面变化，重新观察'), false);
});

test('queued IDs require a unique visible target even before the next frame sample', async () => {
  for (const kind of ['stable', 'hidden', 'missing', 'ambiguous', 'disabled', 'offscreen', 'covered']) {
    const {session, actions, feeds, page, ui} = fastFixture();
    const key = id => ({resourceId:id, isClickable:false, bounds:'[1,1][8,8]', properties:{}, children:[]});
    const panel = () => ({children:[key('a'),key('b'),
      {isClickable:true,resourceId:'display',properties:{isEditable:true},bounds:'[0,10][40,20]',children:[]},
    ]});
    page.uiElements = panel();
    ui.clickElement = async ({resourceId}) => {
      actions.push(resourceId);
      page.uiElements = panel();
      const nodes = page.uiElements.children;
      if (kind === 'hidden') nodes[1].properties.isVisible = false;
      if (kind === 'missing') nodes.splice(1, 1);
      if (kind === 'covered') nodes[2].bounds = '[0,0][40,20]';
      if (kind === 'ambiguous') nodes.push(key('b'));
      if (kind === 'disabled') nodes[1].properties.isEnabled = false;
      if (kind === 'offscreen') nodes[1].properties.isOffscreen = true;
    };
    const active = session();
    const pending = active.run('press both keys');
    await settleFast();
    feeds[0].emit('click id "a"\nclick id "b"\n');
    await settleFast();
    if (!feeds[0].closed) feeds[0].emit();
    await settleFast();
    assert.deepEqual(actions, kind === 'stable' ? ['a','b'] : ['a'], kind);
    feeds[1].emit('done "checked"\n');
    assert.equal(await pending, 'checked');
  }
});

test('the visual monitor tolerates twenty percent local churn after input before interrupting', async () => {
  const {session, actions, feeds, frame, plugin} = fastFixture();
  const active = session();
  const pending = active.run('select a point');
  await settleFast();
  feeds[0].emit('click 200 100\n');
  await settleFast();
  frame.luma.fill(220, 0, 153);
  await plugin.poll();
  assert.equal(feeds[0].closed, false);
  frame.luma[153] = 220;
  await plugin.poll();
  assert.equal(feeds[0].closed, true);
  assert.deepEqual(actions, [[400, 200]]);
  feeds[1].emit('ask "changed"\n');
  assert.match(await pending, /任务暂停.*changed/);
  assert.equal(active.metrics.interruptions, 1);
});

test('the visual monitor still invalidates replaced controls, large overlays and queued coordinates', async () => {
  for (const kind of ['disabled','hidden','overlay','coordinate','moved','duplicate']) {
    const {session, actions, feeds, frame, plugin, page} = fastFixture();
    const node = text => ({isClickable:false,resourceId:'pad_'+text,text,bounds:'[0,0][8,8]',properties:{isEnabled:true},children:[]});
    const controls = () => ({isClickable:false,children:[node('X'),node('Y')]});
    page.uiElements = controls();
    const active = session();
    const pending = active.run('select two keys');
    await settleFast();
    feeds[0].emit('click "X"\n');
    await settleFast();
    page.uiElements = controls();
    if (kind === 'disabled') page.uiElements.children[1].properties.isEnabled = false;
    if (kind === 'hidden') page.uiElements.children[1].properties.isVisible = false;
    if (kind === 'moved') page.uiElements.children[1].bounds = '[9,0][17,8]';
    if (kind === 'duplicate') page.uiElements.children.push(node('Y'));
    frame.luma.fill(220,0,kind === 'overlay' ? 220 : 160);
    if (kind === 'coordinate') {
      feeds[0].emit('click "X"\nclick 4 4\n');
      await settleFast();
    }
    await plugin.poll();
    assert.equal(feeds[0].closed,true,kind);
    assert.deepEqual(actions,['X']);
    feeds[1].emit('ask "changed"\n');
    assert.match(await pending,/任务暂停.*changed/);
    assert.equal(active.metrics.interruptions,1);
  }
});

test('a launched surface waits for content before the first semantic read', async () => {
  const {session, feeds, actions, frame, ui, plugin} = fastFixture();
  let ticks = 0;
  plugin.context.Tools.System.sleep = async () => {
    if (++ticks === 2) frame.luma[0] = 160;
  };
  const read = ui.getPageInfo;
  ui.getPageInfo = async () => {
    assert.equal(ticks, 2);
    return read();
  };
  const pending = session().run('read a launched window', true);
  await settleFast();
  feeds[0].emit('done "ready"\n');
  assert.equal(await pending, 'ready');
  assert.deepEqual(actions, []);
});

test('multi-frame navigation is observed inside one run and cancels stale clicks without replay', async () => {
  const {session, actions, feeds, frame, page, plugin, ui} = fastFixture();
  const click = ui.clickElement;
  ui.clickElement = async selector => {
    await click(selector);
    page.activityName = 'Settings';
    page.summary = 'Percent';
  };
  const pending = session().run('open settings and change the mode');
  await settleFast();
  feeds[0].emit('click "Settings"\nclick "Old"\n');
  await settleFast();
  assert.equal(feeds[0].closed, true);
  for (const [turn, color] of [[1, 150], [2, 220]]) {
    frame.luma.fill(color);
    await plugin.poll();
    await settleFast();
    assert.equal(feeds[turn].closed, true);
    assert.deepEqual(actions, ['Settings']);
  }
  assert.match(feeds[3].request.turns.at(-1).content, /Percent/);
  feeds[3].emit('click "Percent"\n');
  await settleFast();
  feeds[3].emit();
  await settleFast();
  feeds[4].emit('done "verified"\n');
  assert.equal(await pending, 'verified');
  assert.deepEqual(actions, ['Settings','Percent']);
  assert.equal(plugin.timers.size, 0);
});

test('stopping during a launch cancels observation before inference or input', async () => {
  const {session, plugin, feeds, actions} = fastFixture();
  const active = session();
  let release;
  plugin.context.Tools.System.sleep = () => new Promise(resolve => { release = resolve; });
  const pending = active.run('edit an item', true);
  await settleFast();
  await active.stop();
  release();
  assert.equal(await pending, '已停止');
  assert.deepEqual(feeds, []);
  assert.deepEqual(actions, []);
});

test('a transition completing during the next observation invalidates that frame exactly once', async () => {
  const {session, actions, feeds, frame, plugin} = fastFixture();
  const run = session().run('open and verify');
  await settleFast();
  feeds[0].emit('click "Search"\n');
  await settleFast();
  feeds[0].emit();
  await settleFast();
  frame.luma.fill(160);
  await plugin.poll();
  assert.equal(feeds[1].closed, true);
  assert.deepEqual(actions, ['Search']);
  feeds[2].emit('done "shown"\n');
  assert.equal(await run, 'shown');
});

test('intervening dialog discards queued text and forces a fresh plan', async () => {
  const { session, actions, feeds, page, ui } = fastFixture();
  ui.tap = async () => { actions.push('tap'); page.summary = 'Dialog'; };
  const run = session().run('edit a field');
  await settleFast();
  feeds[0].emit('click 1 2\ntype "stale"\n');
  await settleFast();
  assert.equal(feeds[0].closed, true);
  assert.deepEqual(actions, ['tap']);
  feeds[1].emit('ask "dialog appeared"\n');
  assert.match(await run,/任务暂停.*dialog appeared/);
});

test('stop interrupts a pending pull and invalidates a queued action', async () => {
  const { session, actions, feeds, ui } = fastFixture();
  let release;
  ui.tap = () => new Promise(resolve => { release = resolve; });
  const active = session();
  const run = active.run('open a field');
  await settleFast();
  feeds[0].emit('click 1 2\ntype "later"\n');
  await settleFast();
  await active.stop();
  release();
  assert.equal(await run, '已停止');
  assert.equal(feeds[0].closed, true);
  assert.deepEqual(actions, []);
});

test('instant actions, dry run, confirmation denial and invalid commands issue no unintended input', async () => {
  const { session, actions, feeds, ui } = fastFixture();
  const capture = ui.captureFrame;
  ui.captureFrame = () => assert.fail('direct labels and keys never request a screenshot');
  await session(true).run('点击搜索');
  await session(false, async () => false).run('回车');
  assert.deepEqual(actions, []);
  await session().run('点击搜索');
  assert.deepEqual(actions, ['搜索']);
  assert.equal(feeds.length, 0);
  ui.captureFrame = capture;
  const run = session().run('read an item');
  await settleFast();
  feeds[0].emit('click 400 12\n');
  await settleFast();
  feeds[1].emit('ask "outside"\n');
  assert.match(await run,/outside/);
  assert.deepEqual(actions, ['搜索']);
});

test('the selected UI controller determines the automation mode', async () => {
  for (const directImage of [true, false]) {
    const { context, load } = indicatorRuntime();
    context.Tools.Models = { async listSummaries() { return {models:[
      {modelId:'unused', capabilities:{directImage:true}},
      {modelId:'bound', functions:['CHAT','UI_CONTROLLER'], capabilities:{directImage}},
    ]}; } };
    const mode = await load('freefall').automationMode();
    assert.equal(mode.model, 'bound');
    assert.equal(mode.mode, directImage ? 'fast' : 'serial');
  }
});

test('main chat operates only the explicitly selected window with the configured text model', async () => {
  const calls = [];
  const existing = {...nativeWindow('existing'),packageName:'example.calc'};
  const windows = [existing];
  const {tools, results} = runtime({
    Models: {async listSummaries() {return {models:[{modelId:'text',functions:['CHAT'],capabilities:{directImage:false}}]};}},
    System: {async sleep() {}, async startApp(packageName) { windows.push({...nativeWindow('new'), packageName}); return {success:true}; }},
    UI: {
      async listWindows() {return {windows};},
      async focusWindow(id) {calls.push(id);},
      async getPageInfo() {return {scope:'window',windowId:'new',summary:'7'};},
      async clickElement({text}) {calls.push(text);},
    },
    Chat: {async call() {return {text:calls.length===1 ? 'click "7"' : 'done "ok"'};}},
  },undefined,{chatId:'test',async ipc() {}});
  await tools.operate_ui({task:'enter 7',window_id:'new'});
  assert.deepEqual(calls,['new','7']); // The chat owns the preview until completion.
  assert.equal(results[0].message,'ok');
  assert.equal(results[0].data.mode,'serial');
});

test('a cold main module registers IPC without replaying the registration entry point', async () => {
  // Production activation captures registerToolPkg in a temporary engine; the
  // runtime IPC entry loads main.js but never calls registerToolPkg again.
  const plugin = indicatorRuntime({ register: false });
  assert.equal(plugin.routes.size, 0);
  await plugin.complete('chat');
  await plugin.begin('chat');
  await plugin.complete('chat');
  assert.deepEqual(plugin.commands.map(([command]) => command), ['open', 'close']);
});

test('sandbox tools reach cold main IPC before provider calls and complete closes the overlay', async () => {
  const plugin = indicatorRuntime({ register: false });
  const calls = [];
  const instance = runtime({ UI: {
    async listWindows() { calls.push('list'); return { windows: [] }; },
    async getPageInfo() { calls.push('tree'); return { summary: 'test' }; },
    async screenshot() { calls.push('capture'); return '/test.png'; },
  }, Media: { async registerFromPath() { return { link: 'image:test' }; } } },
  undefined, { chatId: 'chat' });
  installIpc(instance.context, 'sandbox', async (owner, caller, target, kind, channel, payload) => {
    assert.equal(owner, manifest.toolpkg_id);
    assert.equal(kind, 'main');
    try {
      const value = await plugin.context.__operitInvokeToolPkgIpcLocal(channel, payload, caller);
      return { success: true, value };
    } catch (error) { return { success: false, message: error.message }; }
  });
  await instance.tools.list_windows({});
  assert.deepEqual(plugin.commands, []);
  await instance.tools.get_page_info({});
  await instance.tools.get_page_screenshot_image({});
  await instance.tools.complete_ui_operation({});
  assert.deepEqual(calls, ['list', 'tree', 'capture']);
  assert.ok(instance.results.every(result => result.success), JSON.stringify(instance.results));
  assert.deepEqual(plugin.commands.map(([command]) => command), ['open', 'close']);
});

test('the input menu toggles the shared UI tools without disabling their container', async () => {
  const { context, hooks } = indicatorRuntime();
  let enabled = true;
  context.getLang = () => 'en';
  context.Tools.Models = { async listSummaries() { return { models: [
    { modelId: 'chat', functions: ['CHAT'], capabilities: { directImage: true } },
  ] }; } };
  context.Tools.SoftwareSettings = {
    async exec(args) {
      if (args[2] === 'show') {
        assert.deepEqual(plain(args), ['--json', 'package', 'show', manifest.toolpkg_id]);
        return JSON.stringify({ subpackages: [{ subpackageId: metadata.name, packageName: metadata.name, enabled }] });
      }
      assert.deepEqual(plain(args), ['--json', 'package', enabled ? 'disable' : 'enable', metadata.name]);
      enabled = !enabled;
      return JSON.stringify({ enabled });
    },
  };
  const menu = hooks.get('input_menu');
  const { toggles: [toggle] } = await menu({ eventPayload: { action: 'create' } });
  assert.equal(toggle.title, 'UI Automation');
  assert.equal(toggle.description, 'Standard mode · Windows: 0');
  assert.equal(toggle.refreshOnRead, true);
  assert.equal(toggle.isChecked, true);
  for (const expected of [false, true]) {
    await menu({ eventPayload: { action: 'toggle', toggleId: toggle.id } });
    const state = await menu({ eventPayload: { action: 'create' } });
    assert.equal(state.toggles[0].isChecked, expected);
  }
  context.getLang = () => 'zh-CN';
  context.Tools.Models.listSummaries = async () => ({ models: [
    { modelId: 'vision', functions: ['UI_CONTROLLER'], capabilities: { directImage: true } },
  ] });
  for (const [virtualDisplay, text] of [['available', '虚拟屏可用'], ['open', '虚拟屏已打开'], ['selected', '正在使用虚拟屏'], ['unavailable', '仅主屏幕'], ['needsOverlay', '虚拟屏需悬浮窗权限']]) {
    context.Tools.UI.listWindows = async () => ({ windows: [], virtualDisplay });
    const state = await menu({ eventPayload: { action: 'create' } });
    assert.equal(state.toggles[0].description, '快速模式 · ' + text);
  }
  context.Tools.UI.listWindows = async () => { throw Error('No permission'); };
  const denied = await menu({ eventPayload: { action: 'create' } });
  assert.equal(denied.toggles[0].description, '快速模式 · 无法访问界面');
});

test('only the automation indicator is registered and follows foreground changes', async () => {
  const plugin = indicatorRuntime();
  assert.deepEqual([...plugin.routes.keys()], ['indicator']);
  assert.equal(plugin.navigation.size, 0);
  await plugin.tool('elsewhere:tap', 'unrelated');
  await plugin.tool('tap', 'blocked', 'tool_call_requested');
  await plugin.tool('tap', undefined);
  assert.deepEqual(plugin.commands, []);
  await plugin.begin('first');
  assert.deepEqual(plugin.commands, [['open', {
    id: 'automation-activity', route: plugin.routes.get('indicator').route, fill: true,
    options: { clickThrough: true, focusable: false },
  }]]);
  await plugin.app('foreground');
  await plugin.app('background');
  await plugin.app('foreground');
  await plugin.tool('get_page_info', 'second');
  await plugin.complete('first');
  assert.equal(plugin.commands.length, 1);
  await plugin.complete('second');
  assert.deepEqual(plugin.commands.at(-1), ['close', 'automation-activity']);
  await plugin.complete('second');
  assert.equal(plugin.commands.length, 2);
  assert.deepEqual([...plugin.windows.keys()], ['other-surface']);
  await plugin.begin('first');
  await plugin.finish('first');
  assert.deepEqual(plugin.commands.map(([command]) => command), ['open', 'close', 'open', 'close']);
});

test('application scope follows visibility and termination cleans up even without explicit completion', async () => {
  const local = indicatorRuntime({ scope: 'application' });
  await local.app('background');
  await local.begin('chat');
  assert.deepEqual(local.commands, []);
  await local.app('foreground');
  await local.app('background');
  await local.app('foreground');
  await local.app('terminate');
  assert.deepEqual(local.commands.map(([command]) => command), ['open', 'close', 'open', 'close']);
  await local.app('foreground');
  assert.equal(local.commands.length, 4);

  for (const options of [{ permissionGranted: false }, { scope: 'unsupported' }]) {
    const denied = indicatorRuntime(options);
    await denied.begin('chat');
    await denied.complete('chat');
    assert.deepEqual(denied.commands, []);
  }
});

test('concurrent starts and completions serialize host operations and permit later automation', async () => {
  const plugin = indicatorRuntime();
  await Promise.all([plugin.begin('first'), plugin.begin('second'), plugin.begin('first')]);
  assert.equal(plugin.commands.length, 1);
  await Promise.all([plugin.complete('first'), plugin.complete('second')]);
  assert.equal(plugin.commands.length, 2);
  await plugin.begin('first');
  await plugin.app('terminate');
  assert.deepEqual(plugin.commands.map(([command]) => command), ['open', 'close', 'open', 'close']);
});

test('packaged tools await the overlay before input and completion reaches its owning main runtime', async () => {
  const plugin = indicatorRuntime();
  const calls = [];
  const instance = runtime({ UI: {
    async tap() { assert.ok(plugin.windows.has('automation-activity')); calls.push('tap'); return {}; },
  } }, undefined, { chatId: 'chat', async ipc(channel, payload, options) {
    calls.push([channel, plain(payload), plain(options)]);
    if (channel === 'ui_automation.begin') await plugin.begin(payload.chatId);
    else if (channel === 'ui_automation.complete') await plugin.complete(payload.chatId, payload.closeWindows);
    else assert.fail(channel);
  } });
  await instance.tools.tap({ x: 1, y: 2 });
  await instance.tools.complete_ui_operation({});
  assert.deepEqual(calls, [
    ['ui_automation.begin', { chatId: 'chat' }, { targetRuntime: 'main' }],
    'tap',
    ['ui_automation.complete', { chatId: 'chat', closeWindows: true }, { targetRuntime: 'main' }],
  ]);
  assert.ok(instance.results.every(result => result.success));
  assert.ok(!plugin.windows.has('automation-activity'));
  await instance.tools.complete_ui_operation({});
  assert.equal(plugin.commands.length, 2);
  await instance.tools.tap({ x: 3, y: 4 });
  assert.equal(plugin.commands.length, 3);
});

test('completion reports missing context and host cleanup failures without starting an overlay', async () => {
  const noChat = runtime();
  await noChat.tools.complete_ui_operation({});
  assert.equal(noChat.results[0].success, false);
  const failed = runtime({}, undefined, { chatId: 'chat', async ipc(channel) {
    assert.equal(channel, 'ui_automation.complete');
    throw new Error('Host close failed');
  } });
  await failed.tools.complete_ui_operation({});
  assert.equal(failed.results[0].success, false);
  assert.match(failed.results[0].message, /Host close failed/);
});

test('failed host cleanup can be retried without losing ownership or poisoning the queue', async () => {
  const plugin = indicatorRuntime({ closeFailures: 1 });
  await plugin.begin('chat');
  await assert.rejects(plugin.complete('chat'), /Host close failed/);
  assert.ok(plugin.windows.has('automation-activity'));
  await plugin.complete('chat');
  assert.ok(!plugin.windows.has('automation-activity'));
  await plugin.begin('chat');
  await plugin.finish('chat');
  assert.deepEqual(plugin.commands.map(([command]) => command), ['open', 'close', 'open', 'close']);
});

test('completion propagates screen closure and defers disposal until the last active chat', async () => {
  const plugin = indicatorRuntime({ nativeWindows: [nativeWindow('phone'), nativeWindow('pc')] });
  await plugin.begin('first', 'phone');
  await plugin.begin('second', 'pc');
  await plugin.complete('first', true);
  assert.deepEqual(plugin.screenCalls, []);
  assert.ok([...plugin.windows.keys()].some(id => id.startsWith('automation-activity-window-')));
  await plugin.complete('second', true);
  assert.deepEqual(plugin.screenCalls, [[undefined, true]]);
  assert.deepEqual([...plugin.windows.keys()], ['other-surface']);
  await plugin.finish('unrelated');
  assert.equal(plugin.screenCalls.length, 1);
  await plugin.complete('second', true);
  assert.equal(plugin.screenCalls.length, 2, 'Repeated completion must still await idempotent host cleanup');
  await plugin.tool('focus_window', 'cleanup', 'tool_execution_started', {close_windows: 'true'});
  assert.deepEqual([...plugin.windows.keys()], ['other-surface'], 'Host cleanup must not start another automation operation');
});

test('native screen cleanup errors stay visible and a repeated completion retries before dismissing the overlay', async () => {
  const plugin = indicatorRuntime({ screenCloseFailures: 1 });
  await plugin.begin('chat');
  await assert.rejects(plugin.complete('chat', true), /Native screen close failed/);
  assert.ok(plugin.windows.has('automation-activity'));
  await plugin.complete('chat', true);
  assert.deepEqual(plugin.screenCalls, [[undefined, true], [undefined, true]]);
  assert.ok(!plugin.windows.has('automation-activity'));
  await plugin.begin('chat');
  await plugin.finish('chat');
  assert.equal(plugin.screenCalls.length, 3, 'Turn completion must release screens too');
  await plugin.begin('next');
  await plugin.app('terminate');
  assert.equal(plugin.screenCalls.length, 4, 'Application termination must await the same host cleanup');
});

test('packaged double taps and resolved selectors update one nonblocking cursor without text', async () => {
  const plugin = indicatorRuntime({ nativeWindows: [nativeWindow('editor')] });
  const {tools, results} = runtime({UI: {
    async getPageInfo() { return {windowId: 'editor', scope: 'window', uiElements: {bounds: '[0,0][1600,1200]'}}; },
    async tap(x, y) { return {coordinates: [x, y]}; },
    async clickElement() { return {coordinates: [420, 120]}; },
  }, System: { async sleep() {} }}, undefined, {chatId: 'chat', ipc: async (name, payload) => {
    await plugin.context.ToolPkg.ipc.call(name, payload);
    if (name === 'ui_automation.cursor') await new Promise(() => {});
  }});
  await tools.get_page_info({window_id: 'editor'});
  await tools.double_tap({x: 16, y: 32});
  await tools.click_element({text: 'private'});
  await new Promise(resolve => setImmediate(resolve));
  assert.ok(results.every(item => item.success));
  const gestures = plugin.commands.filter(c => c[3]).map(c => c[3].cursor);
  assert.deepEqual(gestures, [[16, 32], [16, 32], [420, 120]].map(([x,y], i) =>
    ({x, y, sourceWidth: 1600, sourceHeight: 1200, sequence: i + 1})));
});

test('cursor projects a cropped, resized preview and drops gestures while hidden', async () => {
  const editor = {...nativeWindow('doc'), inputBounds: '[8,36][1608,1236]'};
  const plugin = indicatorRuntime({nativeWindows: [editor]});
  await plugin.begin('chat', 'doc');
  const click = () => plugin.context.ToolPkg.ipc.call('ui_automation.cursor',
    {chatId: 'chat', gesture: {x: 808, y: 636, endX: 1208, endY: 936, holdMillis: 300}});
  await click();
  editor.isMinimized = true;
  await plugin.poll();
  await click();
  assert.deepEqual(plugin.commands.filter(c => c[3]).map(c => c[3].cursor), [
    {sequence: 1, x: 800, y: 600, endX: 1200, endY: 900, holdMillis: 300,
      sourceWidth: 1600, sourceHeight: 1200},
  ]);
});

test('direct tool events send successful clicks and swipe geometry only while active', async () => {
  const plugin = indicatorRuntime();
  await plugin.tool('click_element', 'chat');
  const result = success => plugin.hooks.get('tool_lifecycle')({eventName: 'tool_execution_result',
    eventPayload: {toolName: 'click_element', runtimeContext: {chatId: 'chat'}, success, resultJson: {coordinates: [123, 45]}}});
  await result(false);
  await result(true);
  await plugin.tool('swipe', 'chat', 'tool_execution_started', {start_x: '5', start_y: '6', end_x: '12', end_y: '37', duration: '260'});
  await plugin.complete('chat');
  await result(true);
  assert.deepEqual(plugin.commands.filter(c => c[3]).map(c => c[3].cursor), [
    {x: 123, y: 45, sequence: 1}, {x: 5, y: 6, endX: 12, endY: 37, holdMillis: 260, sequence: 2},
  ]);
});

test('the indicator route renders only a host-animated pointer and accepts live gestures', async () => {
  const { context, routes } = indicatorRuntime();
  context.module = { exports: { default: routes.get('indicator').screen } };
  vm.runInContext(readSdkScript('ToolPkgComposeDslBridge.rs'), context);
  vm.runInContext(wrapComposeScript(), context);
  const fixture = composeStreamFixture(context);
  fixture.adapt();
  await context.__operit_render_compose_dsl({ executionContextKey: 'automation-preview' });
  assert.equal(fixture.latest.tree.type, 'AutomationCursor');
  assert.equal(fixture.latest.tree.props.sequence, 0);
  await context.__operit_render_compose_dsl({executionContextKey: 'automation-preview',
    __operit_update_inputs: true, __operit_input_state: {cursor: {sequence: 1, x: 120, y: 180}}});
  const tree = fixture.latest.tree;
  assert.equal(tree.type, 'AutomationCursor');
  assert.equal(tree.props.fillMaxSize, true);
  assert.equal(tree.props.sequence, 1);
  assert.equal(tree.props.x, 120);
  assert.equal(tree.props.y, 180);
  if (process.env.OPERIT_AUTOMATION_PREVIEW_TREE) {
    writeFileSync(process.env.OPERIT_AUTOMATION_PREVIEW_TREE, JSON.stringify(tree));
  }
});

/** Makes a real provider-shaped native window with mutable state for tracking tests. */
function nativeWindow(windowId, bounds = '[120,80][920,680]') {
  return { windowId, bounds, title: windowId, packageName: 'editor', isActive: true, isFocused: true, isMinimized: false };
}

test('selected windows use native screen bounds, follow movement and hide when minimized or closed', async () => {
  const target = nativeWindow('editor:1');
  const nativeWindows = [target];
  const plugin = indicatorRuntime({ nativeWindows });
  await plugin.begin('chat');
  await plugin.begin('chat', target.windowId);
  const opened = plugin.commands.filter(([command]) => command === 'open').at(-1)[1];
  assert.equal(opened.fill, undefined);
  assert.deepEqual(opened.options.screenBounds, { left: 120, top: 80, right: 920, bottom: 680 });
  assert.ok(!plugin.windows.has('automation-activity'));
  assert.equal(plugin.timers.size, 1);
  target.bounds = '[-150,24][850,724]';
  await plugin.poll();
  assert.deepEqual(plugin.commands.at(-1), ['update', opened.id, { screenBounds: { left: -150, top: 24, right: 850, bottom: 724 } }]);
  const count = plugin.commands.length;
  await plugin.begin('chat');
  assert.equal(plugin.commands.length, count, 'ordinary input retains the target without reopening it');
  target.isMinimized = true;
  await plugin.poll();
  assert.deepEqual(plugin.commands.at(-1), ['hide', opened.id]);
  target.isMinimized = false;
  target.bounds = '[0,0][7680,4320]';
  await plugin.poll();
  assert.deepEqual(plugin.commands.at(-2), ['update', opened.id, { screenBounds: { left: 0, top: 0, right: 7680, bottom: 4320 } }]);
  assert.deepEqual(plugin.commands.at(-1), ['show', opened.id]);
  nativeWindows.length = 0;
  await plugin.poll();
  assert.deepEqual(plugin.commands.at(-1), ['hide', opened.id]);
  assert.ok(!plugin.windows.has('automation-activity'), 'a missing selected window never marks the whole display');
  await plugin.complete('chat');
  assert.deepEqual(plugin.commands.at(-1), ['close', opened.id]);
  assert.equal(plugin.timers.size, 0);
});

test('different chats share equal targets and retain independent indicators for different windows', async () => {
  const plugin = indicatorRuntime({ nativeWindows: [nativeWindow('a'), nativeWindow('b')] });
  await plugin.begin('first', 'a');
  await plugin.begin('second', 'a');
  assert.equal(plugin.commands.length, 1);
  await plugin.begin('second', 'b');
  assert.equal(plugin.commands.filter(([command]) => command === 'open').length, 2);
  const a = plugin.commands[0][1].id;
  const b = plugin.commands[1][1].id;
  await plugin.complete('first');
  assert.ok(!plugin.windows.has(a));
  assert.ok(plugin.windows.has(b));
  await plugin.app('terminate');
  assert.ok(!plugin.windows.has(b));
  assert.equal(plugin.timers.size, 0);
});

test('stale IDs, empty bounds and provider errors never fall back to another window', async () => {
  let fail = false;
  const windows = [nativeWindow('other'), nativeWindow('empty', '[0,0][0,0]')];
  const plugin = indicatorRuntime({ nativeWindows: windows, onQuery() { if (fail) throw new Error('Provider unavailable'); } });
  await plugin.begin('chat', 'missing');
  await plugin.begin('chat', 'empty');
  assert.deepEqual(plugin.commands, []);
  await plugin.begin('chat', 'other');
  const id = plugin.commands[0][1].id;
  fail = true;
  await plugin.poll();
  assert.deepEqual(plugin.commands.at(-1), ['hide', id]);
  await plugin.complete('chat');
  assert.equal(plugin.timers.size, 0);
});

test('native lifecycle parameters select the target and the provider refresh does not recurse', async () => {
  let plugin;
  plugin = indicatorRuntime({ nativeWindows: [nativeWindow('native:42')],
    onQuery: () => plugin.tool('list_windows', 'chat'),
  });
  await plugin.tool('focus_window', 'chat', 'tool_execution_started', { window_id: 'native:42' });
  assert.deepEqual(plugin.commands, []);
  const eventPayload = {toolName:'focus_window', runtimeContext:{chatId:'chat'}, parameters:{window_id:'native:42'}};
  await plugin.hooks.get('tool_lifecycle')({eventName:'tool_execution_result', eventPayload:{...eventPayload, success:false}});
  assert.deepEqual(plugin.commands, []);
  await plugin.hooks.get('tool_lifecycle')({eventName:'tool_execution_result', eventPayload:{...eventPayload, success:true}});
  assert.equal(plugin.commands[0][1].options.screenBounds.left, 120);
  await plugin.finish('chat');
  assert.equal(plugin.timers.size, 0);
});

test('packaged focus and snapshots propagate the selected and actual active windows through IPC', async () => {
  const plugin = indicatorRuntime({ nativeWindows: [nativeWindow('a'), nativeWindow('b')] });
  const instance = runtime({ UI: {
    async focusWindow(id) {
      assert.equal(id, 'a');
      assert.deepEqual(plugin.commands, []);
      return {};
    },
    async getPageInfo() { return { windowId: 'b', scope: 'window', summary: 'Selected window B' }; },
  } }, undefined, { chatId: 'chat', async ipc(channel, payload) {
    if (channel === 'ui_automation.begin') return plugin.context.ToolPkg.ipc.call(channel, payload);
    return plugin.complete(payload.chatId, payload.closeWindows);
  } });
  await instance.tools.focus_window({ window_id: 'a' });
  const first = plugin.commands[0][1].id;
  await instance.tools.get_page_info({});
  assert.ok(plugin.windows.has(first));
  assert.equal(plugin.commands.filter(([command]) => command === 'open').length, 1);
  assert.equal(plugin.commands.filter(([command]) => command === 'close').length, 0);
  assert.ok(instance.results.every(result => result.success));
  await instance.tools.complete_ui_operation({});
  assert.equal(plugin.timers.size, 0);
});

test('application-only hosts keep their own full view and never request external window bounds', async () => {
  const plugin = indicatorRuntime({ scope: 'application', onQuery() { assert.fail('External provider must not be queried'); } });
  await plugin.begin('chat', 'external-window');
  assert.equal(plugin.commands[0][1].fill, true);
  assert.equal(plugin.timers.size, 0);
  await plugin.complete('chat');
});

test('fast repeated keys require progress even when the page summary is static', async () => {
  for (const advances of [true, false]) {
    const {session, feeds, actions, frame, ui} = fastFixture();
    ui.pressKey = async key => {
      if (advances) frame.luma[actions.length] += 30;
      actions.push(key);
    };
    const pending = session().run('scroll until the target is visible');
    const result = pending;
    await settleFast();
    for (let i = 0; i < (advances ? 4 : 3); i++) {
      feeds[i].emit('press LEFT\n');
      await settleFast();
      if (feeds[i].closed) break;
      feeds[i].emit();
      await settleFast();
    }
    if (advances) feeds[4].emit('done "visible"\n');
    else feeds[3].emit('ask "no progress"\n');
    await result;
    assert.equal(actions.length, advances ? 4 : 2);
  }
});

test('directional batches survive local animation and seal before overflow or other input', async () => {
  for (const command of ['arrows "UDLRUDLRUDLR"\n', 'press LEFT\n'.repeat(19)]) {
    const {session, feeds, actions, frame, ui} = fastFixture();
    ui.pressKey = async key => {
      actions.push(key);
      frame.luma.fill(actions.length % 2 ? 160 : 80, 0, 60);
    };
    const active = session();
    const pending = active.run('move until the goal is met');
    await settleFast();
    feeds[0].emit(command + 'click 120 40\n');
    await settleFast();
    assert.equal(actions.length, 8);
    assert.equal(active.timing.actionMs.length, 8);
    assert.equal(active.metrics.longestBatch, 8);
    feeds[1].emit('done "verified"\n');
    assert.equal(await pending, 'verified');
  }
});

test('directional batches reobserve on navigation or a large transition and reject unavailable keys', async () => {
  for (const change of ['navigate', 'resize', 'unsupported']) {
    const {session, feeds, actions, frame, page, ui} = fastFixture();
    if (change === 'unsupported') page.uiElements = {...navPanel('Return'), properties: {systemKeys:['LEFT']}};
    ui.pressKey = async key => {
      actions.push(key);
      if (change === 'navigate') page.activityName = 'Dialog';
      if (change === 'resize') frame.sourceWidth += 1;
    };
    const pending = session().run('move');
    const result = pending;
    await settleFast();
    feeds[0].emit('arrows "LRUD"\n');
    await settleFast();
    feeds[1].emit('done "rechecked"\n');
    await result;
    assert.deepEqual(actions, change === 'unsupported' ? [] : ['LEFT']);
  }
});

test('premature completion after a drag requires a fresh observation without replaying the stroke', async () => {
  const {session, feeds, ui, actions} = fastFixture();
  ui.swipe = async (...p) => actions.push(p);
  const pending = session().run('draw a line');
  await settleFast();
  feeds[0].emit('drag 100 50 200 80\ndone "assumed"\n');
  await settleFast();
  feeds[1].emit('done "checked"\n');
  assert.equal(await pending, 'checked');
  assert.deepEqual(actions, [[200,100,400,160,260,'w']]);
});

test('consecutive strokes tolerate coordinate readouts but stop if the toolbar changes', async () => {
  for (const replaced of [true, false]) {
    const { session, actions, feeds, ui, page } = fastFixture();
    page.uiElements = navPanel({text:'Brush', resourceId:'brush'});
    ui.swipe = async (...p) => {
      actions.push(p);
      page.summary = 'Position: ' + p[2] + ',' + p[3];
      if (replaced) page.uiElements = navPanel({text:'Cancel', resourceId:'cancel'});
    };
    const pending = session().run('draw a corner');
    await settleFast();
    feeds[0].emit('drag 100 50 200 50\ndrag 200 50 200 80\n');
    await settleFast();
    if (!feeds[0].closed) feeds[0].emit();
    await settleFast();
    feeds[1].emit('done "checked"\n');
    await pending;
    assert.equal(actions.length, replaced ? 1 : 2);
  }
});

test('table row and column references to the same cell share one live target', async () => {
  const {session, feeds, page, actions} = fastFixture();
  const cell = (text, x) => ({text, className:'AXCell', isClickable:true,
    bounds:'[' + x + ',10][' + (x + 40) + ',50]', properties:{isEnabled:true}, children:[]});
  const row = [cell('First', 20), cell('Second', 60)];
  page.uiElements = {children:[{children:row}, ...row.map(node => ({children:[node]}))]};
  page.truncated = true;
  const pending = session().run('choose two cells');
  await settleFast();
  assert.match(feeds[0].request.turns.at(-1).content, /"cellRows":\[\["First","Second"\]\]/);
  feeds[0].emit('click "First"\nclick "Second"\nclick "First"\n');
  await settleFast();
  feeds[1].emit('done "checked"\n');
  assert.equal(await pending,'checked');
  assert.deepEqual(actions, [[40,30],[80,30]]);
});

test('single-use controls remain protected against id and coordinate aliases after delivery', async () => {
  const {session, feeds, actions, page} = fastFixture();
  page.uiElements = navPanel({text:'Create',resourceId:'new'});
  page.uiElements.children[0].isClickable = true;
  const active = session();
  const pending = active.run('Create one document');
  await settleFast();
  feeds[0].emit('once click "Create"\n');
  await settleFast();
  feeds[1].emit('click id "new"\n');
  await settleFast();
  assert.match(feeds[2].request.turns[0].content, /already delivered/);
  feeds[2].emit('click 10 10\n');
  await settleFast();
  feeds[3].emit('done "preserved"\n');
  await settleFast();
  assert.match(feeds[4].request.turns[0].content, /Recheck your proposed completion/);
  feeds[4].emit('done "preserved"\n');
  assert.equal(await pending, 'preserved');
  assert.equal(actions.length, 1);
  assert.equal(active.metrics.actions,1);
});

test('missing control does not consume a one-time input, repeated deliveries stop safely', async () => {
  const {session, feeds, actions, ui} = fastFixture();
  let found = false;
  ui.clickElement = async ({text}) => {
    if (!found) throw Object.assign(Error('No accessible element matches the requested selector and index'), {code:'UI_TARGET_NOT_FOUND', retryable:false});
    actions.push(text);
  };
  const pending = session().run('Create a copy');

  for (let i=0; i<4; ++i) {
    await settleFast();
    found = i > 0;
    feeds[i].emit('once click "Copy"\n');
  }
  await settleFast();
  feeds[4].emit('ask "already sent"\n');
  assert.match(await pending,/already sent/);
  assert.deepEqual(actions, ['Copy']);
});

test('a missing selector can be reobserved without replaying earlier input, and a lost acknowledgement can only trigger read-only verification', async () => {
  const {session, feeds, actions, ui} = fastFixture();
  ui.clickElement = async ({text}) => {
    if (text==='Gone') throw Object.assign(Error('No accessible element matches the requested selector and index'), {code:'UI_TARGET_NOT_FOUND', retryable:false});
    actions.push(text);
    if (text==='Uncertain') throw Error('lost acknowledgement');
  };
  const pending = session().run('choose available items');

  await settleFast();
  feeds[0].emit('click "First"\nclick "Gone"\n');
  await settleFast();
  feeds[1].emit('click "Uncertain"\n');
  await settleFast();
  assert.match(feeds[2].request.turns[0].content,/READ ONLY/);
  feeds[2].emit('click "Uncertain"\n');
  assert.match(await pending, /任务暂停/);
  assert.deepEqual(actions, ['First','Uncertain']);
  assert.equal(feeds.length,3);
});

test('an unquoted selector only recovers a unique visible label and still verifies the live page', async () => {
  const {session, feeds, actions, page} = fastFixture();
  page.uiElements = navPanel('Save copy');
  const run = session().run('choose Save copy');
  await settleFast();
  feeds[0].emit('click Save copy\n');
  await settleFast();
  feeds[0].emit();
  await settleFast();
  feeds[1].emit('done "checked"\n');
  await run;
  assert.deepEqual(actions,['Save copy']);
});

test('partial reads tolerate a shorter suffix only with the same verified field and screen', async () => {
  for (const change of ['tail', 'focus', 'dialog']) {
    const {session, page, feeds, actions} = fastFixture();
    const field = id => ({className:'Edit', bounds:'[20,10][180,40]', resourceId:id,
      properties:{isFocused:true, isEditable:true}, children:[]});
    page.uiElements = field('query');
    page.summary = 'Search\nQuery\nFooter\n[UI summary: 3 native nodes]';
    const pending = session().run('fill the input');
    await settleFast();
    page.summary = 'Search\nQuery\n[UI summary: 2 native nodes]';
    page.truncated = true;
    if (change==='focus') page.uiElements = field('credentials');
    if (change==='dialog') page.activityName = 'Dialog';
    feeds[0].emit('type "text"\n');
    await settleFast();
    if (!feeds[0].closed) feeds[0].emit();
    await settleFast();
    feeds[1].emit('done "checked"\n');
    await pending;
    assert.deepEqual(actions, change==='tail' ? ['text'] : []);
  }
});

test('one partial control read can recover without asking the model again or replaying an input', async () => {
  for (const changed of [false, true]) {
    const {session, feeds, ui, page, actions} = fastFixture();
    page.summary = 'List\nItem';
    const active = session();
    const pending = active.run('select the item');
    await settleFast();
    let reads = 0;
    ui.getPageInfo = async () => ++reads === 1
      ? {...page, summary:'List', truncated:true}
      : {...page, summary:changed ? 'List\nDialog' : page.summary};
    feeds[0].emit('click 20 30\n');
    await settleFast();
    assert.equal(reads, changed ? 3 : 2);
    assert.deepEqual(actions, changed ? [] : [[40,60]]);
    assert.equal(active.metrics.interruptions, changed ? 1 : 0);
    await active.stop();
    await pending;
  }
});

test('an incomplete suffix can spare a planner turn only with a verified clickable control', async () => {
  for (const kind of ['suffix', 'moved', 'duplicate', 'dialog', 'disabled']) {
    const {session, page, actions, feeds} = fastFixture();
    const button = () => ({className:'Button', text:'Filter', bounds:'[10,10][90,70]',
      properties:{isEnabled:true}, isClickable:true, children:[]});
    page.uiElements = {children:[button()]};
    page.summary = 'Filter\n\n[UI summary: 3 native nodes]';
    page.truncated = true;
    const active = session();
    const pending = active.run('choose the filter');
    await settleFast();
    const next = button();
    if (kind==='moved') next.bounds = '[90,10][170,70]';
    if (kind==='disabled') next.properties.isEnabled = false;
    if (kind==='dialog') page.activityName = 'Dialog';
    page.uiElements = {children:kind==='duplicate' ? [next,button()] : [next]};
    page.summary = 'Filter\nFooter\n\n[UI summary: 5 native nodes]';
    feeds[0].emit('click "Filter"\n');
    await settleFast();
    assert.deepEqual(actions,kind==='suffix' ? [[50,40]] : [],kind);
    await active.stop();
    await pending;
  }
});

test('changes remain available after closing a panel without inventing changes in partial tails', async () => {
  const {session, feeds, page, actions} = fastFixture();
  function controls(...labels) {
    page.uiElements = navPanel(...labels);
    page.uiElements.children.forEach(n => { n.isClickable = true; });
    page.summary = labels.join('\n');
    page.truncated = true;
  }
  controls('Options', 'Exit', 'Shorter tail');
  const pending = session().run('read the choices and close the panel');
  await settleFast();
  feeds[0].emit('click "Options"\n');
  await settleFast();
  controls('Options', 'Light', 'Dark', 'Exit');
  feeds[0].emit();
  await settleFast();
  feeds[1].emit('click "Options"\n');
  await settleFast();
  controls('Options', 'Exit');
  feeds[1].emit();
  await settleFast();
  const state = feeds[2].request.turns.map(turn => turn.content).join('\n');
  assert.match(state, /"appeared":\["Light","Dark"\],"disappeared":\[\]/);
  assert.match(state, /"appeared":\[\],"disappeared":\["Light","Dark"\]/);
  assert.doesNotMatch(state,/Shorter tail/);
  assert.match(state, /reversed the preceding change/);
  feeds[2].emit('click "Options"\n');
  await settleFast();
  assert.equal(actions.length, 2);
  feeds[3].emit('done "closed"\n');
  await pending;
});

test('streaming focus, edit and the following control share one planner turn across editor roles', async () => {
  for (const role of ['AXTextField', 'android.widget.EditText', 'Edit']) {
    const {session, feeds, page, actions, ui} = fastFixture();
    const render = (focus, value = '') => {
      page.summary = 'form ' + focus + ' ' + value;
      page.uiElements = {children:[
        {text:'Destination', properties:{isStaticText:true}, bounds:'[4,10][70,50]', children:[]},
        {className:role, resourceId:'destination', contentDesc:'Destination', text:value,
          bounds:'[80,10][230,50]', properties:{isEnabled:true,isFocused:focus,value}, children:[]},
        {text:'Preview',isClickable:true,bounds:'[300,10][400,50]',properties:{isEnabled:true},children:[]}
      ]};
    };
    render(false);
    ui.tap = async (x,y) => { actions.push([x,y]); if (x===155) render(true); };
    ui.setText = async text => { actions.push(text); render(true,text); };
    const active = session();
    const run = active.run('preview a route to North');
    await settleFast();
    feeds[0].emit('click "Destination"\ntype "North"\nclick "Preview"\n');
    await settleFast();
    assert.deepEqual(actions, [[155,30], 'North', [350,30]],role);
    assert.equal(feeds.length,1);
    feeds[0].emit();
    await settleFast();
    feeds[1].emit('done "verified"\n');
    assert.equal(await run,'verified');
    assert.equal(active.metrics.longestBatch,3);
  }
});

test('a missed focus invalidates orphan typing until the requested editor receives focus',async () => {
  const {session, feeds, page, actions, ui} = fastFixture();
  function render(id) {
    page.uiElements = {children:['First','Second'].map((name,i)=>({className:'Edit',resourceId:name,
      bounds:i ? '[60,10][120,50]' : '[0,10][60,50]', properties:{isFocused:name===id,isEnabled:true},children:[]}))};
  }
  render('First');
  ui.tap = async x => { actions.push(x); if(actions.length===2)render('Second'); };
  const run = session().run('put North in Second');
  await settleFast();
  feeds[0].emit('click id "Second"\ntype "North"\n');
  await settleFast();
  assert.deepEqual(actions,[90]);
  assert.match(feeds[1].request.turns[0].content,/Focus did not reach/);
  feeds[1].emit('type "North"\n');
  await settleFast();
  assert.deepEqual(actions,[90]);
  feeds[2].emit('click id "Second"\ntype "North"\n');
  await settleFast();
  feeds[2].emit();
  await settleFast();
  feeds[3].emit('done "correct"\n');
  await run;
  assert.deepEqual(actions,[90,90,'North']);
});

test('post-input measurement starts while the provider is still streaming and never replays a click', async () => {
  const {session,feeds,ui,actions} = fastFixture();
  const capture = ui.captureFrame;
  let post = 0;
  ui.captureFrame = async full => { if (!full && actions.length) post++; return capture(full); };
  const run = session().run('inspect a panel');
  await settleFast();
  feeds[0].emit('click "Panel"\n');
  await settleFast();
  assert.equal(post,1);
  assert.equal(feeds[0].closed,false);
  feeds[0].emit();
  await settleFast();
  assert.equal(post,1);
  feeds[1].emit('done "read"\n');
  await run;
  assert.deepEqual(actions,['Panel']);
});

test('delayed focus resumes the same input exactly once without replaying the click', async () => {
  for (const when of ['next read', 'next observation', 'dialog']) {
    const {session,feeds,actions,page,ui} = fastFixture();
    const form = focused => ({className:'Edit', contentDesc:'Topic', bounds:'[30,20][340,50]',
      properties:{isEnabled:true,isFocused:focused},children:[]});
    page.uiElements=form(false);
    let after = 0;
    ui.getPageInfo = async () => {
      if (actions.length && ++after >= (when === 'next observation' ? 3 : 2)) {
        page.uiElements = form(true);
        if (when === 'dialog') page.activityName = 'Dialog';
      }
      return {...page};
    };
    const active = session();
    const pending = active.run('set topic to review');
    await settleFast();
    feeds[0].emit('click desc "Topic"\ntype "review"\n');
    await settleFast();
    if (when==='next observation') {
      assert.equal(actions.length,1);
      feeds[1].emit('type "review"\n');
      await settleFast();
    }
    if (!feeds.at(-1).closed && when!=='dialog') feeds.at(-1).emit();
    await settleFast();
    assert.deepEqual(actions,when==='dialog' ? [[185,35]] : [[185,35],'review']);
    feeds.at(-1).emit('ask "check"\n');
    await pending;
    assert.equal(active.status,'paused');
  }
});

test('unconfirmed input can be verified on a new screen, never counted as an acknowledged click',async () => {
  const {session,feeds,page,ui,actions} = fastFixture();
  ui.clickElement = async ({text}) => {
    actions.push(text);
    page.summary = 'Entry visible';
    throw Error('lost acknowledgement');
  };
  const active = session();
  const run = active.run('open entry');
  await settleFast();
  feeds[0].emit('click "Entry"\nclick "Again"\n');
  await settleFast();
  assert.match(feeds[1].request.turns[0].content,/READ ONLY/);
  assert.match(feeds[1].request.turns.at(-1).content,/Entry visible/);
  feeds[1].emit('done "entry visible"\n');
  assert.equal(await run,'entry visible');
  assert.deepEqual(actions,['Entry']);
  assert.equal(active.metrics.actions,0);
  assert.equal(active.metrics.interruptionReasons.unconfirmed,1);
});

test('a speculative model can read a change before ack but cannot act until the dispatch has settled', async () => {
  for (const mode of ['adopt','stop','stale','extra']) {
    const {session, feeds, ui, page, plugin, actions} = fastFixture();
    const controls = () => ({children:['First','Second'].map((text,i)=>({text,isClickable:true,
      properties:{isEnabled:true},bounds:i?'[80,0][120,40]':'[0,0][40,40]', children:[]}))});
    page.uiElements = controls();
    let release;
    ui.tap = async x => {
      actions.push(x);
      if (x === 20) {
        page.summary = 'First selected';
        await new Promise(resolve => {release=resolve;});
      }
    };
    const active = session();
    const pending = active.run('select First and Second');
    await settleFast();
    feeds[0].emit('click "First"\n');
    await settleFast();
    await plugin.poll();
    assert.equal(feeds.length,2);
    assert.match(feeds[1].request.turns.at(-1).content,/First selected/);
    feeds[1].emit('click "Second"\n');
    await settleFast();
    assert.deepEqual(actions,[20]);
    if (mode==='stop') await active.stop();
    if (mode==='stale') page.summary = 'different options';
    if (mode==='extra') feeds[0].emit('click "First"\nclick "Second"\n');
    await settleFast();
    if(!feeds[0].closed) feeds[0].emit();
    release();
    await settleFast();
    if(mode==='adopt') {
      assert.equal(active.pipeline.adopted,1);
      assert.deepEqual(actions,[20,100]);
      feeds[1].emit();
      await settleFast();
    } else {
      assert.equal(feeds[1].closed,true,mode);
      assert.deepEqual(actions,mode==='extra'?[20,100]:[20],mode);
    }
    if(mode!=='stop') feeds.at(-1).emit('done "checked"\n');
    await pending;
    assert.equal(active.pipeline.beforeAck,1);
    assert.equal(plugin.timers.size,0);
  }
});

test('an unrelated update keeps an exact target; an overlapping control or a changed label blocks it',async () => {
  for (const change of ['outside','cover','other','dialog']) {
    const {session,actions,page,feeds} = fastFixture();
    const button = (text,bounds)=>({text,bounds,isClickable:true,properties:{isEnabled:true},children:[]});
    const target = '[40,10][100,50]';
    page.uiElements={children:[button('Apply',target)]};
    const active=session(), pending=active.run('apply');
    await settleFast();
    page.summary='Updated clock';
    const update=button('Updated',change==='cover'?target:'[140,10][200,50]');
    if (change==='dialog') update.className='Dialog';
    page.uiElements={children:[button(change==='other'?'Delete':'Apply',target),update]};
    feeds[0].emit('click "Apply"\n');
    await settleFast();
    assert.deepEqual(actions,change==='outside'?[[70,30]]:[],change);
    await active.stop();
    await pending;
  }
});

test('stable table slots survive appended state descriptions but not replacement, movement or a modal',async () => {
  for(const change of ['suffix','moved','replaced','dialog']) {
    const {session,actions,feeds,page,ui}=fastFixture();
    const cell=(text,x)=>({className:'GridCell',text,isClickable:true,properties:{isEnabled:true},
      bounds:'['+x+',0]['+(x+40)+',40]',children:[]});
    page.uiElements={children:[cell('A',0),cell('B',40)]};
    ui.tap=async x=>{
      actions.push(x);
      page.summary='selected';
      page.uiElements={children:[cell('A, selected',0),cell(change==='replaced'?'X':'B, available',change==='moved'?90:40)]};
      if(change==='dialog') page.uiElements.className='AlertDialog';
    };
    const pending=session().run('choose two cells');
    await settleFast();
    feeds[0].emit('click "A"\nclick "B"\n');
    await settleFast();
    assert.deepEqual(actions,change==='suffix'?[20,60]:[20],change);
    feeds[1].emit('done "checked"\n');
    await pending;
  }
});

test('a missing target and a malformed line have independent recovery budgets',async () => {
  const {session,actions,feeds,ui} = fastFixture();
  ui.clickElement=async ({text})=>{
    if(text==='Missing') throw Object.assign(Error('No accessible element matches the requested selector and index'), {code:'UI_TARGET_NOT_FOUND', retryable:false});
    actions.push(text);
  };
  const active=session(), pending=active.run('choose available control');
  await settleFast();
  for (const line of ['click "Missing"', 'bad output', 'bad output', 'click "Available"']) {
    feeds.at(-1).emit(line+'\n');
    await settleFast();
  }
  feeds.at(-1).emit();
  await settleFast();
  feeds.at(-1).emit('done "verified"\n');
  assert.equal(await pending,'verified');
  assert.deepEqual(actions,['Available']);
  assert.deepEqual(plain(active.metrics.interruptionReasons),{missing:1,format:2});
});

test('fast dispatch keeps one pending observation alive after the first stream ends', async () => {
  const {session, plugin, ui, page, feeds} = fastFixture();
  page.uiElements={children:[{text:'Apply',isClickable:true,properties:{isEnabled:true},
    bounds:'[0,0][40,40]', children:[]}]};
  let resume;
  plugin.context.Tools.System.sleep=async ms=>{
    if(ms===24) await new Promise(resolve=>{resume=resolve;});
  };
  ui.tap=async ()=>{page.summary='Applied';};
  const active=session(), pending=active.run('apply');
  await settleFast();
  feeds[0].emit('click "Apply"\n');
  await settleFast();
  feeds[0].emit();
  await settleFast();
  assert.equal(feeds[0].closed,true);
  resume();
  await settleFast();
  assert.equal(active.pipeline.adopted,1);
  assert.equal(active.pipeline.beforeAck,0);
  feeds[1].emit('done "verified"\n');
  assert.equal(await pending,'verified');
});

test('an unchanged pair requests one new selection, preserves evidence and resumes batching after an edit', async () => {
  const {session, ui, page, feeds, actions} = fastFixture();
  const render=(names)=>{
    page.summary=names.join(' ');
    page.uiElements={children:names.map((text,i)=>({text,className:'GridCell',isClickable:true,
      properties:{isEnabled:true},bounds:'['+i*40+',0]['+(i+1)*40+',40]',children:[]}))};
  };
  render(['A','B','C']);
  ui.tap=async x=>{
    actions.push(x);
    if(actions.length===3) render(['A','B','C, available']);
    if(actions.length===4) render(['A','B','D']);
  };
  const active=session(), pending=active.run('update the table');
  await settleFast();
  feeds[0].emit('click "A"\nclick "B"\n');
  await settleFast();
  const user = () => feeds.at(-1).request.turns.at(-1).content;
  assert.match(user(),/Do not repeat a failed pair/);
  assert.match(user(),/"contentChangeEvents":0/);
  assert.deepEqual(plain(feeds[1].request.turns.at(-2)),{kind:'ASSISTANT',content:'click "A"\nclick "B"'});
  feeds[1].emit('click "A"\nclick "B"\n');
  await settleFast();
  assert.deepEqual(actions,[20,60,20]);
  assert.match(user(),/"newCellStatuses":\["C, available"\]/);
  feeds[2].emit('click "C, available"\n');
  await settleFast();
  assert.match(user(),/"contentChangeEvents":1/);
  assert.match(user(),/Original goal: .*update the table/);
  assert.match(user(),/content-changing interactions so far: 1/);
  assert.deepEqual(plain(active.timing.contentChangesAfter),[4]);
  assert.doesNotMatch(user(),/Do not repeat a failed pair/);
  feeds[3].emit('click "D"\nclick "B"\n');
  await settleFast();
  assert.deepEqual(actions,[20,60,20,100,100,60]);
  feeds[4].emit('done "verified"\n');
  assert.equal(await pending,'verified');
});

test('changing an unrelated truncated tail does not reset local no-response memory', async () => {
  const {session, ui, page, feeds, actions} = fastFixture();
  page.truncated=true;
  page.uiElements={children:[{text:'Box',className:'GridCell',isClickable:true,
    properties:{isEnabled:true},bounds:'[0,0][40,40]',children:[]}]};
  ui.tap=async x=>{actions.push(x);page.summary+=' more';};
  const active=session(), pending=active.run('update the field');
  await settleFast();
  for (let i=0;i<3;i++) {
    feeds.at(-1).emit('click "Box"\n');
    await settleFast();
    if(!feeds[i].closed) feeds[i].emit();
    await settleFast();
  }
  assert.deepEqual(actions,[20,20]);
  assert.match(feeds.at(-1).request.turns.at(-1).content,/noCellResponse/);
  await active.stop();
  await pending;
});

test('long runs pair five recent input groups with outcomes and retain one-time setup', async () => {
  const {session, ui, page, feeds} = fastFixture();
  const render=text=>{
    page.summary=text;
    page.uiElements={children:[{text, isClickable:true,bounds:'[10,0][80,40]',children:[]}]};
  };
  let i=0;
  render('Start');
  ui.clickElement=async ()=>render('Step'+ ++i);
  const active=session(), pending=active.run('create once, then proceed');
  await settleFast();
  for (let n=0;n<14;n++) {
    const feed=feeds.at(-1);
    feed.emit(n ? 'click "Step'+n+'"\n' : 'once click "Start"\n');
    await settleFast();
    if(!feed.closed) feed.emit();
    await settleFast();
  }
  const turns=feeds.at(-1).request.turns;
  const text=turns.map(t=>t.content).join('\n');
  assert.equal((text.match(/"afterInput":/g)||[]).length,5);
  assert.match(turns.at(-1).content,/"afterInput":14,"appeared":\["Step14"\],"disappeared":\["Step13"\]/);
  assert.match(turns[1].content,/"completedOnce":\["once click \\"Start\\""\]/);
  assert.equal(turns.at(-2).kind,'ASSISTANT');
  assert.equal(turns.at(-2).content,'click "Step13"');
  assert.doesNotMatch(text,/Step4/);
  for(let i=1;i<turns.length;i++) assert.equal(turns[i].kind,i%2?'USER':'ASSISTANT');
  // Until the oldest outcome expires, only the final screen should change.
  for (let i=2;i<=5;i++) {
    const previous=feeds[i-1].request.turns.slice(0,-1);
    assert.deepEqual(plain(feeds[i].request.turns.slice(0,previous.length)),plain(previous));
  }
  // After the history rolls over, keep the system prompt and original task stable.
  assert.deepEqual(plain(turns.slice(0,2)),plain(feeds.at(-2).request.turns.slice(0,2)));
  await active.stop();
  await pending;
});

test('a paused receipt survives one tool restart only within the same chat and window',async ()=>{
  const {plugin}=fastFixture();
  const attach=(chatId,id)=>plugin.context.ToolPkg.ipc.call('ui_automation.attach',{chatId,id});
  const detach=(id,target='w')=>plugin.context.ToolPkg.ipc.call('ui_automation.detach',{chatId:'a',id,target,history:'prior input'});
  await plugin.begin('a','w');
  await plugin.begin('b','w');
  assert.equal(await attach('a','1'),'');
  await detach('1');
  assert.equal(await attach('b','b1'),'');
  assert.equal(await attach('a','2'),'prior input');
  await detach('2');
  await plugin.begin('a','other');
  assert.equal(await attach('a','3'),'');
  await detach('3','other');
  await plugin.complete('a');
  await plugin.begin('a','other');
  assert.equal(await attach('a','4'),'');
  await plugin.complete('a');
  await plugin.complete('b');
});


test('shared application discovery, key capabilities, selected captures and window-local taps', async ()=>{
  const calls=[];
  const {tools,results}=runtime({
    System:{async listApps(include){calls.push(['apps',include]);return {packages:['p']};}},
    Media:{async registerFromPath(){return {link:'captured'};}},
    UI:{
      async getPageInfo(){return {uiElements:{properties:{systemKeys:['TAB']}}};},
      async screenshot(id){calls.push(['capture',id]);return '/image';},
      async captureFrame(){return {width:460,height:816,sourceWidth:230,sourceHeight:408};},
      async tap(x,y){calls.push(['tap',x,y]);},async pressKey(key){calls.push(['key',key]);}
    }
  },async name=>{calls.push(name);return '/image';});
  await tools.list_installed_apps({});
  await tools.get_page_info({});
  await tools.get_page_screenshot_image({window_id:'w'});
  await tools.tap({x:115,y:204});
  await tools.press_key({key_code:'CMD+N'});
  await tools.press_key({key_code:'tab'});
  assert.deepEqual(calls,[['apps',true],['capture','w'],['tap',115,204],['key','TAB']]);
  assert.deepEqual(plain(results[1].data.supportedKeys),['TAB']);
  assert.deepEqual(plain(results.map(r=>r.success)),[true,true,true,true,false,true]);
});

test('only the same partial prefix with identical pixels can admit one visual click',async ()=>{
  for (const change of ['tail','other','dialog','pixel','window']) {
    const {session,feeds,page,actions,frame}=fastFixture();
    page.summary='Folder\nList\nItems';
    page.truncated=true;
    const active=session(), pending=active.run('select one visible item');
    await settleFast();
    page.summary=change==='other'?'Different':'Folder\nList';
    if(change==='dialog')page.uiElements={className:'AXDialog',children:[]};
    if(change==='pixel')frame.luma[0]++;
    if(change==='window')page.windowId='w2';
    feeds[0].emit('click 20 30\n');
    await settleFast();
    assert.deepEqual(actions,change==='tail'?[[40,60]]:[],change);
    await active.stop();
    await pending;
  }
});

test('repeated rejection without a single dispatch ends in a recoverable pause',async ()=>{
  const {session,feeds,page,actions}=fastFixture();
  const active=session(), pending=active.run('select one visible item');
  for(let n=0;n<4;n++){
    await settleFast();
    page.summary+=' changed';
    feeds.at(-1).emit('click 20 30\n');
  }
  await settleFast();
  assert.equal(active.status,'paused');
  assert.match(await pending,/连续四轮/);
  assert.equal(active.metrics.observations,4);
  assert.deepEqual(actions,[]);
});

test('a replay of the alternating trace pauses at the third cycle but changing results continue',async()=>{
  for(const advances of [false,true]){
    const {session,feeds,page,ui,actions}=fastFixture();
    ui.clickElement=async ({resourceId})=>{
      actions.push(resourceId);
      page.summary=(resourceId==='Three'?'3':'0')+(advances?String(actions.length):'');
    };
    const active=session(), pending=active.run('enter the requested expression');
    for (const key of ['AllClear','Three','Clear','Three','Clear','Three']) {
      const index=actions.length;
      await settleFast();
      const next=feeds[index];
      next.emit('click id "'+key+'"\n');
      await settleFast();
      if (!next.closed) next.emit();
      await settleFast();
    }
    if (advances) {
      assert.equal(actions.length,6);
      feeds.at(-1).emit('done "checked"\n');
      assert.equal(await pending,'checked');
    } else {
      assert.deepEqual(actions,['AllClear','Three','Clear','Three','Clear']);
      assert.equal(active.status,'paused');
      assert.match(await pending,/两次回到原状态/);
    }
  }
});

test('ending a chat stops an executing controller including a queued click, without stopping other chats',async()=>{
  const {plugin,feeds,ui,actions}=fastFixture();
  const {context,load}=plugin, results=[];
  Object.assign(context,{getChatId:()=> 'a',sendIntermediateResult(){},complete:r=>results.push(r)});
  context.Tools.Models={async listSummaries(){return {models:[{modelId:'vision',functions:['UI_CONTROLLER'],capabilities:{directImage:true}}]};}};
  let release;
  ui.clickElement=async ({text})=>{actions.push(text);await new Promise(resolve=>{release=resolve;});};
  const pending=load('tools').operate_ui({task:'choose two items',window_id:'w'});
  await settleFast();
  await plugin.finish('b');
  assert.equal(feeds[0].closed,false);
  feeds[0].emit('click "First"\nclick "Second"\n');
  await settleFast();
  await plugin.finish('a');
  assert.equal(feeds[0].closed,true);
  release();
  await pending;
  assert.deepEqual(actions,['First']);
  assert.equal(results.at(-1).data.status,'stopped');
});

test('all gesture endpoints share window coordinates without extra captures',async()=>{
  const calls=[];
  let captures=0;
  const {tools,results}=runtime({System:{async sleep(){}},UI:{
    async captureFrame(){captures++;return {width:100,height:200,sourceWidth:200,sourceHeight:400};},
    async longPress(...xy){calls.push(xy);},async tap(...xy){calls.push(xy);},async swipe(...args){calls.push(args);}
  }});
  await tools.double_tap({x:100,y:200});
  await tools.long_press({x:50,y:100});
  await tools.swipe({start_x:100,start_y:200,end_x:150,end_y:100,duration:210});
  assert.ok(results.every(r=>r.success));
  assert.equal(captures,0);
  assert.deepEqual(calls,[[100,200,undefined],[100,200,undefined],[50,100,undefined],[100,200,150,100,210,undefined]]);
});

test('a trailing prediction never dispatches, never blocks an input and only follows an acknowledged batch',async()=>{
  for(const mode of ['complete','slow','corrected','malformed']){
    const {session,feeds,actions,plugin}=fastFixture();
    const active=session(), pending=active.run('open the selector');
    await settleFast();
    const prefix='click "Choose"\nexpect "';
    feeds[0].emit(prefix);
    await settleFast();
    assert.deepEqual(actions,['Choose']);
    if(mode==='slow'){
      await plugin.poll();
      await settleFast();
      if(!feeds[0].closed) await plugin.poll();
    } else if(mode==='corrected') await active.guide('use settings');
    else feeds[0].emit(prefix+(mode==='complete'?'visible options"':'broken')+'\nclick "Never"\n');
    await settleFast();
    assert.equal(feeds[0].closed,true);
    const state=feeds[1].request.turns.at(-1).content;
    assert.equal(state.includes('"expectedOutcome":"visible options"'),mode==='complete');
    assert.deepEqual(actions,['Choose']);
    feeds[1].emit('done "verified"\n');
    assert.equal(await pending,'verified');
    assert.equal(plugin.timers.size,0);
  }
});


test('a preview failure allows a new explicit request and basic input in the same turn',async ()=>{
  const {plugin,ui,actions}=fastFixture();
  const results=[];
  Object.assign(plugin.context,{getChatId:()=> 'a',sendIntermediateResult(){},complete:r=>results.push(r)});
  plugin.context.Tools.Models={async listSummaries(){
    return {models:[{modelId:'vision',functions:['UI_CONTROLLER'],capabilities:{directImage:true}}]};
  }};
  let attempts=0;
  ui.focusWindow=async id=>{
    if(id){ attempts++; throw Error('Native preview startup failed: timed out waiting on channel'); }
  };
  ui.listWindows=async ()=>({windows:[{windowId:'w'}]});
  const tools=plugin.load('tools');
  await tools.operate_ui({task:'read',window_id:'w'});
  assert.equal(attempts,1);
  await tools.complete_ui_operation({});
  await tools.operate_ui({task:"retry",window_id:"w"});
  assert.equal(attempts,2);
  assert.match(results.at(-1).message,/Native preview startup failed/);
  assert.deepEqual(actions,[]);
  await tools.tap({x:10,y:20});
  assert.equal(results.at(-1).success,true);
  assert.deepEqual(actions,[[10,20]]);
  await plugin.finish('a');
});

test('a missing branch can be read again before dispatch without assuming a matching prefix',async ()=>{
  for(const state of ['same','moved','disabled','dialog']){
    const {session,ui,page,feeds,actions}=fastFixture();
    const item={text:'A',className:'GridCell',isClickable:true,properties:{isEnabled:true},
      bounds:'[0,0][40,40]',children:[]};
    page.uiElements={children:[item]};
    page.summary='Head\nA\nFooter';
    const active=session(), pending=active.run('select a cell');
    await settleFast();
    let reads=0;
    ui.getPageInfo=async ()=>{
      if(++reads===1)return {...page,truncated:true,summary:'Head\nFooter',uiElements:{children:[]}};
      const next={...item};
      if(state==='disabled')next.properties={isEnabled:false};
      if(state==='moved')next.bounds='[40,0][80,40]';
      return {...page,uiElements:{className:state==='dialog'?'Dialog':'Table',children:[next]}};
    };
    feeds[0].emit('click "A"\n');
    await settleFast();
    assert.deepEqual(actions,state==='same'?[[20,20]]:[],state);
    await active.stop();
    await pending;
  }
});

test('a transient missing grid keeps completed changes but never supplies a click target', async () => {
  for (const gap of ['partial','complete','navigation','modal']) {
    const {session,page,feeds,actions,ui}=fastFixture();
    function render(text) {
      page.summary=text || 'partial';
      page.truncated=!text && gap!=='complete';
      page.activityName=!text && gap==='navigation'?'other':'main';
      page.uiElements={className:!text && gap==='modal'?'Dialog':'Panel',children:text?[{text,className:'GridCell',isClickable:true,
        properties:{isEnabled:true},bounds:'[0,0][40,40]',children:[]}]:[]};
    }
    render('Item');
    ui.tap=async x=>{actions.push(x);render('Updated');};
    const active=session(), pending=active.run('update an item and verify it');
    await settleFast();
    feeds[0].emit('click "Item"\n');
    await settleFast();
    if (!feeds[0].closed) feeds[0].emit();
    await settleFast();
    const screen=()=>feeds.at(-1).request.turns.at(-1).content;
    assert.match(screen(),/"contentChangeEvents":1/);
    render();
    feeds.at(-1).emit('click "Updated"\n');
    await settleFast();
    assert.doesNotMatch(screen(),/"cellRows"/);
    render('Updated');
    feeds.at(-1).emit('wait 200\n');
    await settleFast();
    if (!feeds.at(-1).closed) feeds.at(-1).emit();
    await settleFast();
    assert.match(screen(),gap==='partial'?/"contentChangeEvents":1/:/"contentChangeEvents":0/,gap);
    assert.deepEqual(actions,[20]);
    await active.stop();
    await pending;
  }
});

test('editor focus belongs to the field even under disabled or clipped containers', async () => {
  for (const mode of ['fast','serial']) {
    const {session, feeds, actions, page, plugin} = fastFixture();
    page.uiElements = {properties:{isEnabled:false},children:[
      {properties:{isOffscreen:true,isVisible:false},children:[
        {properties:{isFocused:true,isEditable:true},resourceId:'query',bounds:'[10,20][200,55]',children:[]}
      ]}
    ]};
    plugin.context.Tools.Chat.call = async () => ({text: actions.length ? 'done "typed"' : 'type "example"'});
    const pending = session(false, undefined, mode).run('enter a search term');
    if (mode === 'fast') {
      await settleFast();
      feeds[0].emit('type "example"\n');
      await settleFast();
      if (!feeds[0].closed) feeds[0].emit();
      await settleFast();
      feeds[1].emit('done "typed"\n');
    }
    await pending;
    assert.deepEqual(actions,['example']);
  }
});

test('a changing sidebar outside the click point does not block an unchanged full page target', async () => {
  const {session, feeds, actions, page, frame, plugin} = fastFixture();
  page.uiElements = {text:'Search',isClickable:true,bounds:'[40,10][90,40]',properties:{isEnabled:true},children:[]};
  const active = session(), pending = active.run('search');
  await settleFast();
  page.summary = 'new banner';
  frame.luma.fill(180, 35, 58);
  await plugin.poll();
  feeds[0].emit('click 30 12\n');
  await settleFast();
  assert.deepEqual(actions, [[60,24]]);
  await active.stop();
  await pending;
});

test('typing without editor focus cannot submit the old value and allows a fresh action', async () => {
  const {session, feeds, actions, page} = fastFixture();
  page.uiElements = {className:'Pane', bounds:'[0,0][800,400]', properties:{isFocused:true}, children:[]};
  const pending = session().run('enter a search term');
  await settleFast();
  feeds[0].emit('type "example"\npress ENTER\n');
  await settleFast();
  assert.deepEqual(actions, []);
  assert.match(feeds[1].request.turns[0].content, /focus the intended writable field/);
  feeds[1].emit('press TAB\n');
  await settleFast();
  if (!feeds[1].closed) feeds[1].emit();
  await settleFast();
  feeds.at(-1).emit('ask "verify selection"\n');
  await pending;
  assert.deepEqual(actions, ['TAB']);
});

test('an explicit pre-dispatch refusal allows a different action without replaying the pointer', async () => {
  for (const reason of ['UI_INPUT_REJECTED: This control has no supported background action.', 'UI_INPUT_REJECTED: The control is disabled.']) {
  const {session, feeds, actions, ui} = fastFixture();
  let refused = 0;
  ui.tap = async () => {
    refused++;
    throw Object.assign(Error(reason), {code:"UI_INPUT_REJECTED", retryable:false});
  };
  const active = session(), pending = active.run('navigate to the next item');
  await settleFast();
  feeds[0].emit('click 100 100\nclick 200 100\n');
  await settleFast();
  assert.match(feeds[1].request.turns[0].content, /No input was sent/);
  assert.match(feeds[1].request.turns[0].content, /click 100 100/);
  assert.equal(active.metrics.actions, 0);
  feeds[1].emit('press RIGHT\n');
  await settleFast();
  if (!feeds[1].closed) feeds[1].emit();
  await settleFast();
  feeds.at(-1).emit('ask "verify selection"\n');
  assert.match(await pending, /任务暂停。.*verify selection.*1 次输入回执。$/);
  assert.equal(refused, 1);
  assert.deepEqual(actions, ['RIGHT']);
  assert.equal(active.metrics.actions, 1);
  }
});

test('an initial table replacement stays in memory and the edit limit refuses extra input', async () => {
  const {session, feeds, actions, ui, page} = fastFixture();
  const render = text => {
    page.summary = 'Create ' + text;
    page.uiElements = {children:[
      {text:'Create',className:'Button',isClickable:true,properties:{isEnabled:true},bounds:'[0,0][40,40]',children:[]},
      {text,className:'GridCell',isClickable:true,properties:{isEnabled:true},bounds:'[40,0][80,40]',children:[]}
    ]};
  };
  render('Existing');
  ui.tap = async x => {actions.push(x); render(x === 20 ? 'Empty' : 'Filled');};
  const active = session(false, undefined, 'fast', 'UI_CONTROLLER', '', 1);
  const pending = active.run('create a sheet and update one item');
  async function command(line) {
    const feed = feeds.at(-1);
    feed.emit(line + '\n');
    await settleFast();
    if (!feed.closed) feed.emit();
    await settleFast();
  }
  await settleFast();
  await command('click "Create"\nclick "Existing"');
  assert.deepEqual(actions,[20]);
  const view = () => feeds.at(-1).request.turns.at(-1).content;
  assert.match(view(),/Setup already completed: .*Create/);
  assert.match(view(),/interactions so far: 0 \/ 1/);
  await command('click "Create"');
  assert.deepEqual(actions,[20]);
  await command('click "Empty"');
  assert.match(view(),/interactions so far: 1 \/ 1/);
  assert.match(view(),/Limit reached.*Empty → Filled/);
  assert.doesNotMatch(view(),/Existing → Empty/);
  await command('click "Filled"');
  assert.match(await pending,/已观察到 1 次内容变更/);
  assert.deepEqual(actions,[20,60]);
  assert.deepEqual(plain(active.timing.contentChangesAfter),[2]);
  assert.equal(active.cycleDetected,false);
});

test('a delayed change elsewhere in a grid cannot consume the limit on local edits', async () => {
  const {session, feeds, actions, ui, page} = fastFixture();
  function render(names) {
    page.summary = names.join(' ');
    page.uiElements = {children:names.map((text, i) => ({text,className:'GridCell',
      isClickable:true,properties:{isEnabled:true},bounds:'['+i*40+',0]['+(i+1)*40+',40]',children:[]}))};
  }
  render(['Draft','Pending']);
  ui.tap = async x => {
    actions.push(x);
    render(actions.length === 1 ? ['Draft','Ready'] : ['Edited','Ready']);
  };
  const active = session(false, undefined, 'fast', 'UI_CONTROLLER', '', 1);
  const pending = active.run('edit one cell');
  await settleFast();
  for(const count of [0,1]) {
    const feed = feeds.at(-1);
    feed.emit('click "Draft"\n');
    await settleFast();
    if (!feed.closed) feed.emit();
    await settleFast();
    assert.ok(feeds.at(-1).request.turns.at(-1).content.includes('"contentChangeEvents":'+count));
  }
  feeds.at(-1).emit('done "edited"\n');
  assert.equal(await pending,'edited');
  assert.deepEqual(actions,[20,20]);
  assert.deepEqual(plain(active.timing.contentChangesAfter),[2]);
});

test('a streamed second click yields to newly exposed options on other cells', async () => {
  const {session, feeds, actions, ui, page} = fastFixture();
  const render = name => {
    page.summary = 'Origin Pending ' + name;
    page.uiElements = {children:['Origin','Pending',name].map((text, i) => ({text,className:'GridCell',
      isClickable:true,properties:{isEnabled:true},bounds:'['+i*40+',0]['+(i+1)*40+',40]',children:[]}))};
  };
  render('Other');
  ui.tap = async x => {actions.push(x); render(x === 20 ? 'Other, available' : 'Updated');};
  const active = session(), pending = active.run('assign one item');
  await settleFast();
  feeds[0].emit('click "Origin"\nclick "Pending"\n');
  await settleFast();
  assert.deepEqual(actions,[20]);
  assert.match(feeds[1].request.turns.at(-1).content, /newCellStatuses.*Other, available/);
  feeds[1].emit('click "Other, available"\n');
  await settleFast();
  feeds.at(-1).emit('done "assigned"\n');
  assert.equal(await pending,'assigned');
  assert.deepEqual(actions,[20,100]);
});

test('a focused multiline editor accepts one escaped replacement without a click or Enter', async () => {
  const {session, feeds, actions, page, ui} = fastFixture();
  const body = 'Heading\n\nFirst line\n第二行';
  page.uiElements = {className:'AXTextArea',bounds:'[0,20][400,300]',
    properties:{isFocused:true, isEnabled:true},children:[]};
  ui.setText = async value => {actions.push(value); page.summary = value;};
  const pending = session().run('write a short note');
  await settleFast();
  const request = feeds[0].request.turns.at(-1).content;
  assert.match(request, /"focusedEditor":"AXTextArea"/);
  assert.ok(request.includes('paragraph breaks as \\n'));
  feeds[0].emit('type ' + JSON.stringify(body) + '\n');
  await settleFast();
  if (!feeds[0].closed) feeds[0].emit();
  await settleFast();
  feeds.at(-1).emit('done "checked"\n');
  assert.equal(await pending,'checked');
  assert.deepEqual(actions,[body]);
});

test('missing Enter confirmation pauses the session without dispatching the key', async () => {
  const {session, feeds, actions, plugin} = fastFixture();
  const {ConfirmationRequired} = plugin.load('freefall');
  const active = session(false, async () => {throw new ConfirmationRequired('confirmation required');});
  const pending = active.run('verify form');
  await settleFast();
  feeds[0].emit('press ENTER\n');
  assert.match(await pending,/任务暂停.*confirmation required/);
  assert.equal(active.status, 'paused');
  assert.deepEqual(actions, []);
});

test('operation keeps the selected window without launching an application', async () => {
  let starts=0;
  const {tools,results}=runtime({
    Models:{async listSummaries(){return {models:[{modelId:'text',functions:['CHAT'],capabilities:{directImage:false}}]};}},
    System:{async startApp(){starts++;throw Error('must not launch');}},
    UI:{async getPageInfo(){return {scope:'window',windowId:'w',summary:'ready'};},async focusWindow(id){assert.equal(id,'w');}},
    Chat:{async call(){return {text:'done "observed"'};}},
  },undefined,{chatId:'chat',async ipc(){}});
  await tools.operate_ui({task:'read current window'});
  assert.equal(starts,0);
  assert.equal(results.at(-1).success,true);
  assert.equal(results.at(-1).data.windowId,'w');
});

test('ordinary Enter has the same semantics in task execution and direct window input', async () => {
  const keys=[];
  const {tools,results}=runtime({
    Models:{async listSummaries(){return {models:[{modelId:'text',functions:['CHAT'],capabilities:{directImage:false}}]};}},
    UI:{async focusWindow(){},async getPageInfo(){return {scope:'window',windowId:'w',summary:'focused control'};},async pressKey(key){keys.push(key);}},
    Chat:{async call(){return {text:keys.length ? 'done "confirmed"' : 'press ENTER'};}},
  },undefined,{chatId:'chat',async ipc(){}});
  await tools.operate_ui({task:'confirm the focused control',window_id:'w'});
  assert.deepEqual(keys,['ENTER']);
  assert.equal(results.at(-1).success,true);
  assert.equal(results.at(-1).data.metrics.actions,1);
});

test('local animation permits one verified hit outside the changed region', async () => {
  for (const mode of ['remote','near','moved','pixel','nearPixel']) {
    const {session, feeds, page, frame, actions, plugin} = fastFixture();
    const render = left => ({text:'Next',bounds:'['+left+',10][100,40]',isClickable:true,properties:{isEnabled:true},children:[]});
    page.uiElements = render(20);
    const run = session().run('go forward');
    await settleFast();
    frame.luma.fill(180, mode==='near'?0:mode==='nearPixel'?32:610, mode==='near'?40:mode==='nearPixel'?88:760);
    if (mode==='moved') page.uiElements = render(50);
    await plugin.poll();
    feeds[0].emit(mode==='pixel'||mode==='nearPixel'?'click 30 12\n':'click "Next"\nclick "Next"\n');
    await settleFast();
    assert.deepEqual(actions,mode==='remote'?[[60,25]]:mode==='pixel'?[[60,24]]:[],mode);
    feeds[1].emit('ask "check"\n');
    await run;
  }
});

test('a transient frame loss refreshes the observation without replaying acknowledged input', async () => {
  const {session, feeds, ui, actions} = fastFixture();
  const capture = ui.captureFrame;
  let failures = 0;
  ui.captureFrame = async full => {
    if (full && actions.length && failures === 0) {
      failures++;
      throw Object.assign(Error('no frame'), {code:'UI_NOT_READY',retryable:true});
    }
    return capture(full);
  };
  const run = session().run('inspect a button');
  await settleFast();
  feeds[0].emit('click "Inspect"\n');
  await settleFast();
  feeds[0].emit();
  await settleFast();
  assert.equal(failures,1);
  feeds[1].emit('done "verified"\n');
  assert.equal(await run,'verified');
  assert.deepEqual(actions,['Inspect']);
});

test('persistent capture loss is bounded and permissions are never retried', async () => {
  for (const denied of [false,true]) {
    const {session, feeds, ui, actions} = fastFixture();
    let count = 0;
    ui.captureFrame = async () => { count++; throw Object.assign(Error(denied?'TCC denied':'no frame'), {code:denied?'UI_PERMISSION_DENIED':'UI_NOT_READY', retryable:!denied}); };
    const run = session().run('inspect a button');
    if (denied) await assert.rejects(run,/TCC denied/);
    else assert.match(await run,/暂时无法取帧/);
    assert.equal(count,denied ? 1 : 4);
    assert.equal(feeds.length,0);
    assert.deepEqual(actions,[]);
  }
});

test('rejected alternatives cannot reset the count of unchanged acknowledged clicks', async () => {
  const {session,feeds,actions,ui}=fastFixture();
  ui.clickElement=async ({text})=>{
    if(text==='Missing') throw Object.assign(Error('missing'), {code:'UI_TARGET_NOT_FOUND', retryable:false});
    actions.push(text);
  };
  const run=session().run('select a control');
  await settleFast();
  for(const label of ['Start','Missing','Start','Missing','Start']){
    const feed=feeds.at(-1);
    feed.emit('click "'+label+'"\n');
    await settleFast();
    if(!feed.closed)feed.emit();
    await settleFast();
  }
  feeds.at(-1).emit('ask "inspect"\n');
  await run;
  assert.deepEqual(actions,['Start','Start']);
});

test('a paused controller can run again after completion in the same turn',async()=>{
  const {plugin, feeds, actions}=fastFixture();
  const results=[];
  Object.assign(plugin.context,{getChatId:()=> 'a',sendIntermediateResult(){},complete:r=>results.push(r)});
  plugin.context.Tools.Models={async listSummaries(){
    return {models:[{modelId:'vision',functions:['UI_CONTROLLER'],capabilities:{directImage:true}}]};
  }};
  const tools=plugin.load('tools');
  const run=tools.operate_ui({task:'inspect',window_id:'w'});
  await settleFast();
  feeds[0].emit('ask "verify"\n');
  await run;
  assert.equal(results.at(-1).data.status,'paused');
  await tools.complete_ui_operation({});
  const resumed=tools.operate_ui({task:'inspect again',window_id:'w'});
  await settleFast();
  assert.equal(feeds.length,2);
  feeds[1].emit('done "verified"\n');
  await resumed;
  assert.equal(results.at(-1).data.status,'completed');
  assert.deepEqual(actions,[]);
  await tools.tap({x:10,y:20});
  assert.deepEqual(actions,[[10,20]]);
  await plugin.finish('a');
});

test('whole frame invalidation starts above 20 percent and always catches resizing', () => {
  const {plugin,frame}=fastFixture();
  const {changed}=plugin.load('freefall');
  const next={...frame,luma:[...frame.luma]};
  next.luma.fill(104,0,153);
  assert.equal(changed(frame,next),false);
  next.luma[153]=104;
  assert.equal(changed(frame,next),true);
  assert.equal(changed(frame,{...frame,sourceWidth:frame.sourceWidth+1}),true);
});

test('a visual interruption keeps the same window for operate_ui but does not loop without progress',async()=>{
  const {plugin, feeds, frame, actions}=fastFixture();
  const results=[];
  Object.assign(plugin.context,{getChatId:()=> 'a',sendIntermediateResult(){},complete:r=>results.push(r)});
  plugin.context.Tools.Models={async listSummaries(){
    return {models:[{modelId:'vision',functions:['UI_CONTROLLER'],capabilities:{directImage:true}}]};
  }};
  const tools=plugin.load('tools');
  for(let retry=0;retry<2;retry++){
    const run=tools.operate_ui({task:'inspect',window_id:'w'});
    for (let i=0;i<4;i++) {
      await settleFast();
      assert.equal(feeds.length,4*retry+i+1);
      frame.luma.fill(i%2?80:180);
      for (const [id, callback] of [...plugin.timers]) { plugin.timers.delete(id); callback(); }
    }
    await run;
    const result=results.at(-1);
    assert.equal(result.data.retryable,retry===0);
    assert.match(result.message,retry===0?/再次调用 operate_ui/:/任务暂停。.*0 次输入回执。$/);
  }
  assert.deepEqual(actions,[]);
  await plugin.finish('a');
});

test('a partial tree with an unchanged dialog tolerates a remote banner but not a new dialog',async()=>{
  for (const replaced of [false,true]) {
    const {session,feeds,frame,actions,page,plugin}=fastFixture();
    const view=text=>({className:'Window',children:[
      {className:'Dialog',text,bounds:'[500,10][700,90]',children:[]}
    ]});
    page.uiElements=view('prompt');
    page.truncated=true;
    const active=session(), run=active.run('select one visible item');
    await settleFast();
    frame.luma.fill(180,610,760);
    page.summary='updated tail';
    if (replaced) page.uiElements=view('different prompt');
    await plugin.poll();
    assert.equal(feeds[0].closed,false);
    feeds[0].emit('click 30 12\n');
    await settleFast();
    assert.deepEqual(actions,replaced?[]:[[60,24]]);
    await active.stop();
    await run;
  }
});

test('an explicit no-delivery rejection can request a different action in a fresh invocation',async()=>{
  const {session,feeds,ui,actions}=fastFixture();
  ui.tap=async()=>{throw Object.assign(Error('unsupported control'), {code:'UI_INPUT_REJECTED', retryable:false});};
  const active=session(), run=active.run('inspect current window');
  for(let i=0;i<4;i++){
    await settleFast();
    feeds.at(-1).emit('click 30 12\n');
  }
  assert.match(await run,/不要重复原操作.*再次调用 operate_ui/);
  assert.equal(active.retryable,true);
  assert.deepEqual(actions,[]);
});

test('partial animated views allow one dismissal key only for the same dialog', async()=>{
  for(const changed of [false,true]){
    const {session,feeds,page,actions}=fastFixture();
    page.truncated=true;
    page.uiElements={className:'Dialog',text:'Notice',children:[]};
    const active=session(), run=active.run('dismiss the current notice');
    await settleFast();
    page.summary='different partial tail';
    if(changed) page.uiElements={...page.uiElements,text:'Another notice'};
    feeds[0].emit('press ESCAPE\n');
    await settleFast();
    assert.deepEqual(actions,changed?[]:['ESCAPE']);
    await active.stop();
    await run;
  }
});

test('fast controller is told to scroll clipped content and reobserve before aiming', async () => {
  const {session, feeds, actions, ui, page} = fastFixture();
  ui.scroll = async (...args) => { actions.push(args); page.summary = 'Target visible'; };
  const pending = session().run('find the target');
  await settleFast();
  const prompt = feeds[0].request.turns[0].content;
  assert.match(prompt, /scroll its container first/);
  assert.match(prompt, /scroll down.*X Y/);
  assert.match(prompt, /End the turn after scrolling/);
  feeds[0].emit('scroll down 120 60\nclick 1 2\n');
  await settleFast();
  if (!feeds[0].closed) feeds[0].emit();
  await settleFast();
  assert.match(feeds[1].request.turns.at(-1).content, /Target visible/);
  feeds[1].emit('done "found"\n');
  await pending;
  assert.deepEqual(actions, [['down', 240, 120, 'w']]);
});

test('standalone scroll forwards a direction and optional pane independently of swipe', async () => {
  const calls = [];
  const { tools, results } = runtime({ UI: {
    async scroll(...args) { calls.push(args); return {}; },
  } });
  await tools.scroll({ direction: 'up' });
  await tools.scroll({ direction: 'right', x: 0, y: 70 });
  assert.deepEqual(calls, [['up', undefined, undefined, undefined], ['right', 0, 70, undefined]]);
  assert.ok(results.every(result => result.success));
});

test('a clipped selector rejection allows scrolling and another click without entering read-only mode', async () => {
  const {session, feeds, ui, actions} = fastFixture();
  let attempts = 0;
  ui.clickElement = async ({text}) => {
    if (!attempts++) throw Object.assign(Error('Selected element has only a clipped edge visible; target=12-26; bounds=[455,143][492,144]'), {code:'UI_INPUT_REJECTED', retryable:false});
    actions.push(text);
    return {};
  };
  ui.scroll = async direction => { actions.push(direction); return {}; };
  const pending = session().run('choose the date');
  await settleFast();
  feeds[0].emit('click "12-26"\n');
  await settleFast();
  assert.doesNotMatch(feeds.at(-1).request.turns[0].content, /READ ONLY/);
  assert.match(feeds.at(-1).request.turns[0].content, /Scroll an offscreen or clipped target/);
  feeds.at(-1).emit('scroll up\n');
  await settleFast();
  if (!feeds.at(-1).closed) feeds.at(-1).emit();
  await settleFast();
  feeds.at(-1).emit('click "12-26"\n');
  await settleFast();
  if (!feeds.at(-1).closed) feeds.at(-1).emit();
  await settleFast();
  feeds.at(-1).emit('done "date selected"\n');
  await pending;
  assert.deepEqual(actions, ['up', '12-26']);
});


test('every input accepts a target and a rejected target never falls back to the previous window', async () => {
  const calls=[];
  const {tools,results}=runtime({UI:{
    async tap(x,y,id) {
      calls.push(id);
      if(id==='gone') throw Object.assign(Error('closed'), {code:'UI_WINDOW_UNAVAILABLE',retryable:false});
    },
    async clickElement(selector){calls.push(plain(selector));return {actionType:'click_element',effectVerified:false};},
    async focusWindow(){assert.fail('input changed the selection');},
  }});
  for (const name of ['tap','double_tap','long_press','click_element','set_input_text','press_key','scroll','swipe']) {
    assert.ok(metadata.tools.find(t=>t.name===name).parameters.some(p=>p.name==='window_id'&&!p.required));
  }
  await tools.click_element({window_id:' a ',text:'Save'});
  await tools.tap({window_id:'gone',x:1,y:1});
  await tools.tap({window_id:' ',x:1,y:1});
  assert.deepEqual(calls,[{text:'Save',window_id:'a'},'gone']);
  assert.equal(results[0].data.effectVerified,false);
  assert.equal(results[1].data.code,'UI_WINDOW_UNAVAILABLE');
  assert.equal(results[2].data.code,'INVALID_ARGUMENT');
});

test('coded errors survive reads and partial dispatch never requests a blind replay',async()=>{
  const fail=()=>{throw Object.assign(Error('transient'),{code:'UI_TIMEOUT',retryable:true});};
  let count=0;
  const {tools,results}=runtime({UI:{getPageInfo:fail,tap(){if (++count===2)fail();return {actionType:'tap'};}},System:{sleep(){}}});
  await tools.get_page_info({});
  await tools.double_tap({x:1,y:1});
  assert.deepEqual(plain(results[0].data),{code:'UI_TIMEOUT',retryable:true});
  assert.deepEqual(plain(results[1].data),{code:'UI_TIMEOUT',retryable:false,acknowledged:1,first:{actionType:'tap'}});
  assert.equal(count,2);
});
