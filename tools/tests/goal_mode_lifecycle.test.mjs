import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { types } from 'node:util';
import test from 'node:test';
import vm from 'node:vm';

const root = new URL('../../', import.meta.url);
const packageRoot = new URL('plugins/packages/buildin/goal_mode/dist/', root);

/** Loads the shipped plugin and real storage facade over an isolated in-memory host. */
function runtime(records = new Map(), decision = 'completed', options = {}) {
  const modules = new Map(), handlers = new Map(), reviews = [], messages = [], routes = [];
  let version = Math.max(0, ...Array.from(records.values(), entry => Number(entry.version)));
  const key = (collection, id) => JSON.stringify([collection, id]);
  const context = vm.createContext({
    console, Icons: { Assignment: 'assignment' }, getLang: () => 'en',
    ToolPkg: {
      getSpaceDataDir: () => 'runtime/space/plugins/goal_mode',
      ipc: { on: (name, handler) => handlers.set(name, handler) },
    },
    Tools: {
      Chat: {
        async call(request) {
          reviews.push(request);
          if (options.beforeReview) await options.beforeReview(request);
          return { text: JSON.stringify({ decision, reason: 'Reviewed the result', missing: decision === 'incomplete' ? 'Run the final check' : '' }) };
        },
        async sendMessage(message) { messages.push(message); },
      },
      System: { async toast(message) { throw new Error(message); } },
      Storage: { async request(request) {
        switch (request.op) {
          case 'open': return { op: 'open', handle: 'goals', path: request.path };
          case 'get': return { op: 'get', entry: records.get(key(request.collection, request.key)) ?? null };
          case 'commit': {
            if (options.beforeCommit) await options.beforeCommit(request);
            // The native object database checks all requested versions before applying a batch.
            for (const mutation of request.mutations) {
              const actual = records.get(key(mutation.collection, mutation.key))?.version ?? null;
              if (mutation.checkVersion && actual !== mutation.expectedVersion) {
                throw new Error(`Storage version conflict: ${mutation.collection}/${mutation.key}`);
              }
            }
            const committedVersion = String(++version);
            for (const mutation of request.mutations) {
              const identity = key(mutation.collection, mutation.key);
              if (mutation.deleted) records.delete(identity);
              else records.set(identity, { value: mutation.value, version: committedVersion });
            }
            if (options.afterCommit) await options.afterCommit(request);
            return { op: 'commit', version: committedVersion };
          }
          default: throw new Error(`Unexpected storage request: ${request.op}`);
        }
      } },
    },
    __operitExpose(name, value) { context[name] = value; },
  });
  // Exercise the actual route decorator, including a serialized loopback for its remote call path.
  context.__operitNativeAsyncMethodKind = source => {
    const method = Object.values(vm.runInNewContext('({' + source + '})'))[0];
    assert.ok(types.isAsyncFunction(method));
    return types.isGeneratorFunction(method) ? 'generator' : 'function';
  };
  context.__operitNativeShouldRouteToolPkg = () => Boolean(options.remote);
  context.__operitInvokeHostAsync = async (binding, args) => binding(...args);
  context.__operitNativeCallCoreRoute = async (family, methodName, payload) => {
    assert.equal(family, 'callToolPkgRoute');
    const wire = structuredClone(payload);
    routes.push({ methodName, ...wire });
    return structuredClone(await context.__operitInvokeToolPkgRouteLocal({ op: 'call', methodName, ...wire }));
  };
  vm.runInContext(readFileSync(new URL('core/crates/plugin/sdk/src/js_sdk/toolpkg_route_runtime.js', root), 'utf8'), context);
  vm.runInContext(readFileSync(new URL('core/crates/plugin/sdk/src/js_sdk/storage_runtime.js', root), 'utf8'), context);
  vm.runInContext('__operitInstallToolPkgRouteApi(); __operitInstallStorageFacade()', context);
  function load(url) {
    if (modules.has(url.href)) return modules.get(url.href).exports;
    const module = { exports: {} };
    modules.set(url.href, module);
    vm.runInContext(`(function(module, exports, require) {${readFileSync(url, 'utf8')}\n})`, context)(
      module, module.exports, name => load(new URL(name, url)),
    );
    return module.exports;
  }
  return {
    plugin: load(new URL('plugin/goal_mode_plugin.js', packageRoot)),
    service: load(new URL('shared/goal_mode_ipc.js', packageRoot)).GoalService,
    panel: load(new URL('ui/goal_panel/index.ui.js', packageRoot)).default,
    records, reviews, messages, routes,
  };
}

const chatId = 'goal-chat';
const input = (eventName, text) => ({ eventName, eventPayload: { chatId, text } });
const menu = (action, toggleId) => ({ eventPayload: { chatId, action, toggleId } });

/** Renders the shipped panel with a snapshot supplied by its goal subscription. */
function renderPanel(panel, goal) {
  const UI = new Proxy({}, { get: (_, type) => (props, children) => ({ type, props, children }) });
  return panel({
    UI,
    useState: (key, fallback) => [key === 'chatId' ? chatId : key === 'goal' ? goal : fallback, () => {}],
    useRef: (_, value) => ({ current: value }),
    useEffect() {},
  });
}

test('valid preflight never routes or reads the slot; only invalid text needs its state', async () => {
  const { plugin, service } = runtime();
  let reads = 0;
  service.inputEnabled = async () => { reads++; return false; };
  assert.equal(await plugin.onChatInput(input('submit_requested', 'ordinary text')), null);
  assert.equal(reads, 0);
  assert.equal(await plugin.onChatInput(input('submit_requested', '   ')), null);
  assert.equal(reads, 1);
});

test('armed input creates the durable goal on submitted, injects supervision and exposes composer controls', async () => {
  const { plugin, service, panel } = runtime();
  assert.equal(await service.read(chatId), null);
  assert.ok(!JSON.stringify(renderPanel(panel, null)).includes('goal.composer'));
  await plugin.onInputMenuToggle(menu('toggle', 'goal_mode_input_slot'));
  assert.equal((await plugin.onInputMenuToggle(menu('create'))).toggles[0].isChecked, true);
  assert.equal(await plugin.onChatInput(input('submit_requested', 'Verify the release')), null);
  assert.equal(await service.read(chatId), null, 'preflight must not create a goal before acceptance');
  await plugin.onChatInput(input('submitted', 'Verify the release'));
  const goal = await service.read(chatId);
  assert.equal(goal.objective, 'Verify the release');
  assert.equal(goal.status, 'active');
  assert.equal(await service.inputEnabled(chatId), false);
  assert.equal((await plugin.onInputMenuToggle(menu('create'))).toggles[0].isChecked, false);
  const result = await plugin.onPromptFinalize({
    eventName: 'before_send_to_model',
    eventPayload: { chatId, useEnglish: true, preparedHistory: [{ kind: 'SYSTEM', content: 'Existing instructions' }] },
  });
  assert.match(result.preparedHistory[0].content, /Existing instructions[\s\S]*Goal: Verify the release/);
  const ui = JSON.stringify(renderPanel(panel, goal));
  for (const value of ['goal.composer', 'goal.pause', 'goal.clear', 'Verify the release']) assert.ok(ui.includes(value));
  await plugin.onChatInput(input('submitted', 'An ordinary follow-up'));
  assert.equal((await service.read(chatId)).objective, 'Verify the release');
});

test('invalid preflight keeps the input armed and leaves the goal absent', async () => {
  const { plugin, service } = runtime();
  await plugin.onInputMenuToggle(menu('toggle', 'goal_mode_input_slot'));
  for (const text of ['', 'x'.repeat(4001)]) {
    assert.equal((await plugin.onChatInput(input('submit_requested', text))).action, 'Block');
    assert.equal(await service.inputEnabled(chatId), true);
    assert.equal(await service.read(chatId), null);
  }
});

test('accepted goals survive runtime reload and completed replies are reviewed once', async () => {
  const first = runtime();
  await first.service.setInput(chatId, true);
  await first.plugin.onChatInput(input('submitted', 'Check the result'));
  const { plugin, service, reviews, messages, panel } = runtime(first.records);
  assert.equal((await service.read(chatId)).objective, 'Check the result');
  const event = { eventName: 'message_persisted', eventPayload: {
    chatId, sender: 'ai', timestamp: 123, completedAt: 456, content: 'Checked the actual result.',
  } };
  await plugin.onChatMessagePersisted(event);
  await plugin.onChatMessagePersisted(event);
  assert.equal(reviews.length, 1);
  assert.match(reviews[0].turns[1].content, /Goal: Check the result/);
  const goal = await service.read(chatId);
  assert.equal(goal.status, 'completed');
  assert.equal(goal.lastReviewedMessageTimestamp, 123);
  assert.ok(JSON.stringify(renderPanel(panel, goal)).includes('checkCircle'));
  assert.equal(messages.length, 0);
});

for (const decision of ['incomplete', 'insufficient']) test(`an ${decision} review continues through a hidden automatic trigger`, async () => {
  const { plugin, service, messages } = runtime(new Map(), decision);
  await service.set(chatId, 'Check the release');
  await plugin.onChatMessagePersisted({ eventName: 'message_persisted', eventPayload: {
    chatId, sender: 'ai', timestamp: 321, completedAt: 654, content: 'Prepared a draft.',
  } });
  assert.equal((await service.read(chatId)).status, 'active');
  assert.equal(messages.length, 1);
  assert.equal(messages[0].chatId, chatId);
  assert.equal(messages[0].turn.hideUserMessage, true);
  assert.match(messages[0].input.text, decision === 'incomplete' ? /Run the final check/ : /逐项检查/);
});

test('pause, resume and clear update the panel and supervision together', async () => {
  const { plugin, service, panel } = runtime();
  await service.set(chatId, 'Check the release');
  await service.status(chatId, 'paused');
  assert.ok(JSON.stringify(renderPanel(panel, await service.read(chatId))).includes('goal.resume'));
  const event = { eventName: 'before_send_to_model', eventPayload: { chatId, preparedHistory: [] } };
  assert.equal(await plugin.onPromptFinalize(event), null);
  await service.status(chatId, 'active');
  assert.equal((await plugin.onPromptFinalize(event)).preparedHistory.length, 1);
  await service.clear(chatId);
  assert.equal(await service.read(chatId), null);
  assert.ok(!JSON.stringify(renderPanel(panel, null)).includes('goal.composer'));
});

/** Holds a real plugin review at its model-call boundary until the test releases it. */
function reviewGate() {
  let entered, release;
  const started = new Promise(resolve => { entered = resolve; });
  const pending = new Promise(resolve => { release = resolve; });
  return { started, release, async beforeReview() { entered(); await pending; } };
}
const reply = timestamp => ({ eventName: 'message_persisted', eventPayload: {
  chatId, sender: 'ai', timestamp, completedAt: timestamp + 1, content: 'Finished the original task.',
} });

for (const decision of ['completed', 'incomplete']) test(`stale ${decision} review does not affect a replaced goal`, { timeout: 5000 }, async () => {
  const gate = reviewGate();
  const { plugin, service, messages } = runtime(new Map(), decision, gate);
  await service.set(chatId, 'Original task');
  const reviewing = plugin.onChatMessagePersisted(reply(123));
  await gate.started;
  const replacement = await service.set(chatId, 'New task');
  gate.release();
  await reviewing;
  assert.deepEqual(await service.read(chatId), replacement);
  assert.equal(messages.length, 0);
});

test('a paused goal is not checkpointed or continued by its pending review', { timeout: 5000 }, async () => {
  const gate = reviewGate();
  const { plugin, service, messages } = runtime(new Map(), 'incomplete', gate);
  await service.set(chatId, 'Check the release');
  const reviewing = plugin.onChatMessagePersisted(reply(123));
  await gate.started;
  const paused = await service.status(chatId, 'paused');
  gate.release();
  await reviewing;
  assert.deepEqual(await service.read(chatId), paused);
  assert.equal(messages.length, 0);
});

test('clearing and recreating an identical objective invalidates the old review', { timeout: 5000 }, async () => {
  const gate = reviewGate();
  const { plugin, service, messages } = runtime(new Map(), 'completed', gate);
  await service.set(chatId, 'Check the release');
  const reviewing = plugin.onChatMessagePersisted(reply(123));
  await gate.started;
  await service.clear(chatId);
  const replacement = await service.set(chatId, 'Check the release');
  gate.release();
  await reviewing;
  assert.deepEqual(await service.read(chatId), replacement);
  assert.equal(messages.length, 0);
});

test('a replacement arriving during the review commit is preserved', { timeout: 5000 }, async () => {
  const options = {};
  const { plugin, service, messages } = runtime(new Map(), 'completed', options);
  await service.set(chatId, 'Original task');
  let replacement;
  options.beforeCommit = async request => {
    if (request.mutations.some(mutation => mutation.collection === 'goals' && mutation.value?.status === 'completed')) {
      delete options.beforeCommit;
      replacement = await service.set(chatId, 'New task during storage write');
    }
  };
  await plugin.onChatMessagePersisted(reply(123));
  assert.ok(replacement, 'must intercept the completion write');
  assert.deepEqual(await service.read(chatId), replacement);
  assert.equal(messages.length, 0);
});

test('review checkpoints and automatic continuations do not move backwards on out-of-order results', { timeout: 5000 }, async () => {
  const gate = reviewGate();
  const options = { beforeReview: gate.beforeReview };
  const { plugin, service, messages } = runtime(new Map(), 'incomplete', options);
  await service.set(chatId, 'Check the release');
  const slowReview = plugin.onChatMessagePersisted(reply(123));
  await gate.started;
  delete options.beforeReview;
  await plugin.onChatMessagePersisted(reply(456));
  gate.release();
  await slowReview;
  assert.equal((await service.read(chatId)).lastReviewedMessageTimestamp, 456);
  assert.equal(messages.length, 1);
});

test('a new goal committed before the checkpoint receipt returns is not automatically continued', { timeout: 5000 }, async () => {
  const options = {};
  const { plugin, service, messages } = runtime(new Map(), 'incomplete', options);
  await service.set(chatId, 'Original task');
  let replacement;
  options.afterCommit = async request => {
    if (request.mutations.some(mutation => mutation.collection === 'goals' && mutation.value?.lastReviewedMessageTimestamp === 123)) {
      delete options.afterCommit;
      replacement = await service.set(chatId, 'New task after checkpoint');
    }
  };
  await plugin.onChatMessagePersisted(reply(123));
  assert.ok(replacement, 'must intercept the review checkpoint receipt');
  assert.deepEqual(await service.read(chatId), replacement);
  assert.equal(messages.length, 0);
});

test('a failed checkpoint is not mistaken for a version conflict or followed by an automatic turn', async () => {
  const options = {};
  const { plugin, service, messages, reviews } = runtime(new Map(), 'incomplete', options);
  const before = await service.set(chatId, 'Check the release');
  options.beforeCommit = request => {
    if (request.mutations.some(mutation => mutation.collection === 'goals' && mutation.value?.lastReviewedMessageTimestamp === 123)) {
      throw new Error('Storage write failed');
    }
  };
  await assert.rejects(plugin.onChatMessagePersisted(reply(123)), /Storage write failed/);
  assert.deepEqual(await service.read(chatId), before);
  assert.equal(messages.length, 0);
  delete options.beforeCommit;
  await plugin.onChatMessagePersisted(reply(123));
  assert.equal(reviews.length, 2);
  assert.equal(messages.length, 1);
  assert.equal((await service.read(chatId)).lastReviewedMessageTimestamp, 123);
});

test('another chat changes independently while a goal review is outstanding', { timeout: 5000 }, async () => {
  const gate = reviewGate();
  const { plugin, service, messages } = runtime(new Map(), 'completed', gate);
  await service.set(chatId, 'Check the release');
  const reviewing = plugin.onChatMessagePersisted(reply(123));
  await gate.started;
  const other = await service.set('other-chat', 'Independent task');
  gate.release();
  await reviewing;
  assert.equal((await service.read(chatId)).status, 'completed');
  assert.equal((await service.read(chatId)).lastReviewedMessageTimestamp, 123);
  assert.deepEqual(await service.read('other-chat'), other);
  assert.equal(messages.length, 0);
});

/** Stores the fixture's object records on disk so reloads exercise actual durable bytes. */
function diskRecords(path) {
  const database = new DatabaseSync(path);
  database.exec('CREATE TABLE IF NOT EXISTS records (identity TEXT PRIMARY KEY, value TEXT NOT NULL, version TEXT NOT NULL)');
  return {
    get(identity) {
      const row = database.prepare('SELECT value, version FROM records WHERE identity = ?').get(identity);
      return row ? { value: JSON.parse(row.value), version: row.version } : undefined;
    },
    set(identity, entry) {
      database.prepare('INSERT INTO records VALUES (?, ?, ?) ON CONFLICT(identity) DO UPDATE SET value=excluded.value, version=excluded.version')
        .run(identity, JSON.stringify(entry.value), entry.version);
    },
    delete(identity) { database.prepare('DELETE FROM records WHERE identity = ?').run(identity); },
    values() {
      return database.prepare('SELECT value, version FROM records').all()
        .map(row => ({ value: JSON.parse(row.value), version: row.version }));
    },
    close() { database.close(); },
  };
}

test('routed reviews preserve the replacement and its later completion across a disk reload', { timeout: 5000 }, async t => {
  const directory = mkdtempSync(join(tmpdir(), 'operit-goal-test-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const path = join(directory, 'goals.sqlite');
  let records = diskRecords(path);
  try {
    const gate = reviewGate();
    const first = runtime(records, 'completed', { remote: true, beforeReview: gate.beforeReview });
    await first.service.set(chatId, 'Original task');
    const reviewing = first.plugin.onChatMessagePersisted(reply(123));
    await gate.started;
    await first.service.set(chatId, 'Replacement task');
    gate.release();
    await reviewing;
    assert.equal((await first.service.read(chatId)).status, 'active');
    assert.equal(first.messages.length, 0);
    assert.ok(first.routes.some(route => route.methodName === 'GoalService.reviewSnapshot'));
    assert.ok(first.routes.some(route => route.methodName === 'GoalService.commitReview' &&
      route.arguments[0] === chatId && typeof route.arguments[1] === 'string'));
    records.close();
    records = diskRecords(path);
    const second = runtime(records, 'completed', { remote: true });
    assert.equal((await second.service.read(chatId)).objective, 'Replacement task');
    await second.plugin.onChatMessagePersisted(reply(456));
    const completed = await second.service.read(chatId);
    assert.equal(completed.status, 'completed');
    assert.equal(completed.lastReviewedMessageTimestamp, 456);
    const durable = records.get(JSON.stringify(['goals', chatId])).value;
    assert.equal(durable.status, 'completed');
    assert.equal(durable.lastReviewedMessageTimestamp, 456);
  } finally {
    records.close();
  }
});
