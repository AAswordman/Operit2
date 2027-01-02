import { composeStreamFixture } from '../../../../../tools/tests/support/compose_stream_fixture.mjs';
import assert from 'node:assert/strict';
import test from 'node:test';
import vm from 'node:vm';
import { readFileSync } from 'node:fs';
import { readFile, access, writeFile } from 'node:fs/promises';
import { buildUiScreenScripts } from '../scripts/build.mjs';
import { createDiskHarness } from './disk-files.mjs';
import { loadModule } from './runtime.mjs';
import { packageRuntime, sdkScript } from './package-runtime.mjs';
import { composeNodes, keyedNode } from './selector-render.mjs';

let modules;
test.before(async () => { modules = await buildUiScreenScripts(); });
const summary = (id, changes = {}) => ({ id, title: '对话 ' + id, updatedAt: '1791059541109', displayOrder: Number(id.slice(1)) || 0,
  workspaceId: null, workspaceName: null, locked: false, pinned: false, group: id === "c1" || id === "c2" ? "行程分组" : null, parentChatId: null, ...changes });
function context(chats, changes = {}) { return { input: { view: 'characters' }, chatSidebar: { chats, currentChatId: 'c1', activeStreamingChatIds: [], ...changes } }; }
function catalog(chats) { return { view: 'characters', collapsed: [], sections: [
  { id: 'card:travel', title: '旅行角色', avatarUri: null, kind: 'card', selection: 'card:travel', chats,
    conversationGroups: [{ id: '1', name: '行程分组', pinned: true, displayOrder: 0, chats: chats.slice(0, 2) }], ungroupedChats: chats.slice(2) },
  { id: 'card:empty', title: '没有对话的角色', avatarUri: null, kind: 'card', selection: 'card:empty', chats: [], conversationGroups: [], ungroupedChats: [] },
] }; }
/** Real SDK serialization, callbacks and persistent screen state; only IPC/file/chat transports are labelled test adapters. */
function mount(current, data, adapters = {}) {
  const calls = [], globals = { getLang: () => 'zh-CN', ToolPkg: {
    ipc: { call: async (name, request, options) => { calls.push({ name, request, options }); if (name === 'character-sidebar.catalog') return adapters.catalog ? adapters.catalog(request) : data;
      if (name === 'character-sidebar.collapse') return adapters.collapse?.(request);
      assert.equal(name, 'character-memory.domain');
      if (adapters.domain) return adapters.domain(request);
      throw new Error('No labelled domain adapter supplied'); } },
    readResource: async (key, path) => { calls.push({ resource: key, path }); return adapters.readResource ? adapters.readResource(key, path) : '/operitapp/data/cache/toolpkg_resource_exports/operit-avatar.png'; },
  } };
  globals.Tools = { Files: { readBinary: adapters.readBinary ?? (async path => ({ path, size: 12, contentBase64: 'iVBORw0KGgo=' })) }, ...(adapters.chat ? { Chat: adapters.chat } : {}) };
  const compiledModules = { ...modules };
  const runtime = packageRuntime(compiledModules, globals);
  runtime.context.module = { exports: {} };
  runtime.context.exports = runtime.context.module.exports;
  vm.runInContext(readFileSync(new URL('../../../../../core/crates/plugin/sdk/src/toolpkg/vendor/acorn.js', import.meta.url), 'utf8'), runtime.context);
  runtime.context.__operitAcorn = runtime.context.module.exports;
  for (const [modulePath, bytes] of Object.entries(compiledModules)) {
    compiledModules[modulePath] = runtime.context.OperitComposeCompiler.compile(Buffer.from(bytes).toString('utf8'), 'com.operit.character_cards:' + modulePath);
  }
  runtime.context.module = { exports: runtime.load('dist/ui/chat-sidebar/index.ui.js') };
  vm.runInContext(sdkScript('ToolPkgComposeDslBridge.rs'), runtime.context);
  vm.runInContext(sdkScript('ToolPkgComposeDslRuntimeScript.rs'), runtime.context);
  const stream = composeStreamFixture(runtime.context); stream.adapt();
  const options = { packageName: 'com.operit.character_cards', executionContextKey: 'native-sidebar-test' };
  const first = runtime.context.__operit_render_compose_dsl({ ...options, state: current });
  const session = { first, calls, events: stream.events,
    bundle() { return runtime.context.__operit_compose_bundle; },
    update(next) { return runtime.context.__operit_render_compose_dsl({ ...options, __operit_update_inputs: true, __operit_input_state: next }); },
    render() { return runtime.context.__operit_render_compose_dsl({ ...options, __operit_update_inputs: true }); },
    dispatch(action, payload) { return runtime.context.__operit_dispatch_compose_dsl_action({ ...options, actionId: action.__actionId, __action_payload: payload }); },
    load() { return session.dispatch(first.tree.props.onLoad); },
    async click(tree, key) { return session.dispatch(keyedNode(tree, key).props.onClick); },
  };
  return session;
}

test('native role sidebar restores rounded nested legacy layout without timestamps or browser nodes', async () => {
  const chats = [summary('c1', { pinned: true }), summary('c2', { locked: true }), summary('c3')];
  const screen = mount(context(chats, { activeStreamingChatIds: ['c2'] }), catalog(chats));
  const { tree } = await screen.load();
  if (process.env.OPERIT_NATIVE_SIDEBAR_FIXTURE) await writeFile(process.env.OPERIT_NATIVE_SIDEBAR_FIXTURE, JSON.stringify(tree, null, 2) + '\n');
  assert.equal(tree.type, 'LazyColumn');
  assert.equal(tree.props.fillMaxWidth, true);
  assert.equal(tree.props.fillMaxSize, undefined);
  assert.equal(tree.props.height, undefined);
  assert.equal(tree.props.paddingBottom, 16);
  assert.equal(tree.props.weight, undefined);
  assert.equal(composeNodes(tree, node => node.type === 'LazyColumn').length, 1);
  assert.equal(tree.props.viewport.variableExtent, true);
  assert.equal(tree.props.viewport.staticItemCount, 2);
  assert.ok(tree.children.some(node => node.props.key === 'sidebar-chat-drop-c1'), 'Chat rows share the host viewport as independent lazy items');
  assert.equal(composeNodes(tree, node => node.type === 'WebView').length, 0);
  assert.equal(composeNodes(tree, node => node.type === 'Text' && node.props.text === '1791059541109').length, 0);
  assert.equal(keyedNode(tree, 'sidebar-create-bar').props.height, 34);
  assert.equal(keyedNode(tree, 'sidebar-create-bar').props.shape.cornerRadius, 17);
  assert.equal(keyedNode(tree, 'sidebar-avatar-card:travel').props.width, 22);
  assert.equal(keyedNode(tree, 'sidebar-avatar-card:travel').props.uri, '/operitapp/data/cache/toolpkg_resource_exports/operit-avatar.png');
  assert.equal(keyedNode(tree, 'sidebar-section-card:travel').props.paddingStart, 20);
  assert.equal(composeNodes(tree, node => node.props.key === 'sidebar-section-card:empty').length, 0);
  const group = keyedNode(tree, 'sidebar-group-1');
  assert.equal(group.props.paddingStart, 46);
  assert.equal(keyedNode(group, 'sidebar-group-surface-1').props.shape.cornerRadius, 12);
  const chat = keyedNode(tree, 'sidebar-chat-c1');
  assert.equal(chat.type, 'Row');
  assert.equal(chat.props.height, 34); assert.equal(chat.props.paddingStart, 56);
  assert.equal(keyedNode(tree, 'sidebar-chat-rail-c1').props.width, 20);
  const selected = keyedNode(tree, 'sidebar-chat-hit-c1');
  assert.equal(keyedNode(tree, 'sidebar-chat-surface-c1').props.shape.cornerRadius, 8);
  const combined = selected.props.modifier.__modifierOps.find(op => op.name === 'combinedClickable').args[0];
  assert.ok(combined.onLongClick.__actionId);
  assert.equal(keyedNode(tree, 'sidebar-status-c2').props.running, true);
  const draggable = keyedNode(tree, 'sidebar-chat-drag-c1');
  assert.equal(draggable.type, 'Draggable');
  assert.equal(draggable.props.data, 'c1');
  assert.equal(draggable.props.dragType, 'character-sidebar.chat:card:travel');
  assert.ok(draggable.slots.feedback);
  const target = keyedNode(tree, 'sidebar-chat-drop-c1');
  assert.equal(target.type, 'DragTarget');
  assert.equal(target.props.acceptedData, undefined);
  assert.deepEqual(Array.from(target.props.acceptedTypes), [draggable.props.dragType]);
  assert.deepEqual(Array.from(target.props.excludedData), ['c1']);
  const swipe = keyedNode(tree, 'sidebar-chat-swipe-c1');
  assert.equal(swipe.type, 'SwipeActions');
  assert.equal(swipe.props.actionThreshold, 0.5);
  assert.ok(swipe.props.onStartAction.__actionId); assert.ok(swipe.props.onEndAction.__actionId);
  assert.equal(keyedNode(tree, 'sidebar-group-menu-1').type, 'PopupMenu');
  assert.equal(keyedNode(tree, 'sidebar-group-drop-1').type, 'DragTarget');
  assert.equal(keyedNode(tree, 'sidebar-category-drop-card:travel').type, 'DragTarget');
  const title = composeNodes(tree, node => node.type === 'Text' && node.props.text === '旅行角色')[0];
  assert.equal(title.props.weight, undefined);
  assert.equal(composeNodes(tree, node => node.type === 'GradientRule')[0].props.weight, 1);
  assert.equal(composeNodes(tree, node => /Conversation/.test(node.type)).length, 0);
  assert.equal(composeNodes(tree, node => node.type === 'HoverRegion' && node.props.onHover).length, 0, 'Hover must not call JS');
  assert.deepEqual(JSON.parse(JSON.stringify((await screen.dispatch(combined.onClick)).actionResult)), { type: 'toolpkg.chat.activate', chatId: 'c1' });
});

test('chat rails are plugin-composed Boxes with generic hover styles and transitions', async () => {
  const chats = [summary('c1'), summary('c2')], screen = mount(context(chats), catalog(chats));
  const { tree } = await screen.load();
  assert.equal(composeNodes(tree, node => node.type === 'HistoryRail').length, 0);
  for (const chat of chats) {
    const hover = keyedNode(tree, 'sidebar-chat-hover-' + chat.id);
    const rail = keyedNode(hover, 'sidebar-chat-rail-' + chat.id);
    const base = keyedNode(rail, 'sidebar-chat-rail-base-' + chat.id);
    const indicator = keyedNode(rail, 'sidebar-chat-rail-indicator-' + chat.id);
    assert.equal(hover.type, 'HoverRegion');
    assert.equal(hover.props.onHover, undefined, 'The host renders transitions without JS frame dispatch');
    assert.equal(rail.type, 'Box');
    assert.equal(rail.props.width, 20);
    assert.equal(rail.props.height, 34);
    assert.equal(rail.props.contentAlignment, 'center');
    assert.equal(base.type, 'Box');
    assert.equal(base.props.width, 1);
    assert.equal(base.props.height, 34);
    assert.equal(base.props.backgroundColor.__colorToken, 'outlineVariant');
    assert.equal(base.props.backgroundColor.alpha, 0.45);
    assert.equal(indicator.type, 'Box');
    assert.equal(indicator.props.width, chat.id === 'c1' ? 2 : 1);
    assert.equal(indicator.props.height, chat.id === 'c1' ? 16 : 0);
    assert.equal(indicator.props.hoverStyle.width, 2);
    assert.equal(indicator.props.hoverStyle.height, chat.id === 'c1' ? 16 : 10);
    assert.equal(indicator.props.backgroundShape.cornerRadius, 1.5);
    assert.deepEqual(JSON.parse(JSON.stringify(indicator.props.animation)), { durationMillis: 160, curve: 'easeOutCubic' });
    assert.equal(keyedNode(hover, 'sidebar-chat-hit-' + chat.id).type, 'Row');
  }
  const { tree: selected } = await screen.update(context(chats, { currentChatId: 'c2' }));
  assert.equal(keyedNode(selected, 'sidebar-chat-rail-indicator-c1').props.height, 0);
  assert.equal(keyedNode(selected, 'sidebar-chat-rail-indicator-c1').props.hoverStyle.height, 10);
  assert.equal(keyedNode(selected, 'sidebar-chat-rail-indicator-c2').props.height, 16);
  assert.equal(keyedNode(selected, 'sidebar-chat-rail-indicator-c2').props.hoverStyle.height, 16);
});

test('leaving the chat page clears row highlighting without reloading the catalog', async () => {
  const chats = [summary('c1'), summary('c2')], screen = mount(context(chats), catalog(chats));
  await screen.load();
  const reads = screen.calls.filter(call => call.name === 'character-sidebar.catalog').length;
  const away = await screen.update(context(chats, { currentChatId: null }));
  for (const chat of chats) {
    assert.equal(keyedNode(away.tree, 'sidebar-chat-rail-indicator-' + chat.id).props.height, 0);
    assert.equal(keyedNode(away.tree, 'sidebar-chat-surface-' + chat.id).props.containerColor.alpha, 0);
  }
  const back = await screen.update(context(chats));
  assert.equal(keyedNode(back.tree, 'sidebar-chat-rail-indicator-c1').props.height, 16);
  assert.equal(screen.calls.filter(call => call.name === 'character-sidebar.catalog').length, reads);
});

test('chat swipe surfaces share the row radius and use compact centered action icons', async () => {
  const chats = [summary('c1'), summary('c2')], screen = mount(context(chats), catalog(chats));
  const { tree } = await screen.load();
  for (const chat of chats) {
    const hit = keyedNode(tree, 'sidebar-chat-hit-' + chat.id);
    const swipe = keyedNode(tree, 'sidebar-chat-swipe-' + chat.id);
    for (const node of [hit, swipe]) {
      assert.equal(node.props.modifier.__modifierOps.find(op => op.name === 'clip').args[0].cornerRadius, 8);
    }
    assert.equal(swipe.props.height, hit.props.height);
    for (const [slot, alignment, iconName] of [['startBackground', 'start', 'Edit'], ['endBackground', 'end', 'Delete']]) {
      const background = swipe.slots[slot][0];
      assert.equal(background.props.contentAlignment, alignment);
      const icon = composeNodes(background, node => node.type === 'Icon')[0];
      assert.equal(icon.props.name, iconName);
      assert.equal(icon.props.size, 18);
      assert.equal(icon.props.width, 18);
      assert.equal(icon.props.height, 18);
    }
  }
});

test('chat selection changes decoration values without replacing the ripple modifier hierarchy', async () => {
  const chats = [summary('c1'), summary('c2')], screen = mount(context(chats), catalog(chats));
  const before = await screen.load();
  const after = await screen.update(context(chats, { currentChatId: 'c2' }));
  const ops = (tree, id) => keyedNode(tree, 'sidebar-chat-hit-' + id).props.modifier.__modifierOps;
  const expected = ['clip', 'combinedClickable'];
  for (const id of ['c1', 'c2']) {
    assert.deepEqual(Array.from(ops(before.tree, id), op => op.name), expected);
    assert.deepEqual(Array.from(ops(after.tree, id), op => op.name), expected);
    const surface = tree => keyedNode(tree, 'sidebar-chat-surface-' + id).props;
    assert.equal(surface(before.tree).themeSurface, 'sidebarButton');
    assert.equal(surface(after.tree).themeSurface, 'sidebarButton');
    assert.equal(surface(before.tree).containerColor.alpha, id === 'c1' ? 0.78 : 0);
    assert.equal(surface(after.tree).containerColor.alpha, id === 'c2' ? 0.78 : 0);
    assert.equal(surface(before.tree).border.color.alpha, id === 'c1' ? 0.08 : 0);
    assert.equal(surface(after.tree).border.color.alpha, id === 'c2' ? 0.08 : 0);
  }
});

test('role heading folds survive sidebar recreation and reopening', async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: 'default' });
  const channels = new Map();
  const sidebar = loadModule('src/ui-sidebar.ts', { ...disk.globals, ToolPkg: {
    ...disk.globals.ToolPkg, ipc: { on: (name, handler) => channels.set(name, handler) },
  } });
  sidebar.registerSidebarChannel();
  const chats = [summary('c1')], current = context(chats);
  const bindings = await disk.storage.dataStore.open({ path: disk.directory + '/chats.preferences.json' });
  await bindings.edit(prefs => prefs.set('binding_c1', { version: 1, selection: 'card:default' }));
  await bindings.close();
  const adapters = { catalog: channels.get('character-sidebar.catalog'), collapse: channels.get('character-sidebar.collapse') };
  /** Finds the actual clickable role header in each new screen. */
  const heading = tree => composeNodes(keyedNode(tree, 'sidebar-section-card:default'), node => node.props.onClick)[0].props.onClick;
  const first = mount(current, null, adapters);
  const loaded = await first.load();
  assert.ok(keyedNode(loaded.tree, 'sidebar-chat-c1'));
  await first.dispatch(heading(loaded.tree));
  const prepared = { context: JSON.stringify({ input: current.input, chats }), data: await adapters.catalog(current), defaultAvatar: null };
  const second = mount({ ...current, chatSidebarPrepared: prepared }, null, adapters);
  assert.equal(composeNodes(second.first.tree, node => node.props.key === 'sidebar-chat-c1').length, 0);
  await second.dispatch(heading(second.first.tree));
  const reopened = await mount(current, null, adapters).load();
  assert.ok(keyedNode(reopened.tree, 'sidebar-chat-c1'));
});

test('native group collapse keeps the category and other conversations visible', async () => {
  const chats = [summary('c1'), summary('c2'), summary('c3')], screen = mount(context(chats), catalog(chats));
  const first = await screen.load();
  const groupHit = composeNodes(keyedNode(first.tree, 'sidebar-group-1'), node => node.props.onClick)[0];
  const collapsed = await screen.dispatch(groupHit.props.onClick);
  assert.equal(composeNodes(collapsed.tree, node => node.props.key === 'sidebar-chat-c1').length, 0);
  assert.equal(keyedNode(collapsed.tree, 'sidebar-chat-c3').type, 'Row');
  assert.equal(keyedNode(collapsed.tree, 'sidebar-section-card:travel').type, 'Column');
});

test('native previews retain current pinned and streaming rows, and search finds hidden rows', async () => {
  const chats = Array.from({ length: 10 }, (_, i) => summary('c' + i, { pinned: i === 6 }));
  const data = catalog(chats); data.sections[0].conversationGroups = []; data.sections[0].ungroupedChats = chats;
  const screen = mount(context(chats, { currentChatId: 'c8', activeStreamingChatIds: ['c9'] }), data);
  const loaded = await screen.load();
  assert.equal(composeNodes(loaded.tree, node => /^sidebar-chat-c\d+$/.test(node.props.key ?? '')).length, 7);
  assert.equal(keyedNode(loaded.tree, 'sidebar-chat-c8').type, 'Row');
  assert.equal(keyedNode(loaded.tree, 'sidebar-chat-c9').type, 'Row');
  assert.equal(composeNodes(loaded.tree, node => node.props.key === 'sidebar-chat-c5').length, 0);
  const opened = await screen.click(loaded.tree, 'sidebar-search-toggle');
  const search = keyedNode(opened.tree, 'sidebar-search');
  const filtered = await screen.dispatch(search.props.onValueChange, '对话 c5');
  assert.equal(keyedNode(filtered.tree, 'sidebar-chat-c5').type, 'Row');
  assert.equal(composeNodes(filtered.tree, node => /^sidebar-chat-c\d+$/.test(node.props.key ?? '')).length, 1);
});

test('search matches workspace animation and input decoration and retains an active hidden filter', async () => {
  const chats = [summary('c1'), summary('c2')];
  const screen = mount(context(chats), catalog(chats));
  const loaded = await screen.load();
  const container = keyedNode(loaded.tree, 'sidebar-search-container');
  assert.equal(container.props.animation.durationMillis, 180);
  assert.equal(container.props.animation.curve, 'easeOutCubic');
  assert.equal(container.props.animation.animateContentSize, true);
  assert.equal(composeNodes(loaded.tree, node => node.props.key === 'sidebar-search').length, 0);
  const opened = await screen.click(loaded.tree, 'sidebar-search-toggle');
  if (process.env.OPERIT_NATIVE_SIDEBAR_SEARCH_FIXTURE) await writeFile(process.env.OPERIT_NATIVE_SIDEBAR_SEARCH_FIXTURE, JSON.stringify(keyedNode(opened.tree, 'sidebar-search-container'), null, 2) + '\n');
  const field = keyedNode(opened.tree, 'sidebar-search');
  assert.equal(field.props.decoration.isDense, true);
  assert.equal(field.props.decoration.filled, false);
  assert.equal(keyedNode(opened.tree, 'sidebar-search-surface').props.themeSurface, 'sidebarButton');
  assert.equal(field.props.decoration.cornerRadius, 14);
  assert.equal(field.props.decoration.contentPadding.horizontal, 12);
  assert.equal(field.props.decoration.contentPadding.vertical, 10);
  assert.equal(field.slots.leadingIcon[0].props.size, 20);
  const filtered = await screen.dispatch(field.props.onValueChange, 'c2');
  const closed = await screen.click(filtered.tree, 'sidebar-search-toggle');
  assert.equal(composeNodes(closed.tree, node => node.props.key === 'sidebar-search').length, 0);
  assert.ok(keyedNode(closed.tree, 'sidebar-chat-c2'));
  assert.equal(composeNodes(closed.tree, node => node.props.key === 'sidebar-chat-c1').length, 0);
  const toggle = keyedNode(closed.tree, 'sidebar-search-toggle');
  assert.equal(toggle.children[0].props.name, 'SearchRounded');
  assert.equal(toggle.children[0].props.tint.__colorToken, 'primary');
  const reopened = await screen.click(closed.tree, 'sidebar-search-toggle');
  assert.equal(keyedNode(reopened.tree, 'sidebar-search').props.value, 'c2');
});

/** Checks transport growth and backend isolation through the actual compiled sidebar and SDK. */
test('expanded conversations recycle bounded windows without catalog IO and restore the preview after search', async () => {
  const chats = Array.from({ length: 2000 }, (_, i) => summary('c' + i, { group: null }));
  const data = catalog(chats);
  data.sections[0].conversationGroups = []; data.sections[0].ungroupedChats = chats;
  const screen = mount(context(chats), data);
  const loaded = await screen.load(), calls = screen.calls.length;
  const before = screen.events.length;
  const expanded = await screen.click(loaded.tree, 'sidebar-preview-ungrouped:card:travel');
  const targets = composeNodes(expanded.tree, node => node.type === 'DragTarget');
  const visibleChats = composeNodes(expanded.tree, node => /^sidebar-chat-c\d+$/.test(node.props.key ?? '')).length;
  assert.equal(visibleChats, 14);
  assert.equal(composeNodes(expanded.tree, node => node.type === 'Text' && node.props.text === '展开更多 1986').length, 1);
  assert.equal(expanded.tree.type, 'LazyColumn');
  assert.equal(expanded.tree.props.viewport.itemCount, 14 + 3);
  assert.equal(expanded.tree.props.viewport.variableExtent, true);
  assert.ok(keyedNode(expanded.tree, 'sidebar-chat-c0'));
  assert.equal(composeNodes(expanded.tree, node => node.props.key === 'sidebar-chat-c1999').length, 0);
  assert.ok(targets.every(node => node.props.acceptedData === undefined));
  assert.equal(targets.reduce((count, node) => count + (node.props.excludedData?.length ?? 0), 0), visibleChats);
  assert.ok(targets.every(node => node.props.acceptedTypes.length === (node.props.key.startsWith('sidebar-category-drop-') ? 2 : 1)));
  assert.equal(screen.calls.length, calls, 'Local expansion must not read authoritative catalogs or resources');
  assert.equal(screen.events.length - before, 1, 'A synchronous toggle must render only its final commit');
  const update = screen.events[before].response.update;
  assert.ok(update.instances.every(node => node.id.length < 12), 'Transport handles must not carry ancestor paths');
  assert.ok(JSON.stringify(update).length < 24 * 8000, 'Expansion transport is bounded by the live window');
  const next = await screen.click(expanded.tree, 'sidebar-preview-ungrouped:card:travel');
  assert.equal(next.tree.props.viewport.itemCount, 24 + 3);
  const opened = await screen.click(next.tree, 'sidebar-search-toggle');
  const search = keyedNode(opened.tree, 'sidebar-search');
  const results = await screen.dispatch(search.props.onValueChange, '对话');
  const originalAction = keyedNode(results.tree, 'sidebar-chat-menu-c0').props.onSelected;
  const toolbar = keyedNode(results.tree, 'sidebar-search-toggle');
  const middle = await screen.dispatch(results.tree.props.viewport.onRangeChanged, { firstIndex: 998, lastIndex: 1022 });
  assert.equal(middle.tree.props.viewport.firstIndex, 998);
  assert.equal(composeNodes(middle.tree, node => /^sidebar-chat-c\d+$/.test(node.props.key ?? '')).length, 24);
  assert.ok(keyedNode(middle.tree, 'sidebar-chat-c1000'));
  assert.equal(keyedNode(middle.tree, 'sidebar-search-toggle').props.onClick.__actionId, toolbar.props.onClick.__actionId);
  await assert.rejects(async () => screen.dispatch(originalAction, 0), /not found/);
  const total = middle.tree.props.viewport.itemCount;
  const end = await screen.dispatch(middle.tree.props.viewport.onRangeChanged,
    { firstIndex: total - 24, lastIndex: total });
  assert.ok(keyedNode(end.tree, 'sidebar-chat-c1999'));
  const restored = await screen.dispatch(keyedNode(end.tree, 'sidebar-search').props.onValueChange, '');
  assert.equal(restored.tree.props.viewport.firstIndex, 27 - 24);
  assert.equal(restored.tree.props.viewport.itemCount, 24 + 3);
  assert.ok(keyedNode(restored.tree, 'sidebar-chat-c23'));
  assert.equal(screen.calls.length, calls);
});

/** Collects avatar metadata through real window actions without materializing the full tree. */
async function windowedAvatars(screen, initial) {
  const avatars = new Map();
  let tree = initial;
  for (let first = 0; first < initial.props.viewport.itemCount; first += 24) {
    if (first > 0) {
      ({ tree } = await screen.dispatch(tree.props.viewport.onRangeChanged,
        { firstIndex: first, lastIndex: Math.min(first + 24, initial.props.viewport.itemCount) }));
    }
    for (const node of composeNodes(tree, node => node.type === 'Image')) avatars.set(node.props.key, node.props.uri);
    assert.ok(tree.children.length <= 26, 'Only a window and its static toolbar may be delivered');
  }
  return avatars;
}

test('obsolete sidebar browser files, registration and archive builder are removed', async () => {
  for (const path of ['web/sidebar.ts', 'web/features/sidebar/controller.ts', 'resources/character-sidebar.html']) {
    await assert.rejects(access(new URL('../' + path, import.meta.url)), { code: 'ENOENT' });
  }
  const manifest = JSON.parse(await readFile(new URL('../manifest.json', import.meta.url), 'utf8'));
  assert.equal(manifest.resources.some(resource => resource.key === 'character_sidebar_html'), false);
  const build = await readFile(new URL('../scripts/build.mjs', import.meta.url), 'utf8');
  assert.doesNotMatch(build, /buildSidebarScript|createSidebarHtmlDocument|web\/sidebar\.ts|character-sidebar\.html/);
});


for (const entry of ['longPress', 'popup']) {
  test(entry + ' promotes only child conversations and refreshes their parent projection', async () => {
    let chats = [summary('c1'), summary('c2', { parentChatId: 'c1' }), summary('c3', { parentChatId: 'c2' })];
    const mutations = [];
    let screen;
    screen = mount(context(chats), catalog(chats), {
      catalog: async request => catalog(request.chatSidebar.chats),
      chat: { promoteToRoot: async id => {
        mutations.push(id);
        chats = chats.map(chat => chat.id === id ? { ...chat, parentChatId: null } : chat);
        await screen.update(context(chats));
        return '';
      } },
    });
    let { tree } = await screen.load();
    ({ tree } = await screen.click(tree, 'sidebar-children-c1'));
    const rootMenu = keyedNode(tree, 'sidebar-chat-menu-c1');
    assert.equal(rootMenu.props.items.some(item => item.label === '提升为主对话'), false);
    let result;
    if (entry === 'popup') {
      const menu = keyedNode(tree, 'sidebar-chat-menu-c2');
      const index = menu.props.items.findIndex(item => item.label === '提升为主对话');
      assert.ok(index >= 0);
      result = await screen.dispatch(menu.props.onSelected, index);
    } else {
      const combined = keyedNode(tree, 'sidebar-chat-hit-c2').props.modifier.__modifierOps
        .find(op => op.name === 'combinedClickable').args[0];
      const opened = await screen.dispatch(combined.onLongClick);
      const tile = composeNodes(opened.tree, node => node.type === 'Surface' && node.props.onClick
        && composeNodes(node, child => child.type === 'Text' && child.props.text === '提升为主对话').length > 0)[0];
      assert.ok(tile);
      result = await screen.dispatch(tile.props.onClick);
    }
    assert.deepEqual(mutations, ['c2']);
    assert.equal(result.state['native-sidebar-state'].error, '');
    assert.equal(result.state['native-sidebar-state'].dialog, null);
    assert.equal(chats[1].parentChatId, null);
    assert.equal(chats[2].parentChatId, 'c2');
    assert.equal(keyedNode(result.tree, 'sidebar-chat-menu-c2').props.items.some(item => item.label === '提升为主对话'), false);
  });
}

test('generic long press and swipe callbacks render plugin-owned actions and confirmation dialogs', async () => {
  const chats = [summary('c1'), summary('c2'), summary('c3')], screen = mount(context(chats), catalog(chats));
  const {tree} = await screen.load();
  const hit = keyedNode(tree, 'sidebar-chat-hit-c1');
  const combined = hit.props.modifier.__modifierOps.find(op => op.name === 'combinedClickable').args[0];
  const pressed = await screen.dispatch(combined.onLongClick);
  assert.ok(keyedNode(pressed.tree, 'sidebar-edit-dialog'));
  assert.ok(keyedNode(pressed.tree, 'sidebar-chat-actions-scroll'));
  if (process.env.OPERIT_NATIVE_SIDEBAR_ACTIONS_FIXTURE) await writeFile(process.env.OPERIT_NATIVE_SIDEBAR_ACTIONS_FIXTURE, JSON.stringify(pressed.tree, null, 2) + '\n');
  for (const label of ['搜索消息', '查看收藏', '编辑名称', '上移', '下移', '置顶', '锁定', '删除'])
    assert.ok(composeNodes(pressed.tree, node => node.type === 'Text' && node.props.text === label).length > 0, label);
  const rename = await screen.dispatch(keyedNode(tree, 'sidebar-chat-swipe-c1').props.onStartAction);
  assert.equal(keyedNode(rename.tree, 'sidebar-group-name').props.value, '对话 c1');
  const deletion = await screen.dispatch(keyedNode(tree, 'sidebar-chat-swipe-c1').props.onEndAction);
  assert.ok(composeNodes(deletion.tree, node => node.type === 'Text' && node.props.text.includes('确认删除对话')).length > 0);
});

for (const view of ['characters', 'groups']) {
  test(view + ' long press opens a host window without switching the current chat', async () => {
    const chats = [summary('c1'), summary('c2')], roles = catalog(chats);
    const data = view === 'characters' ? roles : { view, scopes: roles.sections.map(section => ({
      id: section.id, title: section.title, ownerSelection: section.selection,
      kind: section.kind, avatarUri: section.avatarUri, groups: section.conversationGroups,
      ungrouped: section.ungroupedChats,
    })) };
    const current = { ...context(chats), input: { view }, chatSidebarCapabilities: { openInWindow: true } };
    const screen = mount(current, data);
    const { tree } = await screen.load();
    const combined = keyedNode(tree, 'sidebar-chat-hit-c2').props.modifier.__modifierOps.find(op => op.name === 'combinedClickable').args[0];
    const pressed = await screen.dispatch(combined.onLongClick);
    const label = composeNodes(pressed.tree, node => node.type === 'Text' && node.props.text === '在新窗口打开');
    assert.equal(label.length, 1);
    const tile = composeNodes(pressed.tree, node => node.type === 'Surface' && node.props.onClick
      && composeNodes(node, child => child === label[0]).length > 0)[0];
    const reads = screen.calls.length;
    const opened = await screen.dispatch(tile.props.onClick);
    assert.deepEqual(JSON.parse(JSON.stringify(opened.actionResult)), { type: 'toolpkg.chat.openInWindow', chatId: 'c2' });
    assert.equal(composeNodes(opened.tree, node => node.type === 'Dialog').length, 0);
    assert.equal(keyedNode(opened.tree, 'sidebar-chat-rail-indicator-c1').props.height, 16);
    assert.equal(keyedNode(opened.tree, 'sidebar-chat-rail-indicator-c2').props.height, 0);
    assert.equal(screen.calls.length, reads);
  });
}

for (const view of ['characters', 'groups']) {
  for (const entry of ['popup', 'longPress']) {
    for (const [label, type] of [['搜索消息', 'toolpkg.chat.searchMessages'], ['查看收藏', 'toolpkg.chat.viewFavorites']]) {
      test(view + ' ' + entry + ' delegates ' + label + ' for the exact conversation to the host', async () => {
        const chats = [summary('c1'), summary('c2')], roles = catalog(chats);
        const data = view === 'characters' ? roles : { view, scopes: roles.sections.map(section => ({
          id: section.id, title: section.title, ownerSelection: section.selection,
          kind: section.kind, avatarUri: section.avatarUri, groups: section.conversationGroups,
          ungrouped: section.ungroupedChats,
        })) };
        const screen = mount({ ...context(chats), input: { view } }, data);
        const { tree } = await screen.load();
        let result;
        const reads = screen.calls.length;
        if (entry === 'popup') {
          const menu = keyedNode(tree, 'sidebar-chat-menu-c2');
          result = await screen.dispatch(menu.props.onSelected, menu.props.items.findIndex(item => item.label === label));
        } else {
          const combined = keyedNode(tree, 'sidebar-chat-hit-c2').props.modifier.__modifierOps.find(op => op.name === 'combinedClickable').args[0];
          const pressed = await screen.dispatch(combined.onLongClick);
          const tile = composeNodes(pressed.tree, node => node.type === 'Surface' && node.props.onClick
            && composeNodes(node, child => child.type === 'Text' && child.props.text === label).length > 0)[0];
          result = await screen.dispatch(tile.props.onClick);
        }
        assert.deepEqual(JSON.parse(JSON.stringify(result.actionResult)), { type, chatId: 'c2' });
        assert.equal(composeNodes(result.tree, node => node.type === 'Dialog').length, 0);
        assert.equal(screen.calls.length, reads, 'lookup must use the validated host activation path');
      });
    }
  }
}

for (const capabilities of [undefined, { openInWindow: false }]) {
  test('long press hides detached windows when host capability is ' + JSON.stringify(capabilities), async () => {
    const chats = [summary('c1')];
    const screen = mount({ ...context(chats), ...(capabilities ? { chatSidebarCapabilities: capabilities } : {}) }, catalog(chats));
    const { tree } = await screen.load();
    const combined = keyedNode(tree, 'sidebar-chat-hit-c1').props.modifier.__modifierOps.find(op => op.name === 'combinedClickable').args[0];
    const pressed = await screen.dispatch(combined.onLongClick);
    assert.equal(composeNodes(pressed.tree, node => node.type === 'Text' && node.props.text === '在新窗口打开').length, 0);
  });
}

test('swipe delete waits for confirmation and cancellation leaves the conversation intact', async () => {
  const chats = [summary('c1')], deleted = [];
  const screen = mount(context(chats), catalog(chats), { chat: {
    deleteChat: async id => { deleted.push(id); return { chatId: id, deletedAt: 1 }; },
  }});
  const { tree } = await screen.load();
  const action = keyedNode(tree, 'sidebar-chat-swipe-c1').props.onEndAction;
  const staged = await screen.dispatch(action);
  assert.deepEqual(deleted, []);
  const cancel = composeNodes(staged.tree, node => node.type === 'TextButton' && node.props.text === '取消')[0];
  const cancelled = await screen.dispatch(cancel.props.onClick);
  assert.equal(composeNodes(cancelled.tree, node => node.type === 'Dialog').length, 0);
  assert.deepEqual(deleted, []);
  const second = await screen.dispatch(action);
  const confirm = composeNodes(second.tree, node => node.type === 'Button' && node.props.text === '确认')[0];
  const confirmed = await screen.dispatch(confirm.props.onClick);
  assert.deepEqual(deleted, ['c1']);
  assert.equal(composeNodes(confirmed.tree, node => node.type === 'Dialog').length, 0);
});

for (const entry of ['popup', 'longPress']) {
  test(entry + ' delete directly removes a conversation without another confirmation', async () => {
    const chats = [summary('c1')], deleted = [];
    const screen = mount(context(chats), catalog(chats), { chat: {
      deleteChat: async id => { deleted.push(id); return { chatId: id, deletedAt: 1 }; },
    }});
    const { tree } = await screen.load();
    let result;
    if (entry === 'popup') {
      result = await screen.dispatch(keyedNode(tree, 'sidebar-chat-menu-c1').props.onSelected, 5);
    } else {
      const hit = keyedNode(tree, 'sidebar-chat-hit-c1');
      const combined = hit.props.modifier.__modifierOps.find(op => op.name === 'combinedClickable').args[0];
      const pressed = await screen.dispatch(combined.onLongClick);
      const tile = composeNodes(pressed.tree, node => node.type === 'Surface' && node.props.onClick
        && composeNodes(node, child => child.type === 'Text' && child.props.text === '删除').length > 0)[0];
      result = await screen.dispatch(tile.props.onClick);
    }
    assert.deepEqual(deleted, ['c1']);
    assert.equal(composeNodes(result.tree, node => node.type === 'Dialog').length, 0);
  });
}

test('direct deletion explains the lock before contacting the host', async () => {
  const chats = [summary('c1', { locked: true })], calls = [];
  const screen = mount(context(chats), catalog(chats), { chat: {
    deleteChat: async id => { calls.push(id); throw new Error('Locked conversation cannot be deleted'); },
  }});
  const { tree } = await screen.load();
  const result = await screen.dispatch(keyedNode(tree, 'sidebar-chat-menu-c1').props.onSelected, 5);
  assert.deepEqual(calls, []);
  assert.equal(composeNodes(result.tree, node => node.type === 'Dialog').length, 0);
  assert.equal(keyedNode(result.tree, 'sidebar-error').props.text, '请先解锁这条对话，再删除。');
});

test('plugin menu delegates pin and lock to the real SDK interface, not native business widgets', async () => {
  const chats = [summary('c1'), summary('c2'), summary('c3')], mutations = [];
  const screen = mount(context(chats), catalog(chats), { chat: {
    updatePinned: async (...args) => { mutations.push(['pin', ...args]); return ''; },
    updateLocked: async (...args) => { mutations.push(['lock', ...args]); return ''; },
  }});
  const {tree} = await screen.load();
  const selected = keyedNode(tree, 'sidebar-chat-menu-c1').props.onSelected;
  await screen.dispatch(selected, 3);
  await screen.dispatch(selected, 4);
  assert.deepEqual(mutations, [['pin', 'c1', true], ['lock', 'c1', true]]);
});

test('long-press pin survives concurrent host reorder and closes the action dialog', async () => {
  let chats = [summary('c1'), summary('c2'), summary('c3')], screen;
  const mutations = [];
  screen = mount(context(chats), catalog(chats), {
    catalog: async request => catalog(request.chatSidebar.chats),
    chat: { updatePinned: async (id, pinned) => {
      mutations.push([id, pinned]);
      chats = chats.map(chat => ({ ...chat, pinned: chat.id === id ? pinned : chat.pinned }))
        .sort((a, b) => Number(b.pinned) - Number(a.pinned));
      await screen.update(context(chats));
      return '';
    } },
  });
  const loaded = await screen.load();
  const longPress = keyedNode(loaded.tree, 'sidebar-chat-hit-c2').props.modifier.__modifierOps
    .find(op => op.name === 'combinedClickable').args[0].onLongClick;
  const opened = await screen.dispatch(longPress);
  const tile = composeNodes(opened.tree, node => node.type === 'Surface' && node.props.onClick
    && composeNodes(node, child => child.type === 'Text' && child.props.text === '置顶').length > 0)[0];
  assert.ok(tile, 'Long press must expose the genuine plugin pin action');
  const result = await screen.dispatch(tile.props.onClick);
  assert.deepEqual(mutations, [['c2', true]]);
  assert.equal(result.state['native-sidebar-state'].dialog, null, result.state['native-sidebar-state'].error);
  assert.equal(result.state['native-sidebar-state'].busy, false);
  assert.equal(result.state['native-sidebar-state'].loading, false);
  assert.equal(composeNodes(result.tree, node => node.type === 'Dialog').length, 0);
  for (const chat of chats) assert.ok(keyedNode(result.tree, 'sidebar-chat-' + chat.id));
});

test('role header drag reorders cards including hidden empty cards without moving conversations', async () => {
  const chats = [summary('c1')], data = catalog(chats);
  data.sections.push({ ...data.sections[0], id: 'card:second', selection: 'card:second',
    chats: [summary('c2')], conversationGroups: [], ungroupedChats: [summary('c2')] });
  const screen = mount(context([...chats, summary('c2')]), data, { domain: request => {
    assert.equal(request.operation, 'character.reorder');
    assert.deepEqual(JSON.parse(JSON.stringify(request.input)), { ids: ['empty', 'second', 'travel'] });
    data.sections.push(data.sections.shift());
    return [];
  } });
  const { tree } = await screen.load();
  const drag = keyedNode(tree, 'sidebar-section-drag-card:travel');
  assert.equal(drag.props.longPress, true);
  assert.equal(drag.props.dragType, 'character-sidebar.section');
  // The drag handle starts a drag immediately (no long press) and shares the
  // header's payload so a drop on either path reorders the same section.
  const handle = keyedNode(tree, 'sidebar-section-handle-card:travel');
  assert.equal(handle.type, 'Draggable');
  assert.equal(handle.props.longPress, undefined);
  assert.equal(handle.props.dragType, 'character-sidebar.section');
  assert.deepEqual(handle.props.data, drag.props.data);
  // The handle sits on the right, so its feedback shifts left to keep the
  // grabbed right edge under the pointer instead of starting the card there.
  const handleFeedback = handle.slots.feedback[0];
  assert.deepEqual(handleFeedback.props.modifier.__modifierOps.find(op => op.name === 'offset').args[0], { x: -180 });
  const result = await screen.dispatch(keyedNode(tree, 'sidebar-category-drop-card:second').props.onDrop, drag.props.data);
  assert.deepEqual(composeNodes(result.tree, node => node.type === 'Draggable' && node.props.dragType === 'character-sidebar.section' && node.props.key?.startsWith('sidebar-section-drag-'))
    .map(node => node.props.data.sectionId), ['card:second', 'card:travel']);
  assert.equal(screen.calls.filter(call => call.name === 'character-memory.domain').length, 1);
  assert.ok(screen.calls.filter(call => call.name === 'character-sidebar.catalog').length >= 2);
});

test('generic drop commits native membership before canonical order, and refuses stale IDs', async () => {
  const chats = [summary('c1'), summary('c2'), summary('c3')], mutations = [];
  const screen = mount(context(chats), catalog(chats), {
    chat: { updateGroup: async (ids,name) => { mutations.push(['membership', Array.from(ids),name]); return ''; }, reorder: async ids => { mutations.push(['order', Array.from(ids)]); return ''; } },
  });
  const {tree} = await screen.load();
  const dropped = await screen.dispatch(keyedNode(tree, 'sidebar-chat-drop-c1').props.onDrop, 'c3');
  assert.deepEqual(mutations, [
    ['membership', ['c3'], '行程分组'],
    ['order', ['c3', 'c1', 'c2']],
  ]);
  const before = mutations.length;
  await assert.rejects(screen.dispatch(keyedNode(dropped.tree, 'sidebar-chat-drop-c1').props.onDrop, 'missing'), /no longer belongs/);
  assert.equal(mutations.length, before);
});

test('failed native membership does not proceed to order mutation', async () => {
  const chats = [summary('c1'), summary('c2'), summary('c3')], orders = [];
  const screen = mount(context(chats), catalog(chats), {
    chat: { updateGroup: async () => { throw new Error('labelled membership failure'); }, reorder: async ids => { orders.push(ids); return ''; } },
  });
  const {tree} = await screen.load();
  await assert.rejects(screen.dispatch(keyedNode(tree, 'sidebar-chat-drop-c1').props.onDrop, 'c3'), /labelled membership failure/);
  assert.equal(orders.length, 0);
});


test('host input refresh during a pending drag retains the live context and clears busy/loading', async () => {
  const chats = [summary('c1'), summary('c2'), summary('c3')];
  let finishOrder, enteredOrder;
  const started = new Promise(resolve => { enteredOrder = resolve; });
  const order = new Promise(resolve => { finishOrder = resolve; });
  const screen = mount(context(chats), catalog(chats), {
    domain: async () => ({}), catalog: async request => catalog(request.chatSidebar.chats),
    chat: { updateGroup: async () => '', reorder: async () => { enteredOrder(); await order; return ''; } },
  });
  const loaded = await screen.load(), bundle = screen.bundle();
  const dropping = screen.dispatch(keyedNode(loaded.tree, 'sidebar-chat-drop-c1').props.onDrop, 'c3');
  await started;
  const updated = screen.update(context([chats[2], chats[0], chats[1]].map((chat,i) => ({...chat, displayOrder:i}))));
  assert.equal(screen.bundle(), bundle, 'input updates must not replace pending refs/promises with serialized snapshots');
  await updated;
  finishOrder();
  await dropping;
  const final = screen.render();
  assert.equal(final.state['native-sidebar-state'].busy, false);
  assert.equal(final.state['native-sidebar-state'].loading, false);
  for (const chat of chats) assert.ok(keyedNode(final.tree, 'sidebar-chat-' + chat.id));
});

test('concurrent input refresh joins the real pending promise instead of leaving a snapshot marker', async () => {
  const chats = [summary('c1'), summary('c2')];
  let finish, calls = 0;
  const wait = new Promise(resolve => { finish = resolve; });
  const screen = mount(context(chats), catalog(chats), { catalog: async () => { calls++; await wait; return catalog(chats); } });
  const loading = screen.load(), refresh = screen.update(context(chats));
  const updated = screen.render();
  assert.equal(calls, 1);
  assert.equal(keyedNode(updated.tree, 'native-character-sidebar').type, 'LazyColumn');
  assert.equal(composeNodes(updated.tree, node => node.type === 'LoadingIndicator').length, 1);
  finish(); await Promise.all([loading, refresh]);
  assert.equal(screen.render().state['native-sidebar-state'].loading, false);
});


test('live metadata refresh retains rows, menus, search and collapse without a loading pane', async () => {
  const chats = [summary('c1'),summary('c2'),summary('c3')];
  let release, reads=0;
  const pending = new Promise(resolve => {release=resolve;});
  const screen = mount(context(chats),catalog(chats),{catalog:async request => {
    if (++reads > 1) await pending;
    return catalog(request.chatSidebar.chats);
  }});
  const loaded = await screen.load();
  await screen.click(loaded.tree,'sidebar-search-toggle');
  const refreshing = screen.update(context(chats.map((chat,i) => ({...chat,title:'Updated '+chat.id,updatedAt:'new',displayOrder:3-i}))));
  const changed = screen.render();
  assert.equal(composeNodes(changed.tree,node => node.type === 'LoadingIndicator').length,0);
  assert.ok(keyedNode(changed.tree,'sidebar-chat-c1'));
  assert.ok(keyedNode(changed.tree,'sidebar-search'));
  assert.equal(keyedNode(changed.tree,'sidebar-chat-title-c1').props.text,'Updated c1');
  const during=screen.render();
  assert.equal(during.state['native-sidebar-state'].loading,false);
  assert.equal(composeNodes(during.tree,node => node.type === 'LoadingIndicator').length,0);
  assert.ok(keyedNode(during.tree,'sidebar-chat-c1'));
  release(); await refreshing;
});

test('new chat inherits the displayed conversation without selecting the global character', async () => {
  const chats = [summary('c1'), summary('c2')], requests = [];
  const screen = mount(context(chats), catalog(chats), { chat: {
    createNew: async request => { requests.push(request); return { chatId: 'new' }; },
    updateGroup: async () => {},
  } });
  await screen.load();
  const { tree } = await screen.update(context(chats, { currentChatId: 'c2' }));
  const result = await screen.dispatch(keyedNode(tree, 'sidebar-new-chat').props.onClick);
  assert.equal(result.actionResult.chatId, 'new');
  assert.equal(requests[0].sourceChatId, 'c2');
  assert.equal(requests[0].input, null);
});

// The toolbar and history controls use the same independently themed sidebar material.
test('new-chat toolbar uses the sidebar material with explicit centered spacing', async () => {
  const chats = [summary('c1')], screen = mount(context(chats), catalog(chats));
  const { tree } = await screen.load();
  const surface = keyedNode(tree, 'sidebar-create-bar');
  assert.equal(surface.type, 'Card');
  assert.equal(surface.props.themeSurface, 'sidebarButton');
  assert.equal(surface.props.height, 34);
  assert.equal(surface.props.shape.cornerRadius, 17);
  assert.equal(surface.props.background, undefined);
  const create = keyedNode(tree, 'sidebar-new-chat');
  assert.equal(create.props.horizontalArrangement, 'center');
  assert.equal(create.props.spacing, 6);
});

test('selection and streaming input changes rerender native rows without reloading the catalog', async () => {
  const chats = [summary('c1'), summary('c2')];
  const screen = mount(context(chats), catalog(chats));
  await screen.load();
  const result = await screen.update(context(chats, { currentChatId: 'c2', activeStreamingChatIds: ['c2'] }));
  assert.equal(screen.calls.filter(call => call.name === 'character-sidebar.catalog').length, 1);
  assert.equal(keyedNode(result.tree, 'sidebar-status-c2').props.running, true);
  assert.equal(keyedNode(result.tree, 'sidebar-status-c2').props.selected, true);
  assert.equal(keyedNode(result.tree, 'sidebar-status-c1').props.selected, false);

  const renamed = chats.map(chat => chat.id === 'c2' ? { ...chat, title: 'Renamed' } : chat);
  await screen.update(context(renamed));
  assert.equal(screen.calls.filter(call => call.name === 'character-sidebar.catalog').length, 2,
    'Actual metadata changes must still reload authoritative classifications');
});

test('native custom avatars carry paths without reading their contents', async () => {
  const chats = Array.from({ length: 17 }, (_, i) => summary('c' + (i + 1), { group: null })), data = catalog(chats);
  data.sections = Array.from({ length: 17 }, (_, i) => ({ ...data.sections[0], id: 'card:avatar-' + i,
    selection: 'card:avatar-' + i, avatarUri: '/test/avatar-' + i + '.png',
    chats: [chats[i]], conversationGroups: [], ungroupedChats: [chats[i]] }));
  let reads = 0;
  const screen = mount(context(chats), data, { readBinary: async () => {
    reads++; throw new Error('Native DSL must leave image reads to the host');
  } });
  const { tree } = await screen.load();
  assert.equal(reads, 0);
  const avatars = await windowedAvatars(screen, tree);
  assert.equal(avatars.size, 17);
  assert.equal(reads, 0);
  for (let i = 0; i < 17; i++) assert.equal(avatars.get('sidebar-avatar-card:avatar-' + i), '/test/avatar-' + i + '.png');
});


test('prepared role data and avatars appear in the first DSL tree before IPC completes', async () => {
  const chats = [summary('c1')], current = context(chats), data = catalog(chats);
  const chatSidebarPrepared = { context: JSON.stringify({ input: current.input, chats }), data,
    defaultAvatar: '/operitapp/data/cache/toolpkg_resource_exports/operit-avatar.png' };
  let finish;
  const pending = new Promise(resolve => { finish = resolve; });
  const session = mount({ ...current, chatSidebarPrepared }, data, { catalog: () => pending });
  assert.ok(keyedNode(session.first.tree, 'sidebar-section-card:travel'), 'First tree must already contain a role category');
  assert.equal(session.calls.length, 0, 'First tree must not depend on a backend read');
  const loading = session.load();
  await Promise.resolve();
  assert.equal(session.calls.filter(call => call.name === 'character-sidebar.catalog').length, 1, 'Warm state must still revalidate');
  finish({ view: 'characters', collapsed: [], sections: [] });
  await loading;
  assert.equal(composeNodes(session.render().tree, node => node.props?.key === 'sidebar-section-card:travel').length, 0,
    'Fresh catalog must replace stale prepared roles');
});

test('prepared sidebar for different history is ignored instead of displaying stale groups', () => {
  const chats = [summary('c1')], current = context(chats);
  const chatSidebarPrepared = { context: JSON.stringify({ input: current.input, chats: [summary('c2')] }),
    data: catalog([summary('c2')]), defaultAvatar: null };
  const session = mount({ ...current, chatSidebarPrepared }, catalog(chats));
  assert.equal(composeNodes(session.first.tree, node => node.props?.key === 'sidebar-section-card:travel').length, 0);
});


test('twenty default avatars serialize resource paths without any binary reads', async () => {
  const chats = Array.from({ length: 20 }, (_, i) => summary('c' + i, { group: null }));
  const data = catalog(chats);
  data.sections = Array.from({ length: 20 }, (_, i) => ({ ...data.sections[0],
    id: 'card:default-' + i, selection: 'card:default-' + i, chats: [chats[i]],
    conversationGroups: [], ungroupedChats: [chats[i]],
  }));
  let reads = 0;
  const screen = mount(context(chats), data, { readBinary: async () => {
    reads++; throw new Error('Unexpected binary read');
  } });
  const { tree } = await screen.load();
  const avatars = await windowedAvatars(screen, tree);
  assert.equal(avatars.size, 20);
  assert.equal(reads, 0);
  assert.equal(screen.calls.filter(call => call.resource).length, 1);
  for (const uri of avatars.values()) assert.equal(uri, '/operitapp/data/cache/toolpkg_resource_exports/operit-avatar.png');
});


test('sidebar content and onLoad complete while default avatar lookup remains pending', async () => {
  let complete;
  const pending = new Promise(resolve => { complete = resolve; });
  const chats = [summary('c1')];
  const screen = mount(context(chats), catalog(chats), { readResource: () => pending });
  const loaded = await screen.load();
  assert.ok(composeNodes(loaded.tree, node => node.type === 'Text' && node.props.text === '旅行角色').length > 0);
  assert.ok(composeNodes(loaded.tree, node => node.type === 'Text' && node.props.text === '对话 c1').length > 0);
  assert.equal(composeNodes(loaded.tree, node => node.type === 'Image' && node.props.uri === '/operitapp/default.png').length, 0);
  complete('/operitapp/default.png');
  await new Promise(resolve => setImmediate(resolve));
  const rendered = screen.render();
  assert.ok(composeNodes(rendered.tree, node => node.type === 'Image' && node.props.uri === '/operitapp/default.png').length > 0);
});

// Host inputs alone must trigger classification; production never manually clicks a lifecycle callback.
test('a newly activated chat refreshes its role category and selection from host inputs alone', async () => {
  const first = summary('c1'), created = summary('c4', { group: null });
  const screen = mount(context([first]), catalog([first]), {
    catalog: async request => catalog(request.chatSidebar.chats),
  });
  await screen.load();
  const result = await screen.update(context([created, first], { currentChatId: created.id }));
  const section = keyedNode(result.tree, 'sidebar-section-card:travel');
  assert.ok(section, 'The real role category must remain present');
  assert.equal(keyedNode(result.tree, 'sidebar-status-c4').props.selected, true);
  assert.equal(keyedNode(result.tree, 'sidebar-status-c1').props.selected, false);
  assert.equal(screen.calls.filter(call => call.name === 'character-sidebar.catalog').length, 2);
});

/** Uses the real retained Compose screen to verify child collapse, updates, indentation and search paths. */
test('parent conversations contain running children without expanding during live updates', async () => {
  const chats = [summary('c1'), summary('c2', { parentChatId: 'c1', title: 'Nested task' }),
    summary('c3', { parentChatId: 'c2', title: 'Deep task' })];
  const screen = mount(context(chats, { activeStreamingChatIds: ['c2'] }), catalog(chats));
  let { tree } = await screen.load();
  assert.ok(keyedNode(tree, 'sidebar-chat-c1'));
  assert.equal(composeNodes(tree, node => node.props.key === 'sidebar-chat-c2').length, 0);
  ({ tree } = await screen.click(tree, 'sidebar-children-c1'));
  assert.ok(keyedNode(tree, 'sidebar-chat-c2'));
  assert.equal(keyedNode(tree, 'sidebar-chat-c2').props.paddingStart - keyedNode(tree, 'sidebar-chat-c1').props.paddingStart, 16);
  assert.equal(composeNodes(tree, node => node.props.key === 'sidebar-chat-c3').length, 0);
  ({ tree } = await screen.click(tree, 'sidebar-children-c1'));
  ({ tree } = await screen.update(context(chats, { activeStreamingChatIds: ['c2', 'c3'] })));
  assert.equal(composeNodes(tree, node => node.props.key === 'sidebar-chat-c2').length, 0);
  ({ tree } = await screen.click(tree, 'sidebar-search-toggle'));
  ({ tree } = await screen.dispatch(keyedNode(tree, 'sidebar-search').props.onValueChange, 'Deep task'));
  for (const id of ['c1', 'c2', 'c3']) assert.ok(keyedNode(tree, 'sidebar-chat-' + id));
  ({ tree } = await screen.dispatch(keyedNode(tree, 'sidebar-search').props.onValueChange, ''));
  assert.equal(composeNodes(tree, node => node.props.key === 'sidebar-chat-c2').length, 0);
  assert.equal(screen.calls.some(call => call.name === 'character-memory.domain'), false);
});
