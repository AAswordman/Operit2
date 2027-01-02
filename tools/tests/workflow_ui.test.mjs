import { readSdkScript, wrapComposeScript } from "../../plugins/tools/compose_scripts.mjs";
import { composeStreamFixture } from './support/compose_stream_fixture.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import test from 'node:test';

const base = new URL('../../plugins/packages/buildin/workflow/dist/', import.meta.url);

/** Extracts the production embedded JavaScript bridge. */
function embedded(name) { return readSdkScript(name); }

/** Loads CommonJS modules into a shared isolated plugin context. */
function loader(context) {
  const cache = new Map();
  /** Evaluates each module once with production relative imports. */
  function load(url) {
    if (cache.has(url.href)) return cache.get(url.href).exports;
    const module = { exports: {} };
    cache.set(url.href, module);
    vm.runInContext('(function(module,exports,require){' + readFileSync(url, 'utf8') + '\n})', context)(
      module, module.exports, name => load(new URL(name.endsWith('.js') ? name : name + '.js', url)),
    );
    return module.exports;
  }
  return load;
}

/** Boots a real main module and routes UI IPC into its registered service. */
function runtime() {
  const channels = new Map();
  const context = vm.createContext({
    /** Supplies the language and host theme of the test route. */
    getLang() { return 'zh-CN'; },
    console, module: { exports: {} },
    ToolPkg: { ipc: {
      /** Registers a runtime-owned service. */
      on(name, handler) { channels.set(name, handler); },
      /** Delivers messages through the same channel boundary as the host. */
      async call(name, request) {
        assert.ok(channels.has(name), 'Missing IPC channel: ' + name);
        return channels.get(name)(request, {callerContextKey: 'workflow-ui'});
      },
    } },
    PluginConfig: {
      /** Initializes an isolated in-memory plugin database. */
      async use(_key, initial) { return initial; },
      /** Confirms persistence without modifying the user's actual data. */
      async flush() {},
    },
    getToolCatalog() { return { tools: [] }; },
  });
  const load = loader(context);
  const main = load(new URL('main.js', base));
  vm.runInContext(embedded('ToolPkgComposeDslBridge.rs'), context);
  const wrapper = wrapComposeScript('');
  vm.runInContext(wrapper, context);
  return { context, load, channels, main };
}

/** Boots the public list tool with explicitly supplied persisted workflow data. */
function persistedWorkflowRuntime(database) {
  const value = runtime();
  const reads = [];
  const writes = [];
  const calls = [];
  value.context.PluginConfig = {
    /** Returns the persisted database rather than a new database. */
    async use(key, initial) {
      reads.push({ key, initial: structuredClone(initial) });
      return database;
    },
    /** Records explicit migrations without touching application storage. */
    async flush(data) {
      assert.equal(data, database);
      writes.push(structuredClone(data));
    },
  };
  /** Records routing metadata before delivering the production tool request. */
  value.context.ToolPkg.ipc.call = async (name, request, options) => {
    calls.push({ name, request: structuredClone(request), options: structuredClone(options) });
    assert.ok(value.channels.has(name), 'Missing IPC channel: ' + name);
    return value.channels.get(name)(request, {});
  };
  return { ...value, database, reads, writes, calls, tools: value.load(new URL('tools.js', base)) };
}

/** Creates retained workflow state with completed runs and a manifest template. */
function persistedWorkflowDatabase() {
  const { load } = runtime();
  const { newWorkflow } = load(new URL('model.js', base));
  const workflows = [newWorkflow('Retained A'), newWorkflow('Retained B')];
  return {
    version: 2,
    workflows,
    runs: [{
      id: 'retained-run', workflowId: workflows[0].id, workflowName: workflows[0].name,
      triggerId: null, status: 'SUCCESS', startedAt: 10, finishedAt: 20, nodes: {}, logs: [],
    }],
    fired: { 'retained-schedule': 30 },
    manifestTemplates: [{
      sourceToolPkgId: 'test.template', sourceVersion: '1.0.0', templateId: 'retained-template',
      displayName: 'Retained template', description: 'Persisted template', resourceKey: 'template',
      workflow: newWorkflow('Template'),
    }],
  };
}

/** Collects ordinary children and named slots from a serialized UI tree. */
function descendants(node) {
  return [node, ...(node.children ?? []).flatMap(descendants),
    ...Object.values(node.slots ?? {}).flatMap(slot => (Array.isArray(slot) ? slot : [slot]).flatMap(descendants))];
}

/** Renders and dispatches callbacks using the actual SDK action registry. */
async function screenDriver() {
  const runtimeValue = runtime();
  const { context, main } = runtimeValue;
  let route;
  context.ToolPkg.registerUiRoute = value => { route = value; };
  for (const method of ['registerApi', 'registerNavigationEntry', 'registerHostEventHook', 'registerAppLifecycleHook', 'registerManifestExtension']) {
    context.ToolPkg[method] = () => {};
  }
  main.registerToolPkg();
  assert.equal(route.runtime, 'compose_dsl');
  context.module.exports = { default: route.screen };
  composeStreamFixture(context).adapt();
  let frame = await context.__operit_render_compose_dsl({ theme: { brightness: 'light', colors: {} } });
  /** Runs one current-frame callback and retains its resulting tree. */
  async function invoke(action, payload) {
    assert.ok(action?.__actionId, 'Expected a registered action');
    frame = await context.__operit_dispatch_compose_dsl_action({ actionId: action.__actionId, payload });
    return frame;
  }
  await invoke(frame.tree.props.onLoad);
  return {
    ...runtimeValue,
    invoke,
    /** Finds a node from the latest frame using an exact predicate. */
    find(predicate) { return descendants(frame.tree).find(predicate); },
    /** Returns the current serialized tree. */
    tree() { return frame.tree; },
  };
}

test('cold main module registers workflow IPC without metadata registration', async () => {
  const { channels } = runtime();
  const service = channels.get('workflow.service');
  assert.equal(typeof service, 'function');
  const state = await service({ action: 'create', name: 'Blank', description: 'Description' }, {});
  assert.equal(state.workflows[0].description, 'Description');
  assert.equal(state.workflows[0].nodes.length, 0);
});

/** Verifies the exact workflow:list entry point accepts existing version-two state. */
test('workflow:list reads persisted version 2 through cold main IPC without rewriting data', async () => {
  const database = persistedWorkflowDatabase();
  const before = structuredClone(database);
  const { tools, reads, writes, calls } = persistedWorkflowRuntime(database);
  const result = await tools.list();
  assert.deepEqual(structuredClone(result), {
    workflows: before.workflows, runs: before.runs, manifestTemplates: before.manifestTemplates,
  });
  assert.deepEqual(structuredClone(database), before);
  assert.equal(reads.length, 1);
  assert.equal(reads[0].key, 'workflows');
  assert.equal(reads[0].initial.version, 2);
  assert.equal(writes.length, 0);
  assert.deepEqual(calls, [{
    name: 'workflow.service', request: { action: 'list' }, options: { targetRuntime: 'main' },
  }]);
  result.workflows[0].name = 'Unsaved edit';
  result.runs[0].logs.push({ time: 40, nodeId: '', level: 'info', message: 'Unsaved log' });
  result.manifestTemplates.length = 0;
  assert.deepEqual(structuredClone(await tools.list()), {
    workflows: before.workflows, runs: before.runs, manifestTemplates: before.manifestTemplates,
  });
  assert.equal(reads.length, 1);
  assert.equal(writes.length, 0);
  assert.deepEqual(structuredClone(database), before);
});

/** Verifies the supported migration preserves workflows, run history and schedule state. */
test('workflow:list migrates persisted version 1 exactly once without losing retained state', async () => {
  const database = persistedWorkflowDatabase();
  database.version = 1;
  delete database.manifestTemplates;
  const before = structuredClone(database);
  const { tools, reads, writes } = persistedWorkflowRuntime(database);
  const result = await tools.list();
  assert.deepEqual(structuredClone(database), { ...before, version: 2, manifestTemplates: [] });
  assert.deepEqual(structuredClone(result), {
    workflows: before.workflows, runs: before.runs, manifestTemplates: [],
  });
  assert.deepEqual(writes, [structuredClone(database)]);
  await tools.list();
  assert.equal(reads.length, 1);
  assert.equal(writes.length, 1);
});

/** Verifies unsupported schemas remain explicit errors rather than replacing stored data. */
test('workflow:list rejects unsupported persisted versions without rewriting data', async () => {
  const database = persistedWorkflowDatabase();
  database.version = 3;
  const before = structuredClone(database);
  const { tools, writes } = persistedWorkflowRuntime(database);
  await assert.rejects(tools.list(), { message: '不支持的数据版本：3' });
  assert.equal(writes.length, 0);
  assert.deepEqual(structuredClone(database), before);
});

test('tool catalog request preserves runtime schemas for the native editor', async () => {
  const { channels, context } = runtime();
  context.getToolCatalog = () => ({
    tools: [{
      name: 'demo:send',
      description: 'Sends a structured test value.',
      parameters: [{
        name: 'enabled',
        type: 'boolean',
        description: 'Whether sending is enabled.',
        required: true,
        default: 'true',
      }],
      category: 'Demo',
      source: 'package',
      packageName: 'demo',
    }],
  });
  const snapshot = await channels.get('workflow.service')({ action: 'tool_catalog' }, {});
  assert.deepEqual(JSON.parse(JSON.stringify(snapshot.tools)), context.getToolCatalog().tools);
});

test('registered route renders native controls and ships no browser document', async () => {
  const ui = await screenDriver();
  assert.equal(ui.find(node => node.type === 'WebView'), undefined);
  assert.ok(ui.find(node => node.props.key === 'create'));
  assert.equal(ui.channels.has('workflow.web'), false);
  assert.equal(ui.channels.has('workflow.progress'), true);
  const manifest = JSON.parse(readFileSync(new URL('../manifest.json', base)));
  assert.equal(manifest.resources.some(item => item.mime === 'text/html'), false);
});

test('empty execution releases its lock while the UI cannot acknowledge progress', { timeout: 1500 }, async () => {
  const { channels } = runtime();
  const progress = [];
  channels.set('workflow.progress', run => {
    progress.push(run);
    return new Promise(() => {});
  });
  const service = channels.get('workflow.service');
  const created = await service({ action: 'create', name: 'Empty', description: '' }, {});
  const id = created.workflows[0].id;
  const result = await service({ action: 'run', id, triggerId: null, extras: {} }, { callerContextKey: 'ui:blocked' });
  assert.equal(result.runs[0].status, 'FAILED');
  assert.match(result.runs[0].logs.at(-1).message, /触发节点/);
  assert.equal(progress.at(-1).status, 'FAILED');
  const deleted = await service({ action: 'delete', ids: [id] }, {});
  assert.equal(deleted.workflows.length, 0);
});

test('manual execution excludes event triggers and progress payloads are immutable snapshots', { timeout: 1500 }, async () => {
  const { channels, load } = runtime();
  const progress = [];
  channels.set('workflow.progress', run => {
    progress.push(run);
    return new Promise(() => {});
  });
  const service = channels.get('workflow.service');
  const { newNode } = load(new URL('model.js', base));
  const created = await service({ action: 'create', name: 'Manual', description: '' }, {});
  const workflow = created.workflows[0];
  const manual = newNode('trigger');
  const event = { ...newNode('trigger'), triggerType: 'event', triggerConfig: { topic: 'test' } };
  workflow.nodes = [manual, event];
  await service({ action: 'save', workflow }, {});
  const result = await service({ action: 'run', id: workflow.id, triggerId: null, extras: {} }, { callerContextKey: 'ui:blocked' });
  assert.equal(result.runs[0].status, 'SUCCESS');
  assert.equal(result.runs[0].nodes[event.id].status, 'skipped');
  assert.equal(result.runs[0].nodes[manual.id].status, 'success');
  assert.equal(progress[0].status, 'RUNNING');
  assert.equal(progress.at(-1).status, 'SUCCESS');
  await service({ action: 'delete', ids: [workflow.id] }, {});
});

test('workflow cards regroup when the actual available width changes', async () => {
  const ui = await screenDriver();
  const service = ui.channels.get('workflow.service');
  for (let index = 0; index < 4; index++) {
    await service({ action: 'create', name: 'Card ' + index, description: '' }, {});
  }
  await ui.invoke(ui.tree().props.onLoad);
  /** Sends the host measurement through the production modifier action. */
  async function resize(width) {
    const action = ui.tree().props.modifier.__modifierOps.find(op => op.name === 'onSizeChanged').args[0];
    await ui.invoke(action, { width, height: 800 });
  }
  await resize(1200);
  assert.equal(ui.find(node => node.props.key === 'workflow-row:0').children.length, 3);
  assert.ok(ui.find(node => node.props.key === 'workflow-row:3'));
  await resize(390);
  assert.equal(ui.find(node => node.props.key === 'workflow-row:0').children.length, 1);
  assert.ok(ui.find(node => node.props.key === 'workflow-row:1'));
});

/** Locates a currently mounted control by its stable key. */
function keyed(ui, key) {
  const found = ui.find(node => node.props.key === key);
  assert.ok(found, 'Missing control: ' + key);
  return found.props;
}

/** Sends the actual enabled click callback through the production bridge. */
async function click(ui, key) {
  const props = keyed(ui, key);
  assert.notEqual(props.enabled, false, 'Disabled control: ' + key);
  await ui.invoke(props.onClick);
}

test('blank workflow guards execution and remains deletable after returning to settings', async () => {
  const ui = await screenDriver();
  await click(ui, 'create');
  await ui.invoke(keyed(ui, 'workflow-name').onValueChange, 'Blank');
  await click(ui, 'apply-workflow');
  assert.equal(keyed(ui, 'run').onClick, undefined);
  await click(ui, 'settings');
  await click(ui, 'delete-workflow');
  await click(ui, 'confirm-delete');
  assert.ok(ui.find(node => node.props.text === '开始创建工作流'));
  assert.equal((await ui.channels.get('workflow.service')({ action: 'list' }, {})).workflows.length, 0);
});

test('native editor detaches drafts, moves nodes, connects branches and saves a single revision', async () => {
  const ui = await screenDriver();
  /** Reads persisted data independently of the graph being edited. */
  async function saved() { return (await ui.channels.get('workflow.service')({ action: 'list' }, {})).workflows[0]; }
  /** Gets the latest recognizer after each frame. */
  function gesture(name) { return keyed(ui, 'workflow-canvas').modifier.__modifierOps.find(op => op.name === name).args[0]; }
  await click(ui, 'create');
  await ui.invoke(keyed(ui, 'workflow-name').onValueChange, 'Test workflow');
  await ui.invoke(keyed(ui, 'workflow-description').onValueChange, 'Preserved description');
  await click(ui, 'apply-workflow');
  await click(ui, 'first-trigger');
  await click(ui, 'cancel');
  assert.ok(ui.find(node => node.props.text === '暂无节点'));
  await click(ui, 'first-trigger');
  await click(ui, 'apply-node');
  await ui.invoke(keyed(ui, 'workflow-canvas').onSizeChanged, { width: 800, height: 500 });
  await ui.invoke(gesture('tapGestures').onDoubleTap, { x: 400, y: 250 });
  await ui.invoke(ui.find(node => node.props.label === '节点名称').props.onValueChange, 'Discarded edit');
  await click(ui, 'cancel');
  await click(ui, 'add-node');
  await click(ui, 'add:condition');
  await click(ui, 'apply-node');
  assert.equal((await saved()).nodes.length, 0);
  await ui.invoke(gesture('dragGestures').onDragStart, { x: 520, y: 250 });
  await ui.invoke(gesture('dragGestures').onDrag, { deltaX: 40, deltaY: 0 });
  await ui.invoke(gesture('dragGestures').onDragEnd);
  await ui.invoke(gesture('tapGestures').onTap, { x: 280, y: 250 });
  await click(ui, 'connect-node');
  await ui.invoke(ui.find(node => node.props.key?.startsWith('connect:')).props.onClick);
  await click(ui, 'dismiss');
  await ui.invoke(gesture('tapGestures').onTap, { x: 420, y: 250 });
  await ui.invoke(keyed(ui, 'branch').onSelected, 3);
  await click(ui, 'apply-edge');
  await click(ui, 'back');
  await click(ui, 'save-leave');
  const graph = await saved();
  assert.equal(graph.description, 'Preserved description');
  assert.equal(graph.revision, 1);
  assert.equal(graph.nodes[0].name, '触发');
  assert.equal(graph.nodes[1].position.x - graph.nodes[0].position.x, 280);
  assert.equal(graph.connections[0].condition, 'on_success');
  await click(ui, graph.id);
  assert.ok(keyed(ui, 'workflow-canvas'));
  await ui.invoke(keyed(ui, 'workflow-canvas').onSizeChanged, { width: 800, height: 500 });
  await ui.invoke(gesture('tapGestures').onTap, {x:260,y:250});
  await click(ui, 'delete-node');
  await click(ui, 'confirm-delete');
  await click(ui, 'back');
  await click(ui, 'discard');
  assert.equal((await saved()).connections.length, 1);
});

test('Run saves the current form before background execution and exposes logs', async () => {
  const ui = await screenDriver();
  const service = ui.channels.get('workflow.service');
  const created = await service({action:'create', name:'Run test', description:''}, {});
  await ui.invoke(ui.tree().props.onLoad);
  await click(ui, created.workflows[0].id);
  await click(ui, 'first-trigger');
  await click(ui, 'apply-node');
  await click(ui, 'run');
  await new Promise(resolve => setImmediate(resolve));
  await click(ui, 'history');
  const snapshot = await service({action:'list'}, {});
  assert.equal(snapshot.workflows[0].revision, 1);
  assert.equal(snapshot.runs[0].status, 'SUCCESS');
  assert.ok(ui.find(node => node.props.text === '执行成功'));
});

test('graph fit, snapping and edge anchors use native card bounds', () => {
  const { load } = runtime();
  const { newWorkflow, newNode } = load(new URL('model.js', base));
  const { fitViewport, snapPosition, edgePoints } = load(new URL('ui/canvas.js', base));
  const graph = newWorkflow('Geometry');
  graph.nodes = [newNode('trigger', 0, 0), newNode('condition', 0, 200)];
  assert.deepEqual(JSON.parse(JSON.stringify(snapPosition(63, -22))), { x: 80, y: -40 });
  const ends = edgePoints(...graph.nodes);
  assert.deepEqual(JSON.parse(JSON.stringify(ends)), [{ x: 76, y: 80 }, { x: 76, y: 200 }]);
  const viewport = fitViewport(graph, { x: 0, y: 0, width: 800, height: 600, zoom: 1 });
  assert.equal(viewport.x + 76 * viewport.zoom, 400);
  assert.equal(viewport.y + 140 * viewport.zoom, 300);
  assert.ok(viewport.zoom >= 0.25 && viewport.zoom <= 1);
});
