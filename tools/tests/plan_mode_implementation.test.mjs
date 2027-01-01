import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { DatabaseSync } from 'node:sqlite';
import { types } from 'node:util';
import test from 'node:test';
import vm from 'node:vm';

const root = new URL('../../', import.meta.url);
const packageRoot = new URL('plugins/packages/buildin/plan_mode/dist/', root);

/** Runs the packaged plugin, SDK storage facade and crypto bridge over a bounded storage host. */
function runtime(options = {}) {
  const records = options.records ?? new Map(), handlers = new Map(), modules = new Map();
  const messages = [], toasts = [], watchKeys = [], routes = [];
  let version = Math.max(0, ...Array.from(records.values(), record => Number(record.version) || 0)), failPlanWrite = false;
  const recordKey = (collection, key) => JSON.stringify([collection, key]);
  const entry = (collection, key) => records.get(recordKey(collection, key)) ?? null;
  const context = vm.createContext({
    console: { ...console, verbose() {} }, Icons: { Assignment: 'assignment' }, getLang: () => 'en',
    ToolPkg: {
      getSpaceDataDir: () => 'runtime/space/plugins/plan_mode',
      ipc: {
        on: (channel, handler) => handlers.set(channel, handler),
        call: async (channel, payload) => {
          assert.ok(handlers.has(channel), `Missing IPC endpoint: ${channel}`);
          return handlers.get(channel)(payload);
        },
      },
    },
    Tools: {
      Chat: { async sendMessage(message) {
        messages.push(message);
        if (options.send) return await options.send(message);
        return { outcome: { type: 'committed', status: 'completed', userMessageTimestamp: 1 } };
      } },
      System: { async toast(message) { toasts.push(message); } },
      Storage: { async request(request) {
        switch (request.op) {
          case 'open': return { op: 'open', handle: 'plans', path: request.path };
          case 'close': return { op: 'close' };
          case 'get': return { op: 'get', entry: entry(request.collection, request.key) };
          case 'commit': {
            if (options.beforeCommit) await options.beforeCommit(request);
            const seen = new Set();
            for (const mutation of request.mutations) {
              const identity = recordKey(mutation.collection, mutation.key);
              // Match commitValues in PluginStorage.rs, including UTF-8 byte and C1 control limits.
              if (!mutation.key || Buffer.byteLength(mutation.key, 'utf8') > 1024 ||
                  /[\u0000-\u001f\u007f-\u009f]/u.test(mutation.key) || seen.has(identity)) {
                throw new Error('Invalid or duplicated mutation key');
              }
              seen.add(identity);
              if (mutation.checkVersion && (entry(mutation.collection, mutation.key)?.version ?? null) !== mutation.expectedVersion) {
                throw new Error(`Storage version conflict: ${mutation.collection}/${mutation.key}`);
              }
            }
            if (failPlanWrite && request.mutations.some(mutation => mutation.collection === 'plans')) {
              failPlanWrite = false;
              throw new Error('Plan write failed');
            }
            const committedVersion = String(++version);
            for (const mutation of request.mutations) {
              const identity = recordKey(mutation.collection, mutation.key);
              if (mutation.deleted) records.delete(identity);
              else records.set(identity, { value: mutation.value, version: committedVersion });
            }
            return { op: 'commit', version: committedVersion };
          }
          default: throw new Error(`Unexpected storage request: ${request.op}`);
        }
      } },
    },
    __operitExpose(name, value) { context[name] = value; },
    __operitNativeCrypto(algorithm, operation, args) {
      assert.equal(algorithm, 'md5');
      assert.equal(operation, 'hash');
      return createHash(algorithm).update(args[0], 'utf8').digest('hex');
    },
    __operitInvokeHostAsync: (binding, args) => binding(...args),
    async __operitNativeWaitPluginStorageRecord(handle, collection, key) {
      watchKeys.push(key);
      return entry(collection, key);
    },
  });
  context.__operitNativeAsyncMethodKind = source => {
    const method = Object.values(vm.runInNewContext('({' + source + '})'))[0];
    assert.ok(types.isAsyncFunction(method));
    return types.isGeneratorFunction(method) ? 'generator' : 'function';
  };
  context.__operitNativeShouldRouteToolPkg = () => Boolean(options.remote);
  context.__operitNativeCallCoreRoute = async (family, methodName, payload) => {
    assert.equal(family, 'callToolPkgRoute');
    const wire = structuredClone(payload);
    routes.push({ methodName, ...wire });
    return structuredClone(await context.__operitInvokeToolPkgRouteLocal({ op: 'call', methodName, ...wire }));
  };
  for (const path of [
    'core/crates/plugin/sdk/src/js_sdk/toolpkg_route_runtime.js',
    'core/crates/plugin/sdk/src/js_sdk/storage_runtime.js',
    'core/crates/plugin/javascript-bridge/src/javascript/CryptoJS.script.js',
  ]) vm.runInContext(readFileSync(new URL(path, root), 'utf8'), context);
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
  const plugin = load(new URL('plugin/plan_mode_plugin.js', packageRoot));
  const handoff = load(new URL('shared/plan_mode_handoff.js', packageRoot));
  const state = load(new URL('shared/plan_mode_state.js', packageRoot));
  const modes = load(new URL('shared/plan_mode_mode.js', packageRoot));
  return {
    plugin, handoff, modes, records, messages, toasts, watchKeys, routes, entry,
    failNextPlanWrite() { failPlanWrite = true; },
    start: (chatId, planContent) => handlers.get('plan_mode.start_implementation')({ chatId, planContent }),
    async track(chatId) {
      await state.upsertTrackedChatViewAsync({ chatId, viewId: 'view', runtime: 'main', title: 'Test', updatedAt: 1 });
      await modes.enablePlanModeForChat(chatId);
    },
  };
}

/** Compares a tracked plan with and without permission to use its tools. */
test('plan prompts respect tool permission during composition, sending and estimation', async () => {
  const f = runtime(), chatId = 'chat-1';
  await f.track(chatId);
  const eventPayload = { chatId, promptFunctionType: 'CHAT', useEnglish: true, systemPrompt: 'role',
    preparedHistory: [{ kind: 'SYSTEM', content: 'role' }], toolsEnabled: false };
  const compose = { eventName: 'after_compose_system_prompt', eventPayload };
  const finalize = { eventName: 'before_send_to_model', eventPayload };
  assert.equal(await f.plugin.onSystemPromptCompose(compose), null);
  assert.equal(await f.plugin.onPromptFinalize(finalize), null);
  assert.equal(await f.plugin.onPromptEstimateFinalize(finalize), null);
  eventPayload.toolsEnabled = true;
  const { systemPrompt } = await f.plugin.onSystemPromptCompose(compose);
  assert.match(systemPrompt, /currently in plan mode/);
  assert.equal((await f.plugin.onPromptFinalize(finalize)).preparedHistory[0].content, systemPrompt);
  assert.equal((await f.plugin.onPromptEstimateFinalize(finalize)).preparedHistory[0].content, systemPrompt);
});

for (const [name, content] of [
  ['multiline Chinese plan', '# 预期产出\n一条对话回复。\n\n## 后续可选项\n检查工作区。'],
  ['long single-line plan', '实施步骤'.repeat(500)],
  ['plan with C1 controls', '检查\u0085执行'],
]) {
  test(`${name} starts through real IPC, persists the plan and prevents duplicate sends`, async () => {
    const f = runtime(), chatId = 'chat-1';
    await f.track(chatId);
    assert.equal((await f.start(chatId, content)).success, true);
    assert.equal(f.entry('plans', chatId).value.content, content + '\n');
    assert.equal(await f.modes.isPlanModeEnabledForChat(chatId), false);
    assert.equal(await f.handoff.isPlanStarted(chatId, content), true);
    assert.equal(f.messages.length, 1);
    assert.equal(f.messages[0].chatId, chatId);
    assert.equal((await f.start(chatId, content)).alreadyStarted, true);
    assert.equal(f.messages.length, 1);
    assert.ok(f.toasts.every(message => !message.includes('Failed')));
  });
}

test('handoff identity normalizes line endings and separates chats and different plans', async () => {
  const f = runtime(), plan = '步骤一\n步骤二';
  assert.equal(await f.handoff.claimPlanStart('chat-1', plan), true);
  assert.equal(await f.handoff.isPlanStarted('chat-1', '  步骤一\r\n步骤二\n'), true);
  assert.equal(await f.handoff.claimPlanStart('chat-1', '步骤一\r\n步骤二'), false);
  assert.equal(await f.handoff.isPlanStarted('chat-2', plan), false);
  assert.equal(await f.handoff.claimPlanStart('chat-2', plan), true);
  assert.equal(await f.handoff.claimPlanStart('chat-1', plan + '修改'), true);
  assert.equal(await f.handoff.claimPlanStart('chat-1', ' \n '), false);
});

test('existing valid handoff keys remain readable at the UTF-8 byte limit', async () => {
  const f = runtime(), chatId = 'c';
  for (const plan of ['legacy plan', '短计划', '中'.repeat(339) + '😀', 'a'.repeat(1021)]) {
    const key = '1:c' + plan;
    assert.ok(Buffer.byteLength(key, 'utf8') <= 1024);
    f.records.set(JSON.stringify(['startedPlans', key]), { value: { chatId, content: plan }, version: 'old' });
    assert.equal(await f.handoff.isPlanStarted(chatId, plan), true);
    assert.equal(await f.handoff.claimPlanStart(chatId, plan), false);
    await f.handoff.forgetPlanStart(chatId, plan);
    assert.equal(f.entry('startedPlans', key), null);
  }
  for (const plan of ['a'.repeat(1022), '中'.repeat(340) + '😀']) {
    assert.equal(await f.handoff.claimPlanStart(chatId, plan), true);
    assert.equal(await f.handoff.isPlanStarted(chatId, plan), true);
  }
});

test('watch, claim and rollback use the same identity for multiline plans', async () => {
  const f = runtime(), chatId = 'chat-1', plan = '步骤一\n步骤二';
  const controller = new AbortController();
  const watch = f.handoff.watchPlanStarted(chatId, plan, controller.signal);
  assert.equal((await watch.next()).value, false);
  await f.handoff.claimPlanStart(chatId, plan);
  assert.equal((await watch.next()).value, true);
  await f.handoff.forgetPlanStart(chatId, plan);
  assert.equal((await watch.next()).value, false);
  assert.equal(new Set(f.watchKeys).size, 1);
  await watch.return();
  controller.abort();
});

test('failed persistence clears the claim so implementation can be retried', async () => {
  const f = runtime(), chatId = 'chat-1', plan = '步骤一\n步骤二';
  await f.track(chatId);
  f.failNextPlanWrite();
  assert.equal((await f.start(chatId, plan)).success, false);
  assert.equal(await f.handoff.isPlanStarted(chatId, plan), false);
  assert.equal(await f.modes.isPlanModeEnabledForChat(chatId), true);
  assert.equal(f.entry('plans', chatId), null);
  assert.equal(f.messages.length, 0);
  assert.equal((await f.start(chatId, plan)).success, true);
  assert.equal(f.messages.length, 1);
});

/** Allows asynchronous terminal receipt handling to settle without real model calls. */
async function settleReceipt() {
  for (let i = 0; i < 3; i++) await new Promise(resolve => setImmediate(resolve));
}

test('an explicitly blocked kickoff releases only its claim and can be manually retried', async () => {
  let release;
  const options = { send: () => new Promise(resolve => { release = resolve; }) };
  const f = runtime(options), chatId = 'chat-1', plan = 'Review the release';
  await f.track(chatId);
  assert.equal((await f.start(chatId, plan)).success, true);
  assert.equal(await f.handoff.isPlanStarted(chatId, plan), true);
  assert.equal((await f.start(chatId, plan)).alreadyStarted, true, 'pending kickoff must not be duplicated');
  release({ outcome: { type: 'blocked', message: 'Input hook blocked the kickoff' } });
  await settleReceipt();
  assert.equal(await f.handoff.isPlanStarted(chatId, plan), false);
  assert.equal(f.entry('plans', chatId).value.content, plan + '\n', 'the plan stays saved');
  assert.equal(f.messages.length, 1, 'no automatic retry');
  assert.ok(f.toasts.some(message => message.includes('Input hook blocked the kickoff')));
  delete options.send;
  assert.equal((await f.start(chatId, plan)).success, true);
  await settleReceipt();
  assert.equal(f.messages.length, 2);
  assert.equal(await f.handoff.isPlanStarted(chatId, plan), true);
});

test('two overlapping confirmations treat the losing conditional claim as already requested', async () => {
  const f = runtime(), chatId = 'chat-1', plan = 'One implementation';
  await f.track(chatId);
  const results = await Promise.all([f.start(chatId, plan), f.start(chatId, plan)]);
  assert.equal(results.filter(result => result.success).length, 2);
  assert.equal(results.filter(result => result.alreadyStarted).length, 1);
  assert.equal(f.messages.length, 1);
  assert.equal(f.toasts.filter(message => message.includes('Failed to write')).length, 0);
});

test('a late blocked receipt cannot clear a newer marker for the same durable identity', async () => {
  let release;
  const f = runtime({ send: () => new Promise(resolve => { release = resolve; }) }), chatId = 'chat-1', plan = 'Same plan';
  await f.track(chatId);
  await f.start(chatId, plan);
  const initial = [...f.records.values()].find(record => record.value?.content === plan);
  await f.handoff.forgetPlanStart(chatId, plan);
  assert.equal(await f.handoff.claimPlanStart(chatId, plan), true);
  const replacement = [...f.records.values()].find(record => record.value?.content === plan);
  assert.notEqual(replacement.version, initial.version);
  release({ outcome: { type: 'blocked' } });
  await settleReceipt();
  assert.equal(await f.handoff.isPlanStarted(chatId, plan), true);
  assert.equal([...f.records.values()].find(record => record.value?.content === plan).version, replacement.version);
  assert.equal(f.messages.length, 1);
});

for (const [name, send] of [
  ['a consumed input', async () => ({ outcome: { type: 'consumed', metadata: {} } })],
  ['non-persisted output', async () => ({ outcome: { type: 'not_persisted', status: 'completed' } })],
  ['a committed cancellation', async () => ({ outcome: { type: 'committed', status: 'cancelled', userMessageTimestamp: 1 } })],
  ['an uncertain transport failure', async () => { throw new Error('Connection lost'); }],
]) {
  test(`${name} does not release the kickoff claim or automatically retry`, async () => {
    const f = runtime({ send }), chatId = 'chat-1', plan = 'Do not repeat work';
    await f.track(chatId);
    await f.start(chatId, plan);
    await settleReceipt();
    assert.equal(await f.handoff.isPlanStarted(chatId, plan), true);
    assert.equal(f.messages.length, 1);
    assert.equal((await f.start(chatId, plan)).alreadyStarted, true);
    assert.equal(f.messages.length, 1);
  });
}

test('a failed plan write cannot clear a replacement claim received during persistence', async () => {
  const options = {};
  const f = runtime(options), chatId = 'chat-1', plan = 'Keep the newer claim';
  await f.track(chatId);
  options.beforeCommit = request => {
    if (!request.mutations.some(mutation => mutation.collection === 'plans')) return;
    const identity = [...f.records.entries()].find(([, record]) => record.value?.content === plan)[0];
    f.records.set(identity, { value: { chatId, content: plan }, version: 'peer-replacement' });
    throw new Error('Plan write failed');
  };
  assert.equal((await f.start(chatId, plan)).success, false);
  assert.equal(await f.handoff.isPlanStarted(chatId, plan), true);
  assert.equal([...f.records.values()].find(record => record.value?.content === plan).version, 'peer-replacement');
  assert.equal(f.messages.length, 0);
});

test('an unrelated storage failure on the claim is not silently treated as a duplicate', async () => {
  const options = { beforeCommit: request => {
    if (request.mutations.some(mutation => mutation.collection === 'startedPlans')) throw new Error('Disk write failed');
  } };
  const f = runtime(options), chatId = 'chat-1', plan = 'Do not hide a failure';
  await f.track(chatId);
  const result = await f.start(chatId, plan);
  assert.equal(result.success, false);
  assert.match(result.error, /Failed to write the plan:/);
  assert.notEqual(result.alreadyStarted, true);
  assert.equal(f.messages.length, 0);
  assert.equal(await f.handoff.isPlanStarted(chatId, plan), false);
});

/** Stores records on disk for the loopback route and reload test. */
function diskRecords(path) {
  const db = new DatabaseSync(path);
  db.exec('CREATE TABLE IF NOT EXISTS records(identity TEXT PRIMARY KEY, value TEXT NOT NULL, version TEXT NOT NULL)');
  return {
    get(identity) {
      const row = db.prepare('SELECT value, version FROM records WHERE identity=?').get(identity);
      return row ? { value: JSON.parse(row.value), version: row.version } : undefined;
    },
    set(identity, record) {
      db.prepare('INSERT INTO records VALUES (?, ?, ?) ON CONFLICT(identity) DO UPDATE SET value=excluded.value, version=excluded.version')
        .run(identity, JSON.stringify(record.value), record.version);
    },
    delete(identity) { db.prepare('DELETE FROM records WHERE identity=?').run(identity); },
    values() {
      return db.prepare('SELECT value, version FROM records').all().map(row => ({ value: JSON.parse(row.value), version: row.version }));
    },
    close() { db.close(); },
  };
}

test('routed blocked kickoff preserves the saved plan and a reload can explicitly retry', { timeout: 5000 }, async t => {
  const directory = mkdtempSync(join(tmpdir(), 'operit-plan-test-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const filename = join(directory, 'plans.sqlite');
  let records = diskRecords(filename);
  const chatId = 'chat-1', plan = 'Retry across reload';
  try {
    const first = runtime({ records, remote: true, send: async () => ({ outcome: { type: 'blocked' } }) });
    await first.track(chatId);
    await first.start(chatId, plan);
    await settleReceipt();
    assert.equal(await first.handoff.isPlanStarted(chatId, plan), false);
    assert.ok(first.routes.some(route => route.methodName === 'PlanModeShared.claimPlanStartVersion'));
    assert.ok(first.routes.some(route => route.methodName === 'PlanModeShared.releasePlanStartVersion' &&
      route.arguments[1] === chatId && typeof route.arguments[2] === 'string'));
    records.close();
    records = diskRecords(filename);
    const second = runtime({ records, remote: true });
    await second.track(chatId);
    assert.equal(second.entry('plans', chatId).value.content, plan + '\n');
    assert.equal(await second.handoff.isPlanStarted(chatId, plan), false);
    await second.start(chatId, plan);
    await settleReceipt();
    assert.equal(second.messages.length, 1);
    assert.equal(await second.handoff.isPlanStarted(chatId, plan), true);
  } finally {
    records.close();
  }
});
