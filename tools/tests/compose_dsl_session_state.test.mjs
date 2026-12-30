import { readSdkScript, wrapComposeScript } from "../../plugins/tools/compose_scripts.mjs";
import { composeStreamFixture } from './support/compose_stream_fixture.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import test from 'node:test';
import { compileComposeModule } from '../../plugins/tools/compile_compose_module.mjs';

const root = new URL('../../core/crates/plugin/sdk/src/toolpkg/', import.meta.url);
/** Extracts the exact production SDK string without building an application. */
function embedded(name) { return readSdkScript(name); }
/** Starts a genuine compiled SDK screen in an isolated JS session. */
function session(source, { forbidCompilation = false, captureLog = null } = {}) {
  const events = [];
  let rootId;
  let revision = 0;
  const context = vm.createContext({ console: captureLog ? { ...console, log: captureLog } : console, module: { exports: {} },
    __operit_call_runtime_ref: {
      /** Receives each commit synchronously before the host polls command completion. */
      sendComposeResponse() { throw new Error("Fixture sink must be attached before execution"); }
    } });
  context.__operitInvokeHostAsync = async (binding, args, decode) => decode(await binding("fixture", ...args));
  context.exports = context.module.exports;
  vm.runInContext(readFileSync(new URL('vendor/acorn.js', root), 'utf8'), context);
  context.__operitAcorn = context.module.exports;
  context.module = { exports: {} };
  vm.runInContext(embedded('ToolPkgComposeDslBridge.rs'), context);
  if (forbidCompilation) {
    context.__operitAcorn.parse = () => { throw Error('Artifact parsed at runtime'); };
    context.OperitComposeCompiler.compile = () => { throw Error('Artifact lowered at runtime'); };
  }
  const fixture = composeStreamFixture(context, { projectTree: false, inspectStorage: false,
    /** Retains every real stream response for storage and revision assertions. */
    onResponse(_phase, response) {
      if (response.update) {
        response.nodes = Array.from(fixture.nodes.values());
        rootId = response.update.root.instanceId + "#" + response.update.root.node;
      }
      events.push(response);
    },
  });
  let rawAction;
  /** Re-evaluates the wrapper as the host does when a script is loaded again. */
  function install(script) {
    const compiled = context.OperitComposeCompiler.prepare(script, 'state-lifecycle');
    vm.runInContext(wrapComposeScript(compiled), context);
    rawAction = context.__operit_dispatch_compose_dsl_action;
    fixture.adapt();
  }
  install(source);
  return { context, events, install,
    /** Sends the transport ID captured by the host before a subsequent UI commit. */
    hostAction(id) { return rawAction({ __action_id: id }); },
    /** Renders or updates the explicitly identified retained session. */
    render(options = {}) { const response = context.__operit_render_compose_dsl({ executionContextKey: 'page-a', ...options }); return response; },
    /** Starts a command while leaving its completion unconsumed, as independent Rust tasks can do. */
    beginAction(name, payload) {
      const tree = fixture.nodes.get(rootId);
      return rawAction({ actionId: tree.props[name].__actionId, payload });
    },
    /** Invokes the currently mounted action from its last delivered node record. */
    async action(name, payload) {
      const tree = fixture.nodes.get(rootId);
      const response = await context.__operit_dispatch_compose_dsl_action({ actionId: tree.props[name].__actionId, payload });
      return response;
    },
  };
}
/** Rejects snapshots and proves normal response traversal cannot touch JS-only values. */
function noSnapshot(response) {
  assert.equal(Object.hasOwn(response, 'state'), false);
  assert.equal(Object.hasOwn(response, 'memo'), false);
  assert.ok(JSON.stringify(response).length < 10000);
}
/** Resolves a transaction root for assertion-only program projections. */
function rootAddress(update) { return update.root.instanceId + "#" + update.root.node; }
const screen = `module.exports.default = function(ctx) {
  const [count, setCount] = ctx.useState('count', 0);
  const [object] = ctx.useState('object', { nested: { value: 1 }, list: [1, 2] });
  const ref = ctx.useRef('ref', { value: 1 });
  const memo = ctx.useMemo('memo', () => ({ value: 7 }), []);
  const [mutable, setMutable] = ctx.useMutable('mutable', 0);
  globalThis.captured = { object, ref, memo };
  return ctx.UI.Column({
    edit: next => { setCount(next); return next; },
    editAsync: async next => { setCount(next); await Promise.resolve(); await Promise.resolve(); return next; },
    mutate: () => { object.nested.value++; object.list.push(3); delete object.list[0]; ref.current.value++; memo.value++; setMutable(mutable + 1); },
    wait: async () => { await new Promise(resolve => { globalThis.release = resolve; }); ref.current.value++; setCount(9); return ref.current.value; },
    fail: async () => { setCount(6); throw Error('intentional action error'); },
    inspect: () => ({ count, nested: object.nested.value, ref: ref.current.value, memo: memo.value, mutable }),
  }, [ctx.UI.Text({ text: String(count) })]);
};`;

/** Leaves the entry opaque, as bundled plugins do when they delegate to a screen helper. */
const opaqueAsyncScreen = `
  function screen(ctx) {
    globalThis.renderCount = (globalThis.renderCount || 0) + 1;
    const [count, setCount] = ctx.useState('count', 0);
    const ref = ctx.useRef('final-value', 'initial');
    globalThis.publish = () => setCount(count + 1);
    return ctx.UI.Column({
      wait: async change => {
        if (change) setCount(count + 1);
        ref.current = 'pending';
        await new Promise(resolve => { globalThis.release = resolve; });
        ref.current = 'finished';
      }
    }, [ctx.UI.Text({ text: String(count) + ':' + ref.current })]);
  }
  module.exports.default = ctx => screen(ctx);
`;

/** Drains scheduled JS work while the controlled action stays blocked on its own gate. */
async function drainComposeJobs() {
  await new Promise(resolve => setImmediate(resolve));
}

test('eager and final evaluations preserve asynchronous progress in untracked refs', async () => {
  const s = session(opaqueAsyncScreen);
  s.render();
  assert.equal(s.context.renderCount, 1);
  const action = s.action('wait', false);
  await drainComposeJobs();
  assert.equal(s.context.renderCount, 2);
  assert.ok(s.events.some(event => event.nodes.some(node => node.props.text === '0:pending')));
  s.context.release();
  const result = await action;
  assert.equal(s.context.renderCount, 3);
  assert.ok(result.nodes.some(node => node.props.text === '0:finished'));
});

test('state progress streams and a host render consumes queued state invalidations', async () => {
  for (const consumeWithHostRender of [false, true]) {
    const s = session(opaqueAsyncScreen);
    s.render();
    const action = s.action('wait', !consumeWithHostRender);
    await drainComposeJobs();
    assert.equal(s.context.renderCount, 2);
    if (consumeWithHostRender) {
      s.context.publish();
      s.render();
      await drainComposeJobs();
    }
    const expected = consumeWithHostRender ? 3 : 2;
    assert.equal(s.context.renderCount, expected, 'consumed state invalidations must not force another root execution');
    assert.ok(s.events.some(event => event.nodes.some(node => node.props.text === '1:pending')),
      'pending asynchronous actions must still publish their actual state progress');
    s.context.release();
    const result = await action;
    assert.equal(s.context.renderCount, expected + 1);
    assert.ok(result.nodes.some(node => node.props.text === '1:finished'));
  }
});

test('intermediate commits preserve direct node mutations before an asynchronous wait', async () => {
  const s = session(`
    function screen(ctx) {
      globalThis.renderCount = (globalThis.renderCount || 0) + 1;
      const node = ctx.useRef('node', null);
      if (!node.current) node.current = ctx.UI.Text({ text: 'initial' });
      return ctx.UI.Column({ wait: async () => {
        node.current.props.text = 'pending';
        await new Promise(resolve => { globalThis.release = resolve; });
        node.current.props.text = 'finished';
      } }, [node.current]);
    }
    module.exports.default = ctx => screen(ctx);
  `);
  s.render();
  const action = s.action('wait');
  await drainComposeJobs();
  assert.equal(s.context.renderCount, 2);
  assert.ok(s.events.some(event => event.nodes.some(node => node.props.text === 'pending')));
  s.context.release();
  const result = await action;
  assert.equal(s.context.renderCount, 3);
  assert.ok(result.nodes.some(node => node.props.text === 'finished'));
});

test('retained responses never read large state or memo, including intermediate events', async () => {
  const s = session(screen);
  noSnapshot(s.render({ state: { huge: 'x'.repeat(4 * 1024 * 1024) } }));
  vm.runInContext(`
    Object.defineProperty(__operit_compose_bundle.stateStore, 'poison', { enumerable: true, get() { throw Error('state exported'); } });
    Object.defineProperty(__operit_compose_bundle.memoStore, 'poison', { enumerable: true, get() { throw Error('memo exported'); } });
    __operit_compose_bundle.memoStore.pending = Promise.resolve(1);
    __operit_compose_bundle.memoStore.callback = () => 2;
    __operit_compose_bundle.memoStore.cycle = __operit_compose_bundle.memoStore;
  `, s.context);
  noSnapshot(s.render());
  noSnapshot(await s.action('editAsync', 3));
  assert.ok(s.events.length > 0);
  s.events.forEach(noSnapshot);
});

test('nested mutations, refs and memo keep object identity through actions and same-context script reload', async () => {
  const s = session(screen); s.render();
  const bundle = s.context.__operit_compose_bundle;
  const { object, ref, memo } = s.context.captured;
  await s.action('mutate');
  s.install(screen);
  const response = s.render({ state: { count: -1 }, memo: { ref: { current: -1 } } });
  noSnapshot(response);
  assert.equal(s.context.__operit_compose_bundle, bundle);
  assert.equal(s.context.captured.object, object);
  assert.equal(s.context.captured.ref, ref);
  assert.equal(s.context.captured.memo, memo);
  assert.equal(ref.current.value, 2); assert.equal(memo.value, 8);
  assert.equal(object.nested.value, 2); assert.equal(object.list.length, 3);
  assert.equal(0 in object.list, false);
  assert.equal(response.update.reset, false);
  assert.equal((await s.action('inspect')).actionResult.mutable, 1);
});

test('compiled state consumers observe explicit host input updates', () => {
  const s = session(`module.exports.default = function(ctx) {
    const [label] = ctx.useState('label', 'initial');
    return ctx.UI.Text({ text: label });
  };`);
  s.render();
  const response = s.render({ __operit_update_inputs: true, __operit_input_state: { label: 'host change' } });
  assert.ok(response.nodes.some(node => node.props.text === 'host change'));
  noSnapshot(response);
});

test('host input updates automatically await the current root lifecycle in the same command', async () => {
  const s = session(`module.exports.default = function(ctx) {
    const [label] = ctx.useState('label', 'initial');
    const [loaded, setLoaded] = ctx.useState('loaded', 'not loaded');
    const calls = ctx.useRef('calls', []);
    globalThis.inputCalls = calls.current;
    return ctx.UI.Column({ onInputsChanged: async () => {
      calls.current.push(label);
      await Promise.resolve();
      setLoaded('loaded ' + label);
    } }, ctx.UI.Text({ text: loaded }));
  };`);
  s.render();
  assert.equal(s.context.inputCalls.length, 0, 'Initial mounting belongs to onLoad');
  const response = await s.render({ __operit_update_inputs: true, __operit_input_state: { label: 'new chat' } });
  assert.deepEqual(Array.from(s.context.inputCalls), ['new chat']);
  assert.ok(response.nodes.some(node => node.props.text === 'loaded new chat') ||
    s.events.some(event => event.nodes?.some(node => node.props.text === 'loaded new chat')));
  noSnapshot(response);
  await s.render({ __operit_update_inputs: true, __operit_input_state: { label: 'second chat' } });
  assert.deepEqual(Array.from(s.context.inputCalls), ['new chat', 'second chat']);
});

test('input lifecycle failures reject the input command and keep the live context usable', async () => {
  const s = session(`module.exports.default = function(ctx) {
    const [fail] = ctx.useState('fail', false);
    const [count, setCount] = ctx.useState('count', 0);
    return ctx.UI.Column({ onInputsChanged: async () => {
      if (fail) throw Error('input refresh failed');
      setCount(count + 1);
    } }, ctx.UI.Text({ text: String(count) }));
  };`);
  s.render();
  await assert.rejects(Promise.resolve().then(() => s.render({ __operit_update_inputs: true,
    __operit_input_state: { fail: true } })), /input refresh failed/);
  const response = await s.render({ __operit_update_inputs: true, __operit_input_state: { fail: false } });
  assert.ok(s.events.some(event => event.nodes?.some(node => node.props.text === '1')));
  noSnapshot(response);
});

test('pending action survives same-context script reload without cloning its ref or Promise', async () => {
  const s = session(screen); s.render();
  const ref = s.context.captured.ref;
  const pending = s.action('wait');
  s.install(screen); s.render();
  assert.equal(s.context.captured.ref, ref);
  s.context.release();
  noSnapshot(await pending);
  assert.equal(ref.current.value, 2);
  assert.equal((await s.action('inspect')).actionResult.count, 9);
});

test('action rejection does not discard live state or prevent the next action', async () => {
  const s = session(screen); s.render();
  await assert.rejects(s.action('fail'), /intentional action error/);
  assert.equal((await s.action('inspect')).actionResult.count, 6);
  noSnapshot(await s.action('edit', 10));
});

test('different execution context and fresh engine do not inherit another page state', async () => {
  const s = session(screen); s.render(); await s.action('edit', 12);
  const old = s.context.__operit_compose_bundle;
  assert.equal(s.render({ executionContextKey: 'page-b' }).update.reset, true);
  assert.notEqual(s.context.__operit_compose_bundle, old);
  assert.equal((await s.action('inspect')).actionResult.count, 0);
  const fresh = session(screen); fresh.render();
  assert.equal((await fresh.action('inspect')).actionResult.count, 0);
});

test('no-render action returns its result without state or memo', async () => {
  const s = session(screen); s.render();
  const response = await s.action('inspect', { __no_render: true });
  noSnapshot(response);
  assert.equal(Object.hasOwn(response, 'update'), false);
  assert.equal(response.actionResult.memo, 7);
});

test('every DSL command uses only its owned stream and never exports storage', async () => {
  const s = session(screen);
  const initial = s.render();
  noSnapshot(initial);
  const result = await s.action('edit', 5);
  noSnapshot(result);
  assert.ok(result.update);
  assert.equal(s.context.__operit_compose_bundle.stateStore.count, 5);
});

test('host input update cannot reuse a different execution context', () => {
  const s = session(screen); s.render();
  const previous = s.context.__operit_compose_bundle;
  const response = s.render({ executionContextKey: 'page-b', __operit_update_inputs: true, __operit_input_state: { count: 42 } });
  assert.notEqual(s.context.__operit_compose_bundle, previous);
  assert.equal(response.update.reset, true);
  assert.equal(s.context.__operit_compose_bundle.stateStore.count, 42);
});

test('same-entry render refreshes environment-dependent compiled expressions', () => {
  const s = session(`module.exports.default = function(ctx) {
    const [value] = ctx.useState('value', 0);
    const color = ctx.MaterialTheme.colorScheme.primary;
    return ctx.UI.Text({ text: value, color });
  };`);
  s.render();
  const bundle = s.context.__operit_compose_bundle;
  bundle.ctx.MaterialTheme.colorScheme.primary = '#ff102030';
  const response = s.render();
  assert.equal(s.context.__operit_compose_bundle, bundle);
  assert.ok(response.nodes.some(node => node.props.color === '#ff102030'));
  assert.ok(s.context.OperitComposeReactive.metrics(bundle.ctx).rootRuns >= 2);
});

for (const [name, registry, argumentsSource] of [
  ['UI alias', 'UI.WebView', '{ ...props }'],
  ['computed UI constructor', 'ctx.UI[type]', 'props'],
  ['spread UI arguments', 'ctx.UI.WebView', '...[props]'],
]) {
  /** Keeps queued WebView events callable across redraws through each dynamic construction path. */
  test(`${name} retains its live WebView callback through repeated console events`, async () => {
    const s = session(`module.exports.default = function(ctx) {
      var UI = ctx.UI;
      var type = 'WebView';
      var count = ctx.useState('count', 0);
      var props = { key: 'jinli-flow', html: '<html></html>',
        /** Models Jinli's console event callback and observes its latest render closure. */
        onConsoleMessage: function(event) {
          if (event.message === 'JL_COVER_DONE') count[1](count[0] + 1);
          return count[0];
        }
      };
      return UI.Box({}, [${registry}(${argumentsSource})]);
    };`);
    const initial = s.render();
    const webview = initial.nodes.find(node => node.nodeType === 'WebView');
    const actionId = webview.props.onConsoleMessage.__actionId;
    for (let index = 0; index < 6; index++) {
      const response = await s.context.__operit_dispatch_compose_dsl_action({
        actionId, payload: { message: index % 2 === 0 ? 'JL_COVER_TAP' : 'JL_COVER_DONE' },
      });
      assert.equal(response.actionResult, Math.floor(index / 2));
      const current = response.nodes.find(node => node.nodeType === 'WebView');
      assert.equal(current.id, webview.id);
      assert.equal(current.props.onConsoleMessage.__actionId, actionId);
      assert.equal(response.update.removed.length, 0);
    }
    assert.equal(s.context.__operit_compose_bundle.stateStore.count, 3);
    const refreshed = s.render({ __operit_update_inputs: true, __operit_input_state: { count: 9 } });
    assert.equal(refreshed.nodes.find(node => node.nodeType === 'WebView').props.onConsoleMessage.__actionId, actionId);
    assert.equal((await s.context.__operit_dispatch_compose_dsl_action({ actionId, payload: { message: 'inspect' } })).actionResult, 9);
  });
}

/** Preserves separate event slots for dynamic occurrences while refreshing their current row closures. */
test('dynamic UI occurrences keep independent callbacks across a row reorder', async () => {
  const s = session(`module.exports.default = function(ctx) {
    var UI = ctx.UI;
    var rows = ctx.useState('rows', ['first', 'second']);
    return UI.Column({}, rows[0].map(
      /** Builds independently owned callbacks through the public dynamic UI registry. */
      function(row) { return UI.Button({ text: row,
        /** Reports the row captured by the latest composition. */
        onClick: function() { return row; }
      }); }
    ));
  };`);
  const initial = s.render();
  const ids = initial.nodes.filter(node => node.nodeType === 'Button').map(node => node.props.onClick.__actionId);
  assert.notEqual(ids[0], ids[1]);
  s.render({ __operit_update_inputs: true, __operit_input_state: { rows: ['second', 'first'] } });
  assert.equal((await s.context.__operit_dispatch_compose_dsl_action({ actionId: ids[0] })).actionResult, 'second');
  assert.equal((await s.context.__operit_dispatch_compose_dsl_action({ actionId: ids[1] })).actionResult, 'first');
});

/** Expires removed dynamic sources so retaining live identities cannot keep detached callbacks callable. */
test('removed dynamic UI callbacks expire and a returning branch gets a fresh address', async () => {
  const s = session(`module.exports.default = function(ctx) {
    var UI = ctx.UI;
    var visible = ctx.useState('visible', true);
    return UI.Box({
      /** Toggles the source branch without changing the root event owner. */
      toggle: function() { visible[1](!visible[0]); }
    }, [visible[0] ? UI.WebView({ key: 'jinli-flow',
      /** Identifies the currently mounted dynamic WebView source. */
      onConsoleMessage: function() { return 'live'; }
    }) : UI.Text({ text: 'hidden' })]);
  };`);
  const initial = s.render();
  const webview = initial.nodes.find(node => node.nodeType === 'WebView');
  const expired = webview.props.onConsoleMessage.__actionId;
  const hidden = await s.action('toggle');
  assert.ok(hidden.update.removed.includes(webview.id.split('#')[0]));
  assert.throws(() => s.context.__operit_dispatch_compose_dsl_action({ actionId: expired }), /compose action not found/);
  const before = s.events.length;
  assert.equal(await s.hostAction(expired), null);
  assert.equal(s.events.length, before + 1);
  assert.deepEqual(s.events.at(-1), { navigationCommands: [] });
  assert.throws(() => s.hostAction('__action_999999'), /compose action not found/);
  const restored = await s.action('toggle');
  const current = restored.nodes.find(node => node.nodeType === 'WebView').props.onConsoleMessage.__actionId;
  assert.notEqual(current, expired);
  await s.hostAction(current);
  assert.equal(s.events.at(-1).actionResult, 'live');
});

/** Loads the same controller registration pattern used by the character-card HTML screen. */
function webViewSession() {
  const commands = [];
  const s = session(`module.exports.default = function(ctx) {
    const [ready, setReady] = ctx.useState('ready', false);
    const controller = ctx.createWebViewController('character-memory-web');
    globalThis.controller = controller;
    return ctx.UI.Box({ onLoad: function() {
      controller.addJavascriptInterface('CharacterMemoryHost', {
        currentTheme: () => 'dark', request: value => value
      });
      setReady(true);
    } }, ready ? ctx.UI.WebView({ controller, url: 'https://characters.operit.local/' }) : ctx.UI.Text({text:'loading'}));
  };`);
  /** Records the structured Host command without serializing its callback descriptors. */
  s.context.__operitNativeComposeWebViewControllerCommandSuspend = async function(_owner, command) {
    commands.push(command); return {success:true, data:null};
  };
  return {s, commands};
}

test('WebView interface action survives onLoad intermediate and final retained commits', async () => {
  const {s, commands} = webViewSession(); s.render(); await s.action('onLoad'); await drainComposeJobs();
  const id = commands[0].payload.object.currentTheme.__actionId;
  assert.match(id, /^__action_[0-9]+$/);
  for (let index = 0; index < 5; index++) {
    const response = await s.context.__operit_dispatch_compose_dsl_action({actionId:id});
    assert.equal(response.actionResult, 'dark'); noSnapshot(response);
  }
});

test('WebView interface replacement keeps method IDs and releases removed methods explicitly', async () => {
  const {s, commands} = webViewSession(); s.render(); await s.action('onLoad'); await drainComposeJobs();
  const initial = commands[0].payload.object;
  vm.runInContext("controller.addJavascriptInterface('CharacterMemoryHost', {currentTheme: () => 'light'})", s.context);
  await drainComposeJobs();
  assert.equal(commands[1].payload.object.currentTheme.__actionId, initial.currentTheme.__actionId);
  assert.equal(s.context.__operit_compose_bundle.invokeAction(initial.currentTheme.__actionId), 'light');
  assert.throws(() => s.context.__operit_compose_bundle.invokeAction(initial.request.__actionId), /compose action not found/);
  s.render();
  assert.equal(s.context.__operit_compose_bundle.invokeAction(initial.currentTheme.__actionId), 'light');
  s.context.controller.removeJavascriptInterface('CharacterMemoryHost');
  await drainComposeJobs();
  assert.throws(() => s.context.__operit_compose_bundle.invokeAction(initial.currentTheme.__actionId), /compose action not found/);
});

test('packaged character memory graph keeps its load callback after HTML path refresh', async () => {
  const source = readFileSync(new URL('../../plugins/packages/buildin/character_cards/dist/ui/main/index.ui.js', import.meta.url), 'utf8');
  const commands = [];
  const s = session(source + `
    module.exports = {default: function(ctx) {
      return renderMemoryGraph(ctx, 'fixture-graph', {
        data: {graph: {nodes: [], edges: []}, items: []}
      }, () => {}, error => { throw Error(error); });
    }};
  `);
  /** Captures production interface descriptors crossing the structured Host boundary. */
  s.context.__operitNativeComposeWebViewControllerCommandSuspend = async function(_owner, command) {
    commands.push(command); return {success:true, data:null};
  };
  s.context.ToolPkg = {
    /** Supplies a fixture resource path without reading personal application data. */
    async readResource() { return '/fixture/character-memory.html'; },
  };
  const initial = s.render({theme:{brightness:'dark', colors:{primary:'#ff102030'}}});
  const loader = initial.nodes.find(node => node.props.key === 'memory-graph-loader');
  const frame = await s.context.__operit_dispatch_compose_dsl_action({actionId: loader.props.onLoad.__actionId});
  await drainComposeJobs();
  assert.ok(frame.nodes.some(node => node.nodeType === 'WebView'));
  const methods = commands[0].payload.object;
  for (let index = 0; index < 5; index++) {
    const response = await s.context.__operit_dispatch_compose_dsl_action({actionId:methods.load.__actionId, payload:[]});
    assert.equal(response.actionResult.data.items.length, 0);
    noSnapshot(response);
  }
});


test('Host-rejected interface replacement preserves its last accepted callbacks', async () => {
  const {s, commands} = webViewSession(); s.render(); await s.action('onLoad'); await drainComposeJobs();
  const id = commands[0].payload.object.currentTheme.__actionId;
  s.context.__operitNativeComposeWebViewControllerCommandSuspend =
    /** Rejects the transport call before any interface descriptor is accepted. */
    function() { throw new Error('Host rejected interface command'); };
  await assert.rejects(s.context.controller.addJavascriptInterface('CharacterMemoryHost', {currentTheme: () => 'light'}), /Host rejected interface command/);
  assert.equal(s.context.__operit_compose_bundle.invokeAction(id), 'dark');
  await assert.rejects(s.context.controller.removeJavascriptInterface('CharacterMemoryHost'), /Host rejected interface command/);
  assert.equal(s.context.__operit_compose_bundle.invokeAction(id), 'dark');
});


test('session commits remain contiguous when a previous command completion is not consumed', async () => {
  const s = session(screen); s.render();
  const unreadCompletion = await s.beginAction('edit', 1);
  await s.action('editAsync', 2);
  assert.equal(unreadCompletion, null, 'stream commands must not return a second copy of a committed UI response');
  const revisions = s.events.map(event => event.update.revision);
  assert.ok(revisions.length >= 4, 'initial, intermediate and final commits must all use the same stream');
  assert.deepEqual(revisions, Array.from({length: revisions.length}, (_, index) => index + 1));
});

/** Replays the same ownership/lifecycle behavior through both compiler entry paths. */
for (const precompiled of [false, true]) {
  test(`DSL ${precompiled ? 'build artifact' : 'legacy source'} preserves state, async actions, reloads and page isolation`, async () => {
    const code = precompiled ? compileComposeModule(screen, 'state-lifecycle') : screen;
    const s = session(code, { forbidCompilation: precompiled });
    s.render();
    const captured = s.context.captured;
    await s.action('editAsync', 4);
    await s.action('mutate');
    assert.equal((await s.action('inspect')).actionResult.count, 4);
    const pending = s.beginAction('wait');
    while (!s.context.release) await Promise.resolve();
    s.install(code);
    s.render();
    assert.equal(s.context.captured.ref, captured.ref);
    s.context.release();
    await pending;
    assert.equal((await s.action('inspect')).actionResult.count, 9);
    await assert.rejects(() => s.action('fail'), /intentional action error/);
    assert.equal((await s.action('edit', 7)).actionResult, 7);
    const other = session(code, { forbidCompilation: precompiled });
    other.render();
    assert.equal((await other.action('inspect')).actionResult.count, 0);
    s.events.forEach(noSnapshot);
  });
  test(`DSL ${precompiled ? 'build artifact' : 'legacy source'} refreshes partitioned lexical state dependencies`, async () => {
    const raw = `module.exports.default = function(ctx) {
      const [count, setCount] = ctx.useState('count', 0);
      const label = 'Count ' + count;
      return ctx.UI.Column({ edit: next => setCount(next) }, [ctx.UI.Text({ text: label })]);
    };`;
    const code = precompiled ? compileComposeModule(raw, 'state-lifecycle') : raw;
    const s = session(code, { forbidCompilation: precompiled });
    s.render();
    await s.action('edit', 5);
    assert.ok(s.events.some(event => event.nodes?.some(node => node.props.text === 'Count 5')));
    const result = s.render({ __operit_update_inputs: true, __operit_input_state: { count: 11 } });
    assert.ok(result.nodes.some(node => node.props.text === 'Count 11'));
  });
}


test('state flush failures reject the owning action without publishing a successful final response', async () => {
  const s = session(screen);
  s.render();
  const error = new Error('controlled state flush failure');
  s.context.__operit_compose_bundle.flushStateChanges = () => { throw error; };
  const finalBefore = s.events.length;
  await assert.rejects(s.action('edit', 9), /controlled state flush failure/);
  assert.equal(s.events.slice(finalBefore).some(event => Object.hasOwn(event, 'actionResult')), false);
});


test('pipeline diagnostics are opt-in and preserve the production retained response', () => {
  const source = `module.exports.default = ctx => ctx.UI.Text({ text: 'measured content' });`;
  const normalLogs = [], profiledLogs = [];
  const normal = session(source, { captureLog: value => normalLogs.push(value) });
  const profiled = session(source, { captureLog: value => profiledLogs.push(value) });
  const first = normal.render();
  const second = profiled.render({ __operit_profile_compose_stages: true });
  assert.deepEqual(JSON.parse(JSON.stringify(first)), JSON.parse(JSON.stringify(second)));
  assert.equal(normalLogs.filter(line => line.includes('compose_pipeline_stage')).length, 0);
  assert.ok(profiledLogs.some(line => line.includes('stage=js-render-sync')));
  assert.ok(profiledLogs.some(line => line.includes('stage=js-transaction')));
  assert.ok(profiledLogs.some(line => line.includes('stage=js-send-inclusive')));
  assert.equal(Object.hasOwn(second, 'metrics'), false);
});

/** Owns cancellable asynchronous work using the actual compiled Compose lifecycle. */
test('effects clean up on dependency change and execution-context replacement', async () => {
  const s = session(`module.exports.default = function(ctx) {
    const [identity, setIdentity] = ctx.useState('identity', 'first');
    ctx.useEffect('subscription', () => {
      globalThis.effectEvents.push('open:' + identity);
      return () => { globalThis.effectEvents.push('close:' + identity); };
    }, [identity]);
    return ctx.UI.Text({text: identity, change: setIdentity});
  };`);
  s.context.effectEvents = [];
  s.render();
  s.render();
  assert.deepEqual(Array.from(s.context.effectEvents), ['open:first']);
  await s.action('change', 'second');
  assert.deepEqual(Array.from(s.context.effectEvents), ['open:first', 'close:first', 'open:second']);
  s.render({executionContextKey:'page-b'});
  assert.deepEqual(Array.from(s.context.effectEvents), ['open:first', 'close:first', 'open:second', 'close:second', 'open:first']);
});

/** Releases effects removed by a compiled conditional branch while preserving other owners. */
test('effects in removed composition branches release their subscriptions', async () => {
  const s = session(`module.exports.default = function(ctx) {
    const [visible, setVisible] = ctx.useState('visible', true);
    let content = [];
    if (visible) {
      ctx.useEffect('branch', () => {
        globalThis.effectEvents.push('open');
        return () => { globalThis.effectEvents.push('close'); };
      }, []);
      content = [ctx.UI.Text({text:'visible'})];
    }
    return ctx.UI.Column({toggle: () => setVisible(!visible)}, content);
  };`);
  s.context.effectEvents = [];
  s.render();
  await s.action('toggle');
  assert.deepEqual(Array.from(s.context.effectEvents), ['open', 'close']);
  await s.action('toggle');
  assert.deepEqual(Array.from(s.context.effectEvents), ['open', 'close', 'open']);
});

/** A pending action with no visual change should not wake every host transport stage. */
test('unchanged async intermediates are suppressed while the final response remains contiguous', async () => {
  const s = session(`
    function screen(ctx) {
      return ctx.UI.Button({ text: 'unchanged', wait: async () => {
        await new Promise(resolve => { globalThis.release = resolve; });
        return 'completed';
      } });
    }
    module.exports.default = ctx => screen(ctx);
  `);
  const initial = s.render();
  const action = s.action('wait');
  await drainComposeJobs();
  assert.equal(s.events.length, 1, 'no unchanged intermediate should be published');
  s.context.release();
  const final = await action;
  assert.equal(final.actionResult, 'completed');
  assert.equal(final.update.revision, initial.update.revision + 1);
  assert.equal(s.events.length, 2);
});

/** A callback already finished in this turn needs one final evaluation, not an eager duplicate. */
test('settled asynchronous actions coalesce eager and state work into their final render', async () => {
  const s = session(`
    function screen(ctx) {
      globalThis.renderCount = (globalThis.renderCount || 0) + 1;
      const [count, setCount] = ctx.useState('count', 0);
      const ref = ctx.useRef('last', 'initial');
      return ctx.UI.Button({ text: count + ':' + ref.current, edit: async () => {
        setCount(count + 1);
        ref.current = 'finished';
        return 'completed';
      } });
    }
    module.exports.default = ctx => screen(ctx);
  `);
  const initial = s.render();
  const final = await s.action('edit');
  assert.equal(s.context.renderCount, 2, 'initial and final should each evaluate once');
  assert.equal(s.events.length, 2, 'a settled action has no pending state to stream');
  assert.equal(final.nodes.find(node => node.id === rootAddress(final.update)).props.text, '1:finished');
  assert.equal(final.actionResult, 'completed');
  assert.equal(final.update.revision, initial.update.revision + 1);
});

/** State written immediately after an await belongs to the completing action's final revision. */
test('the final state change after an asynchronous wait is built once', async () => {
  const s = session(`
    function screen(ctx) {
      globalThis.renderCount = (globalThis.renderCount || 0) + 1;
      const [count, setCount] = ctx.useState('count', 0);
      return ctx.UI.Button({ text: String(count), wait: async () => {
        await new Promise(resolve => { globalThis.release = resolve; });
        setCount(9);
        return 'completed';
      } });
    }
    module.exports.default = ctx => screen(ctx);
  `);
  s.render();
  const action = s.action('wait');
  await drainComposeJobs();
  assert.equal(s.context.renderCount, 2, 'a pending action retains its eager evaluation');
  assert.equal(s.events.length, 1, 'an unchanged eager tree needs no transport commit');
  s.context.release();
  const final = await action;
  assert.equal(s.context.renderCount, 3, 'completion should build the changed state only once');
  assert.equal(final.nodes.find(node => node.id === rootAddress(final.update)).props.text, '9');
  assert.equal(final.actionResult, 'completed');
  assert.equal(s.events.length, 2);
});

test('same-session useMemo keeps stable dependency references out of JSON serialization', () => {
  const s = session(`module.exports.default = function(ctx) {
    const dep = ctx.useRef('large-dependency', { value: 1 });
    globalThis.memoRuns = globalThis.memoRuns || 0;
    const memo = ctx.useMemo('identity-fast-path', () => ({ run: ++globalThis.memoRuns }), [dep.current]);
    globalThis.memoProbe = { dep, memo };
    return ctx.UI.Text({ text: String(memo.run) });
  };`);
  s.render();
  assert.equal(s.context.memoRuns, 1);
  vm.runInContext(`
    globalThis.stringifyCalls = 0;
    globalThis.originalStringify = JSON.stringify;
    JSON.stringify = function(value) {
      globalThis.stringifyCalls += 1;
      return globalThis.originalStringify.call(this, value);
    };
  `, s.context);
  s.render();
  assert.equal(s.context.stringifyCalls, 0);
  assert.equal(s.context.memoRuns, 1);

  s.context.memoProbe.dep.current = { value: 2 };
  s.render();
  assert.equal(s.context.stringifyCalls, 1);
  assert.equal(s.context.memoRuns, 2);
});
