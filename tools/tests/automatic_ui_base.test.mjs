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
  assert.equal(metadata.tools.length, 15);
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
    ['swipe', -20, 10, 100, 200, 765], ['setText', '', 'editor'],
    ['clickElement', { text: 'Save', contentDesc: 'Save file', partialMatch: true, index: 1 }],
  ]);
  assert.ok(results.every(result => result.success));
});

test('screenshots use the system capture tool and register its VFS image', async () => {
  const calls = [];
  const path = '/operitapp/data/temp/clean_on_exit/screenshots/test.png';
  const { tools, results } = runtime({ Media: {
    async registerFromPath(params) { calls.push(plain(params)); return { link: 'image:test' }; },
  } }, async (name, params) => {
    calls.push([name, plain(params)]);
    return path;
  });
  await tools.get_page_screenshot_image({});
  assert.deepEqual(calls, [['capture_screenshot', {}], { type: 'image', path }]);
  assert.deepEqual(plain(results[0].data), { file_path: path, image_link: 'image:test' });
});

test('clearing selection returns the packaged tools and indicator to the main surface', async () => {
  const plugin = indicatorRuntime({ nativeWindows: [nativeWindow('selected')] });
  const focused = [];
  const instance = runtime({ UI: {
    async focusWindow(id) { focused.push(id); return {}; },
    async getPageInfo() { return {windowId: 'active', scope: 'desktop', summary: 'Main surface'}; },
  } }, undefined, { chatId: 'chat', async ipc(channel, payload) {
    if (channel === 'ui_automation.begin') return plugin.begin(payload.chatId, payload.windowId);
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
  assert.deepEqual(plain(results[0]), { success: false, message: operation.details, data: { operation } });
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
      async update(id, options) {
        assert.ok(windows.has(id));
        windows.get(id).options = { ...windows.get(id).options, ...plain(options) };
        commands.push(['update', id, plain(options)]);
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
  ui.captureFrame = async full => ({ ...frame, luma: [...frame.luma], ...(full ? { imageLink: '<image_link id="test"/>' } : {}) });
  ui.tap = async (x, y) => { actions.push([x, y]); };
  ui.setText = async text => { actions.push(text); };
  ui.pressKey = async key => { actions.push(key); };
  ui.clickElement = async ({text}) => { actions.push(text); };
  plugin.context.Tools.Chat = {
    callStreaming(request) {
      assert.equal(request.functionType, 'UI_CONTROLLER');
      assert.match(request.turns.at(-1).content, /image_link/);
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
  const session = (preview = false, confirm = async () => true, mode = 'fast', role = mode === 'fast' ? 'UI_CONTROLLER' : 'CHAT') => new AutomationSession('w', preview, line => events.push(line), confirm, mode, role);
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
    assert.equal(await pending,'stopped');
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
  const rejected = assert.rejects(pending,/连续导航/);
  await settleFast();
  feeds[0].emit('open "Other"\n');
  await rejected;
  assert.deepEqual(actions,[]);
});

test('keypad presses reject clipped, off-window and hidden buttons before the first tap', async () => {
  for (const bounds of ['[1,1][2,20]', '[-1,1][20,20]', '[1,1][810,21]', '[0,0][0,0]', 'hidden']) {
    const {session, feeds, actions, page} = fastFixture();
    page.uiElements = navPanel('1','2');
    if (bounds === 'hidden') page.uiElements.children[1].properties.isVisible = false;
    else page.uiElements.children[1].bounds = bounds;
    const pending = session().run('press both');
    const rejected = assert.rejects(pending,/按键/);
    await settleFast();
    assert.match(feeds[0].request.turns[0].content, /ALREADY running/);
    feeds[0].emit('keys "12"\n');
    await rejected;
    assert.deepEqual(actions,[]);
  }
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
      const rejected = assert.rejects(pending,kind === 'limit' ? /16/ : /按键/);
      feeds[0].emit(kind === 'limit' ? 'keys "11111111111111111"\n' : 'keys "1+3="\n');
      await rejected;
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
    assert.deepEqual(plain(selector), {resourceId:'calculator:id/digit_7'});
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

test('a failed corrected action reports the revision without replaying the superseded command', async () => {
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
  await running;
  assert.equal(results[0].success, false);
  assert.match(results[0].message, /请点击数字七.*\n执行结果：无法执行/);
  assert.doesNotMatch(results[0].message, /<image_link/);
  assert.deepEqual(actions, []);
  assert.equal((await call({chatId:'c'})).id, null);
});

test('a failed fast operation cannot be restarted or replaced by basic tools until this chat finishes', async () => {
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
  feeds[0].emit('invalid\n');
  await run;
  assert.equal(results.at(-1).success,false);
  await tools.complete_ui_operation({});
  await tools.tap({x:10,y:20});
  assert.match(results.at(-1).message,/本轮 UI 自动化已停止/);
  await tools.operate_ui({task:'repeat',package_name:'example.app'});
  assert.match(results.at(-1).message,/本轮 UI 自动化已停止/);
  assert.deepEqual(actions,[]);
  chatId = 'b';
  await tools.tap({x:30,y:40});
  await plugin.finish('a');
  chatId = 'a';
  await tools.tap({x:50,y:60});
  assert.deepEqual(actions,[[30,40],[50,60]]);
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
  await assert.rejects(session(false, undefined, 'serial').run('type 88'), /未推进/);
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
  assert.deepEqual(actions, [{ resourceId: 'calc:id/digit_7' }]);
});

test('serial mode rejects multiple commands and never applies an answer after stop', async () => {
  const { session, actions, plugin } = fastFixture();
  plugin.context.Tools.Chat.call = async () => ({text: 'click "Search"\npress BACK'});
  await assert.rejects(session(false, undefined, 'serial').run('test'), /无法执行/);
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

test('a full keypad sequence stays in one turn and the next frame verifies without replay', async () => {
  const {session, feeds, actions, ui} = fastFixture();
  let num = 0;
  const capture = ui.captureFrame;
  ui.captureFrame = async full => {
    const frame = await capture(full);
    if (full) frame.imageLink = '<image_link id="frame-' + (++num) + '"/>';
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

test('frame monitor cancels an outstanding model pull before the first input', async () => {
  const { session, actions, feeds, frame, plugin } = fastFixture();
  const run = session().run('read an item');
  const rejected = assert.rejects(run, /界面已变化/);
  await settleFast();
  frame.luma.fill(180);
  await plugin.poll();
  await rejected;
  assert.equal(actions.length, 0);
  assert.equal(feeds[0].closed, true);
  assert.equal(plugin.timers.size, 0);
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
  assert.deepEqual(plain(active.metrics), {observations:2,actions:11,longestBatch:11,interruptions:0});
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
    frame.luma.fill(220,0,kind === 'overlay' ? 220 : 40);
    await plugin.poll();
    if (kind === 'coordinate') {
      feeds[0].emit('click "X"\nclick 4 4\n');
      await settleFast();
    }
    assert.equal(feeds[0].closed,true,kind);
    assert.deepEqual(actions,['X']);
    feeds[1].emit('ask "changed"\n');
    assert.equal(await pending,'changed');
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
  assert.equal(await run, 'dialog appeared');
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
  await assert.rejects(run, /坐标/);
  assert.deepEqual(actions, ['搜索']);
});

test('status chooses the effective UI model and explains serial operation without controls or screenshots', async () => {
  for (const directImage of [true, false]) {
    const { context, routes } = indicatorRuntime();
    context.Tools.Models = { async listSummaries() { return {models:[
      {modelId:'unused', capabilities:{directImage:true}},
      {modelId:'bound', functions:['CHAT','UI_CONTROLLER'], capabilities:{directImage}},
    ]}; } };
    context.module = { exports: { default: routes.get('quick').screen } };
    vm.runInContext(readSdkScript('ToolPkgComposeDslBridge.rs'), context);
    vm.runInContext(wrapComposeScript(), context);
    const fixture = composeStreamFixture(context);
    fixture.adapt();
    await context.__operit_render_compose_dsl({});
    await settleFast();
    await context.__operit_render_compose_dsl({ __operit_update_inputs: true });
    const tree = JSON.stringify(fixture.latest.tree);
    assert.match(tree, /回到主对话/);
    assert.doesNotMatch(tree, /TextField|打开控制窗|unused/);
    assert.match(tree, /bound/);
    assert.match(tree, directImage ? /快速流式/ : /未启用图片输入/);
  }
});

test('main chat opens and operates the new app window with the configured text model', async () => {
  const calls = [];
  const existing = {...nativeWindow('existing'),packageName:'example.calc'};
  const windows = [existing];
  const {tools, results} = runtime({
    Models: {async listSummaries() {return {models:[{modelId:'text',functions:['CHAT'],capabilities:{directImage:false}}]};}},
    System: {async startApp(packageName) { windows.push({...nativeWindow('new'), packageName}); return {success:true}; }},
    UI: {
      async listWindows() {return {windows};},
      async focusWindow(id) {calls.push(id);},
      async getPageInfo() {return {scope:'window',windowId:'new',summary:'7'};},
      async clickElement({text}) {calls.push(text);},
    },
    Chat: {async call() {return {text:calls.length===1 ? 'click "7"' : 'done "ok"'};}},
  },undefined,{chatId:'test',async ipc() {}});
  await tools.operate_ui({task:'enter 7',package_name:'example.calc'});
  assert.deepEqual(calls,['new','7',undefined]);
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
  }, Media: { async registerFromPath() { return { link: 'image:test' }; } } },
  async () => { calls.push('capture'); return '/test.png'; }, { chatId: 'chat' });
  installIpc(instance.context, 'sandbox', async (owner, caller, target, kind, channel, payload) => {
    assert.equal(owner, manifest.toolpkg_id);
    assert.equal(kind, 'main');
    try {
      const value = await plugin.context.__operitInvokeToolPkgIpcLocal(channel, payload, caller);
      return { success: true, value };
    } catch (error) { return { success: false, message: error.message }; }
  });
  await instance.tools.list_windows({});
  await instance.tools.get_page_info({});
  await instance.tools.get_page_screenshot_image({});
  await instance.tools.complete_ui_operation({});
  assert.deepEqual(calls, ['list', 'tree', 'capture']);
  assert.ok(instance.results.every(result => result.success), JSON.stringify(instance.results));
  assert.deepEqual(plugin.commands.map(([command]) => command), ['open', 'close']);
});

test('the fast sidebar and automatic indicator have independent surfaces across foreground changes', async () => {
  const plugin = indicatorRuntime();
  assert.deepEqual([...plugin.routes.keys()], ['quick', 'indicator']);
  assert.equal(plugin.navigation.get('main_sidebar_plugins'), plugin.routes.get('quick').route);
  assert.notEqual(plugin.routes.get('quick').route, plugin.routes.get('indicator').route);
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

test('the indicator route renders host-animated glow with a separate activity orb', async () => {
  const { context, routes } = indicatorRuntime();
  context.module = { exports: { default: routes.get('indicator').screen } };
  vm.runInContext(readSdkScript('ToolPkgComposeDslBridge.rs'), context);
  vm.runInContext(wrapComposeScript(), context);
  const fixture = composeStreamFixture(context);
  fixture.adapt();
  await context.__operit_render_compose_dsl({ executionContextKey: 'automation-preview' });
  const tree = fixture.latest.tree;
  assert.equal(tree.type, 'Box');
  assert.equal(tree.props.fillMaxSize, true);
  assert.equal(tree.children[0].props.fillMaxSize, true);
  assert.equal(tree.children[0].type, 'GlowBorder');
  assert.ok(tree.children[0].props.glowWidth > tree.children[0].props.strokeWidth * 5);
  assert.ok(tree.children[0].props.durationMillis > 0);
  assert.equal(tree.children[1].children[0].type, 'CircularProgressIndicator');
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
  assert.equal(plugin.commands[0][1].options.screenBounds.left, 120);
  await plugin.finish('chat');
  assert.equal(plugin.timers.size, 0);
});

test('packaged focus and snapshots propagate the selected and actual active windows through IPC', async () => {
  const plugin = indicatorRuntime({ nativeWindows: [nativeWindow('a'), nativeWindow('b')] });
  const instance = runtime({ UI: {
    async focusWindow(id) {
      assert.equal(id, 'a');
      assert.ok([...plugin.windows.values()].some(window => window.options?.screenBounds));
      return {};
    },
    async getPageInfo() { return { windowId: 'b', scope: 'window', summary: 'Selected window B' }; },
  } }, undefined, { chatId: 'chat', async ipc(channel, payload) {
    if (channel === 'ui_automation.begin') return plugin.begin(payload.chatId, payload.windowId);
    return plugin.complete(payload.chatId, payload.closeWindows);
  } });
  await instance.tools.focus_window({ window_id: 'a' });
  const first = plugin.commands[0][1].id;
  await instance.tools.get_page_info({});
  assert.ok(!plugin.windows.has(first));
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
