import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { test } from 'node:test';

const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
const part = (start, end) => {
  const first = source.indexOf(start), last = source.indexOf(end, first);
  assert.ok(first >= 0 && last > first, `missing lifecycle section ${start}`);
  return source.slice(first, last);
};
const implementation = stripTypeScriptTypes(`class OperitRuntimeChannel {
  static nativeRuntimeRoots = null;
  ${part('  /// Handles one Dart runtime MethodChannel call.', '  /// Returns and consumes the oldest activation')}
  ${part('  /// Releases the native runtime bridge handle.', '  /// Returns default OpenHarmony runtime and workspace storage paths.')}
  ${part('  /// Returns default OpenHarmony runtime and workspace storage paths.', '  /// Stores OpenHarmony runtime storage roots.')}
  ${part('  /// Stores OpenHarmony runtime storage roots.', '  /// Stages runtime assets only')}
  ${part('  /// Installs OpenHarmony common-event', '  /// Maps one documented OpenHarmony common event')}
  ${part("  /// Installs OpenHarmony's default-network", '  /// Publishes the active network DNS')}
  ${part('  /// Resolves OpenHarmony network metadata', '  /// Returns the current OpenHarmony system language code')}
  ${part('  /// Validates one OpenHarmony storage root path.', '\n}')}
}`);

/// Creates a host fixture that runs the actual stripped ArkTS lifecycle methods.
function fixture({ fail = '', failRelease = '', granted = true, holdNative = false, holdCommon = false,
  holdNetwork = false, holdSnapshot = false } = {}) {
  const calls = { on: [], off: [], destroyed: [], events: [], restarts: [], bootstrapWrites: [], createCount: 0,
    unregister: 0, subscribe: 0, unsubscribe: 0, writes: 0 };
  let resolveCommon, resolveSnapshot, finishNetwork, finishNative;
  let failPoint = fail;
  let bootstrapReadResponse = JSON.stringify({ ok: true, value: null, error: null });
  let bootstrapWriteResponse = JSON.stringify({ ok: true, error: null });
  const register = name => { if (name === failPoint) throw Error(`register ${name}`); calls.on.push(name); };
  const release = name => { calls.off.push(name); if (name === failRelease) throw Error(`release ${name}`); };
  const commonEventManager = {
    Support: new Proxy({}, { get: (_, key) => key }),
    createSubscriber: () => failPoint === 'common' ? Promise.reject(Error('register common'))
      : holdCommon ? new Promise(resolve => { resolveCommon = resolve; }) : Promise.resolve({}),
    subscribe: () => { calls.subscribe++; },
    unsubscribe: (_, done) => { calls.unsubscribe++; done(null); },
  };
  const monitor = {
    callbacks: {}, on(name, callback) { this.callbacks[name] = callback; },
    register(callback) {
      finishNetwork = callback;
      if (!holdNetwork) queueMicrotask(() => callback(failPoint === 'network' ? Error('register network') : null));
    },
    unregister(callback) { calls.unregister++; callback(null); },
  };
  const connection = {
    createNetConnection: () => monitor,
    getDefaultNet: () => holdSnapshot ? new Promise(resolve => { resolveSnapshot = resolve; }) : Promise.resolve({ netId: 1 }),
    getNetCapabilities: async () => ({ networkCap: ['internet', 'unmetered'], bearerTypes: ['wifi'] }),
    getConnectionProperties: async () => ({ dnses: [], interfaceName: 'mock' }),
    NetCap: { NET_CAPABILITY_INTERNET: 'internet', NET_CAPABILITY_NOT_METERED: 'unmetered' },
    NetBearType: { BEARER_WIFI: 'wifi', BEARER_CELLULAR: 'cell', BEARER_ETHERNET: 'ethernet' },
  };
  const bluetoothManager = { on: register, off: release };
  const bluetoothAccess = { on: register, off: release };
  const permissionManager = { on: () => register('permission'), off: () => release('permission') };
  const abilityAccessCtrl = { createAtManager: () => permissionManager };
  const nativeBridge = {
    create: async (...args) => {
      calls.createCount++;
      calls.createArgs = args;
      if (failPoint === 'native') throw Error('native creation failed');
      if (holdNative) return new Promise(resolve => { finishNative = resolve; });
      return 9n;
    },
    switchRuntimeIdentity: async (handle, runtime, workspace) => {
      calls.switched = { handle, runtime, workspace };
      return JSON.stringify(failPoint === 'switch' ? { ok: false, error: 'rejected' }
        : { ok: true, identityId: runtime.split('/').at(-1) });
    },
    destroy: handle => calls.destroyed.push(handle),
    emitRuntimeEvent: (handle, event) => { calls.events.push({ handle, event: JSON.parse(event) }); return '{"ok":true}'; },
    runtimeBootstrapRead: () => bootstrapReadResponse,
    runtimeBootstrapWrite: (_root, content) => { calls.bootstrapWrites.push(content); return bootstrapWriteResponse; },
    connectCoreFfi: handle => JSON.stringify({ handle: String(handle) }),
  };
  const create = new Function('nativeBridge', 'commonEventManager', 'connection', 'bluetoothManager',
    'bluetoothAccess', 'abilityAccessCtrl', 'audio', 'i18n', 'deviceInfo', 'canIUse',
    `${implementation}; return OperitRuntimeChannel;`);
  const Runtime = create(nativeBridge, commonEventManager, connection, bluetoothManager, bluetoothAccess,
    abilityAccessCtrl, { DeviceFlag: { OUTPUT_DEVICES_FLAG: 1 } },
    { System: { getSystemLocale: () => 'zh' } }, { productModel: 'device' }, () => true);
  const instance = new Runtime();
  const resources = {};
  Object.assign(instance, {
    runtimeHandle: 0n, runtimeCreation: null, destroyed: false,
    audioSources: new Map(),
    runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace',
    persistedRuntimeRoots: { runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace' },
    waitingRuntime: null, resolveRootsWaiter: null, rejectRootsWaiter: null,
    hostEventMonitoringInstalled: false, hostEventGeneration: 0, hostNetworkRevision: 0, hostEventReleases: [],
    bluetoothMonitoringInstalled: false, bluetoothEventReleases: [],
    bluetoothStateCallback: () => {}, bluetoothDeviceFindCallback: () => {},
    bluetoothBondStateCallback: () => {}, audioDeviceChangeCallback: () => {},
    audioRoutingManager: { on: () => register('audio'), off: () => release('audio') },
    context: {
      filesDir: '/app/files', abilityInfo: { bundleName: 'app.operit', name: 'EntryAbility' }, resourceManager: resources,
      getApplicationContext: () => ({ restartApp: want => {
        calls.restarts.push(want);
        if (failPoint === 'restart') throw Error('restart unavailable');
      } }),
    },
    storagePaths: call => call.args ?? call,
    defaultStoragePaths: () => ({ runtimeRoot: '/app/files/runtime', workspaceRoot: '/app/files/workspaces' }),
    requiredStringArg: call => call.args,
    stageOhosVrootAssets: async () => {},
    bluetoothPermissions: () => ['bluetooth'], hasAllPermissions: () => granted,
    handleCommonEvent: () => {}, writeGuestResolver: () => { calls.writes++; },
  });
  return { instance, calls, monitor, resources,
    common: () => resolveCommon?.({}), network: error => finishNetwork?.(error ?? null),
    native: () => finishNative?.(9n), snapshot: id => resolveSnapshot?.({ netId: id ?? 1 }),
    failAt: value => { failPoint = value; },
    bootstrapRead: response => { bootstrapReadResponse = response; },
    bootstrapWrite: response => { bootstrapWriteResponse = response; } };
}

/// Drains the platform completion continuations in deterministic order.
async function flush() { for (let i = 0; i < 8; i++) await Promise.resolve(); }

/// Constructs one representative client bootstrap configuration and isolated roots.
function bootstrap(runtimeRoot, workspaceRoot, identity = 'identity-123-abcd') {
  const config = {
    confirmed: true, runtimeRoot, workspaceRoot, activeIdentityId: identity,
    identities: [{ id: identity, name: '', createdAt: 123 }], updatedAt: 123,
    startupThemeMode: 'system',
  };
  const suffix = `identities/${identity}`;
  return { config, roots: {
    runtimeRoot: `${runtimeRoot}${runtimeRoot.endsWith('/') ? '' : '/'}${suffix}`,
    workspaceRoot: `${workspaceRoot}${workspaceRoot.endsWith('/') ? '' : '/'}${suffix}`,
  } };
}

/// Sends one platform-channel call to the extracted production handler.
function invoke(runtime, method, args = null) {
  return new Promise((resolve, reject) => {
    runtime.onMethodCall({ method, args, argument: name => args?.[name] }, {
      success: resolve,
      error: (code, message) => reject(new Error(`${code}: ${message}`)),
      notImplemented: () => reject(new Error(`not implemented: ${method}`)),
    });
  });
}

/// Returns a fresh pre-onboarding channel with no selected or persisted roots.
function unconfigured(options) {
  const f = fixture(options);
  f.instance.runtimeRoot = '';
  f.instance.workspaceRoot = '';
  f.instance.persistedRuntimeRoots = null;
  return f;
}

test('an early connection shares a wait and creates only after persisted roots match', async () => {
  const { instance: runtime, calls, resources } = fixture();
  runtime.runtimeRoot = '';
  runtime.persistedRuntimeRoots = null;
  let completeStage;
  runtime.stageOhosVrootAssets = () => new Promise(resolve => { completeStage = resolve; });
  const creating = runtime.ensureRuntimeHandle();
  assert.equal(creating, runtime.ensureRuntimeHandle());
  runtime.setStorageRoots({ runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace' });
  await flush();
  assert.equal(calls.createArgs, undefined);
  runtime.persistedRuntimeRoots = { runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace' };
  runtime.releaseWaitingRuntime();
  await flush();
  assert.throws(() => runtime.setStorageRoots({ runtimeRoot: '/changed', workspaceRoot: '/selected/workspace' }), /roots cannot change/);
  completeStage();
  assert.equal(await creating, 9n);
  assert.deepEqual(calls.createArgs, ['/selected/runtime', '/selected/workspace', 'zh', 'device', 'app.operit', '/app/files', resources]);
  assert.throws(() => runtime.setStorageRoots({ runtimeRoot: '/changed', workspaceRoot: '/selected/workspace' }), /roots cannot change/);
  runtime.releaseHostEventMonitoring();
});

test('first-run channel waits through an unconfirmed write and resumes after matching persistence', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const selected = bootstrap('/custom/runtime', '/custom/workspace');
  const early = invoke(runtime, 'connectCoreFfi');
  const second = invoke(runtime, 'startLocalCoreService');
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify({ ...selected.config, confirmed: false }));
  await invoke(runtime, 'setLocalRuntimeStorage', selected.roots);
  await flush();
  assert.equal(calls.createCount, 0);
  assert.equal(runtime.runtimeCreation, null);
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(selected.config));
  assert.deepEqual(JSON.parse(await early), { handle: '9' });
  assert.equal(await second, null);
  assert.equal(calls.createCount, 1);
  assert.deepEqual(calls.createArgs.slice(0, 2), [selected.roots.runtimeRoot, selected.roots.workspaceRoot]);
  runtime.destroy();
});

test('failed persistence preserves the wait and allows a different confirmed choice to be retried', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const first = bootstrap('/first/runtime', '/first/workspace');
  const retry = bootstrap('/retry/runtime', '/retry/workspace');
  const early = invoke(runtime, 'connectCoreFfi');
  await invoke(runtime, 'setLocalRuntimeStorage', first.roots);
  f.bootstrapWrite(JSON.stringify({ ok: false, error: 'storage unavailable' }));
  assert.equal(JSON.parse(await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(first.config))).ok, false);
  await flush();
  assert.equal(calls.createCount, 0);
  await invoke(runtime, 'setLocalRuntimeStorage', retry.roots);
  f.bootstrapWrite(JSON.stringify({ ok: true, error: null }));
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(retry.config));
  assert.deepEqual(JSON.parse(await early), { handle: '9' });
  assert.equal(calls.createCount, 1);
  assert.deepEqual(calls.createArgs.slice(0, 2), [retry.roots.runtimeRoot, retry.roots.workspaceRoot]);
  runtime.destroy();
});

test('desktop launches use both roots of a registered sibling without changing the default', async () => {
  const f = unconfigured();
  const runtime = f.instance;
  runtime.desktopWindows = true;
  const stored = bootstrap('/custom/runtime', '/custom/workspace');
  stored.config.identities.push({id: 'identity-next', name: 'Next', createdAt: 2});
  f.bootstrapRead(JSON.stringify({ok: true, value: JSON.stringify(stored.config)}));
  await invoke(runtime, 'runtimeBootstrapRead');
  const roots = {runtimeRoot: '/custom/runtime/identities/identity-next',
    workspaceRoot: '/custom/workspace/identities/identity-next'};
  await invoke(runtime, 'setLocalRuntimeStorage', {...roots, workspaceRoot: stored.roots.workspaceRoot});
  assert.equal(runtime.storageRootsReady(), false);
  await invoke(runtime, 'setLocalRuntimeStorage', roots);
  assert.equal(runtime.storageRootsReady(), true);
  assert.equal(f.calls.bootstrapWrites.length, 0);
  runtime.destroy();
});

test('cold startup accepts a confirmed read followed by matching roots without a write', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const stored = bootstrap('/stored/runtime/', '/stored/workspace/');
  f.bootstrapRead(JSON.stringify({ ok: true, value: JSON.stringify(stored.config), error: null }));
  const early = invoke(runtime, 'connectCoreFfi');
  await invoke(runtime, 'runtimeBootstrapRead');
  await flush();
  assert.equal(calls.createCount, 0);
  await invoke(runtime, 'setLocalRuntimeStorage', stored.roots);
  assert.deepEqual(JSON.parse(await early), { handle: '9' });
  assert.equal(calls.createCount, 1);
  assert.equal(calls.bootstrapWrites.length, 0);
  runtime.destroy();
});

test('the persisted path comparison preserves Dart path.join separators and dot segments', async () => {
  const id = 'identity-123-abcd';
  const cases = [
    ['/', '////', `/identities/${id}`, `////identities/${id}`],
    ['/data//runtime///', '/data//workspace//', `/data//runtime///identities/${id}`, `/data//workspace//identities/${id}`],
    ['/data/./runtime', '/data/../workspace', `/data/./runtime/identities/${id}`, `/data/../workspace/identities/${id}`],
    [' /data/runtime ', ' /data/workspace ', `/data/runtime /identities/${id}`, `/data/workspace /identities/${id}`],
  ];
  for (const [runtimeBase, workspaceBase, runtimePath, workspacePath] of cases) {
    const f = unconfigured();
    const { instance: runtime, calls } = f;
    // Exercise real ArkTS validation, including the trim applied to paths from Dart.
    delete runtime.storagePaths;
    const config = bootstrap(runtimeBase, workspaceBase).config;
    const expected = { runtimeRoot: runtimePath, workspaceRoot: workspacePath };
    f.bootstrapRead(JSON.stringify({ ok: true, value: JSON.stringify(config), error: null }));
    try {
      await invoke(runtime, 'runtimeBootstrapRead');
      const selected = await invoke(runtime, 'localRuntimeStoragePaths', expected);
      assert.deepEqual(selected, expected);
      await invoke(runtime, 'setLocalRuntimeStorage', selected);
      assert.deepEqual(runtime.persistedRuntimeRoots, expected);
      assert.equal(runtime.storageRootsReady(), true);
      assert.deepEqual(JSON.parse(await invoke(runtime, 'connectCoreFfi')), { handle: '9' });
      assert.deepEqual(calls.createArgs.slice(0, 2), [runtimePath, workspacePath]);
    } finally {
      runtime.destroy();
    }
  }
});

test('a successful null read clears cached roots; failed read and write keep waiting', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const selected = bootstrap('/stored/runtime', '/stored/workspace');
  f.bootstrapRead(JSON.stringify({ ok: true, value: JSON.stringify(selected.config), error: null }));
  await invoke(runtime, 'runtimeBootstrapRead');
  assert.deepEqual(runtime.persistedRuntimeRoots, selected.roots);
  f.bootstrapRead(JSON.stringify({ ok: true, value: null, error: null }));
  await invoke(runtime, 'runtimeBootstrapRead');
  assert.equal(runtime.persistedRuntimeRoots, null);
  await invoke(runtime, 'setLocalRuntimeStorage', selected.roots);
  const early = invoke(runtime, 'connectCoreFfi');
  f.bootstrapRead(JSON.stringify({ ok: false, error: 'read failed' }));
  await invoke(runtime, 'runtimeBootstrapRead');
  f.bootstrapWrite(JSON.stringify({ ok: false, error: 'write failed' }));
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(selected.config));
  await flush();
  assert.equal(runtime.persistedRuntimeRoots, null);
  assert.equal(calls.createCount, 0);
  f.bootstrapRead(JSON.stringify({ ok: true, value: JSON.stringify(selected.config), error: null }));
  await invoke(runtime, 'runtimeBootstrapRead');
  assert.deepEqual(JSON.parse(await early), { handle: '9' });
  assert.equal(calls.createCount, 1);
  runtime.destroy();
});

test('read and write errors preserve the last successful persisted identity', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const stored = bootstrap('/stored/runtime', '/stored/workspace');
  const other = bootstrap('/other/runtime', '/other/workspace');
  f.bootstrapRead(JSON.stringify({ ok: true, value: JSON.stringify(stored.config), error: null }));
  await invoke(runtime, 'runtimeBootstrapRead');
  await invoke(runtime, 'setLocalRuntimeStorage', other.roots);
  const early = invoke(runtime, 'connectCoreFfi');
  f.bootstrapWrite(JSON.stringify({ ok: false, error: 'write failed' }));
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(other.config));
  f.bootstrapRead(JSON.stringify({ ok: false, error: 'read failed' }));
  await invoke(runtime, 'runtimeBootstrapRead');
  await flush();
  assert.deepEqual(runtime.persistedRuntimeRoots, stored.roots);
  assert.equal(calls.createCount, 0);
  await invoke(runtime, 'setLocalRuntimeStorage', stored.roots);
  assert.deepEqual(JSON.parse(await early), { handle: '9' });
  assert.equal(calls.createCount, 1);
  runtime.destroy();
});

test('mismatched or invalid persisted identities cannot start a waiting runtime', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const selected = bootstrap('/valid/runtime', '/valid/workspace');
  const early = invoke(runtime, 'connectCoreFfi');
  await invoke(runtime, 'setLocalRuntimeStorage', selected.roots);
  for (const invalid of [
    { ...selected.config, confirmed: false },
    { ...selected.config, activeIdentityId: 'identity-other' },
    { ...selected.config, activeIdentityId: '../escape' },
    { ...selected.config, identities: [selected.config.identities[0], selected.config.identities[0]] },
    { ...selected.config, identities: [{ ...selected.config.identities[0], createdAt: 0 }] },
    { ...selected.config, identities: [] },
    { ...selected.config, identities: null },
    { ...selected.config, identities: [null] },
    { ...selected.config, identities: [{}] },
    { ...selected.config, runtimeRoot: '/different/runtime' },
    { ...selected.config, startupThemeMode: '' },
    { ...selected.config, startupThemeMode: 1 },
    { ...selected.config, startupThemeMode: 'invalid' },
  ]) {
    await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(invalid));
    await flush();
    assert.equal(calls.createCount, 0);
  }
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(selected.config));
  assert.deepEqual(JSON.parse(await early), { handle: '9' });
  assert.equal(calls.createCount, 1);
  runtime.destroy();
});

test('a missing or null startup theme accepts a valid persisted configuration', async () => {
  for (const theme of [undefined, null]) {
    const f = unconfigured();
    const { instance: runtime, calls } = f;
    const selected = bootstrap('/stored/runtime', '/stored/workspace');
    const config = { ...selected.config, startupThemeMode: theme };
    await invoke(runtime, 'setLocalRuntimeStorage', selected.roots);
    const early = invoke(runtime, 'connectCoreFfi');
    await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(config));
    assert.deepEqual(JSON.parse(await early), { handle: '9' });
    assert.equal(calls.createCount, 1);
    runtime.destroy();
  }
});

test('a wakeup rechecks roots before creation when another selection arrives in the same turn', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const first = bootstrap('/first/runtime', '/first/workspace');
  const next = bootstrap('/next/runtime', '/next/workspace');
  const early = invoke(runtime, 'connectCoreFfi');
  await invoke(runtime, 'setLocalRuntimeStorage', first.roots);
  const firstWrite = invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(first.config));
  const change = invoke(runtime, 'setLocalRuntimeStorage', next.roots);
  await firstWrite;
  await change;
  await flush();
  assert.equal(calls.createCount, 0);
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(next.config));
  assert.deepEqual(JSON.parse(await early), { handle: '9' });
  assert.deepEqual(calls.createArgs.slice(0, 2), [next.roots.runtimeRoot, next.roots.workspaceRoot]);
  runtime.destroy();
});

test('destroy between wakeup and its microtask rejects every concurrent waiter', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const selected = bootstrap('/stored/runtime', '/stored/workspace');
  await invoke(runtime, 'setLocalRuntimeStorage', selected.roots);
  const first = invoke(runtime, 'connectCoreFfi');
  const second = invoke(runtime, 'connectCoreFfi');
  const rejected = [assert.rejects(first, /destroyed/), assert.rejects(second, /destroyed/)];
  const waiting = runtime.waitingRuntime;
  assert.ok(waiting);
  const write = invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(selected.config));
  const third = invoke(runtime, 'connectCoreFfi');
  rejected.push(assert.rejects(third, /destroyed/));
  assert.equal(runtime.waitingRuntime, waiting);
  runtime.destroy();
  await write;
  await Promise.all(rejected);
  assert.equal(calls.createCount, 0);
  await assert.rejects(runtime.ensureRuntimeHandle(), /destroyed/);
});

test('destroy rejects pending roots waiters without creating a runtime', async () => {
  const { instance: runtime, calls } = unconfigured();
  const early = invoke(runtime, 'connectCoreFfi');
  const error = assert.rejects(early, /destroyed/);
  await flush();
  runtime.destroy();
  await error;
  assert.equal(calls.createCount, 0);
});

test('explicit identity switching retains the live handle and only publishes admitted roots', async () => {
  const { instance, calls, failAt } = fixture();
  const { roots } = bootstrap('/selected/runtime', '/selected/workspace', 'identity-second');
  await invoke(instance, 'connectCoreFfi');
  failAt('switch');
  assert.equal(JSON.parse(await invoke(instance, 'switchRuntimeIdentity', roots)).ok, false);
  assert.equal(instance.runtimeRoot, '/selected/runtime');
  failAt('');
  assert.equal(JSON.parse(await invoke(instance, 'switchRuntimeIdentity', roots)).identityId, 'identity-second');
  assert.deepEqual(calls.switched, { handle: 9n, runtime: roots.runtimeRoot, workspace: roots.workspaceRoot });
  assert.equal(instance.runtimeRoot, roots.runtimeRoot);
  assert.equal(instance.workspaceRoot, roots.workspaceRoot);
  assert.equal(instance.runtimeHandle, 9n);
  assert.equal(calls.createCount, 1);
  assert.deepEqual(calls.destroyed, []);
  assert.deepEqual(calls.restarts, []);
});

test('a persisted identity change does not replace an existing runtime in the same process', async () => {
  const f = unconfigured();
  const { instance: runtime, calls } = f;
  const first = bootstrap('/base/runtime', '/base/workspace', 'identity-123-a');
  const other = bootstrap('/base/runtime', '/base/workspace', 'identity-123-b');
  await invoke(runtime, 'setLocalRuntimeStorage', first.roots);
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(first.config));
  assert.deepEqual(JSON.parse(await invoke(runtime, 'connectCoreFfi')), { handle: '9' });
  await invoke(runtime, 'runtimeBootstrapWrite', JSON.stringify(other.config));
  assert.deepEqual(JSON.parse(await invoke(runtime, 'connectCoreFfi')), { handle: '9' });
  await assert.rejects(invoke(runtime, 'setLocalRuntimeStorage', other.roots), /restart|roots cannot change/i);
  assert.equal(calls.createCount, 1);
  runtime.destroy();
});

test('synchronous listener failures unwind before native creation and permit different roots', async () => {
  for (const fail of ['stateChange', 'permission', 'bluetoothDeviceFind', 'bondStateChange', 'audio']) {
    const f = fixture({ fail });
    await assert.rejects(f.instance.ensureRuntimeHandle(), /register/);
    assert.deepEqual([...f.calls.off].sort(), [...f.calls.on].sort(), fail);
    assert.equal(f.calls.createArgs, undefined, fail);
    assert.deepEqual(f.calls.destroyed, [], fail);
    assert.equal(f.instance.runtimeCreation, null, fail);
    f.instance.setStorageRoots({ runtimeRoot: '/different', workspaceRoot: '/workspace' });
  }
});

test('one release failure does not prevent remaining listener cleanup', async () => {
  const f = fixture({ fail: 'audio', failRelease: 'bluetoothDeviceFind' });
  await assert.rejects(f.instance.ensureRuntimeHandle(), /register audio/);
  assert.deepEqual([...f.calls.off].sort(), [...f.calls.on].sort());
  assert.equal(f.calls.createArgs, undefined);
  assert.deepEqual(f.calls.destroyed, []);
});

test('asynchronous registration failures retire delayed peers before creating native Core', async () => {
  const common = fixture({ fail: 'common', holdNetwork: true });
  await assert.rejects(common.instance.ensureRuntimeHandle(), /register common/);
  assert.equal(common.calls.createArgs, undefined);
  assert.equal(common.calls.unregister, 1);
  common.network(); await flush();
  assert.equal(common.calls.unregister, 2);
  const network = fixture({ fail: 'network', holdCommon: true });
  await assert.rejects(network.instance.ensureRuntimeHandle(), /register network/);
  assert.equal(network.calls.createArgs, undefined);
  network.common(); await flush();
  assert.equal(network.calls.subscribe, 0);
});

test('a failed native attempt keeps its roots across retries and new channels', async () => {
  const f = fixture({ fail: 'native' });
  await assert.rejects(f.instance.ensureRuntimeHandle(), /native creation failed/);
  assert.equal(f.instance.runtimeCreation, null);
  assert.throws(() => f.instance.setStorageRoots({ runtimeRoot: '/different', workspaceRoot: '/workspace' }), /restart/);
  const second = Object.create(Object.getPrototypeOf(f.instance));
  Object.assign(second, {
    runtimeCreation: null, runtimeRoot: '', workspaceRoot: '', persistedRuntimeRoots: null,
    waitingRuntime: null, resolveRootsWaiter: null, rejectRootsWaiter: null, destroyed: false,
    storagePaths: value => value,
  });
  assert.throws(() => second.setStorageRoots({ runtimeRoot: '/different', workspaceRoot: '/workspace' }), /restart/);
  second.setStorageRoots({ runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace' });
  f.failAt('');
  assert.equal(await f.instance.ensureRuntimeHandle(), 9n);
  f.instance.destroy();
});

test('restart requests a new process and leaves the active runtime intact if rejected', async () => {
  const f = fixture({ fail: 'restart' });
  assert.equal(await f.instance.ensureRuntimeHandle(), 9n);
  await assert.rejects(f.instance.restartApplication(), /restart unavailable/);
  assert.deepEqual(f.calls.restarts, [{ bundleName: 'app.operit', abilityName: 'EntryAbility' }]);
  assert.equal(f.instance.destroyed, false);
  assert.equal(await f.instance.ensureRuntimeHandle(), 9n);
  assert.deepEqual(f.calls.destroyed, []);
  f.failAt('');
  await f.instance.restartApplication();
  assert.equal(f.calls.restarts.length, 2);
  assert.deepEqual(f.calls.destroyed, []);
  f.instance.destroy();
});

test('destruction during native creation releases listeners and the late handle', async () => {
  const f = fixture({ holdNative: true });
  const creating = f.instance.ensureRuntimeHandle();
  await flush();
  assert.ok(f.calls.createArgs);
  f.instance.destroy();
  f.native();
  await assert.rejects(creating, /destroyed during creation/);
  assert.deepEqual(f.calls.destroyed, [9n]);
  assert.equal(f.calls.unsubscribe, 1);
  assert.equal(f.calls.unregister, 1);
});

test('destruction cancels a pending network registration and retires late completion', async () => {
  const f = fixture({ holdNetwork: true });
  const creating = f.instance.ensureRuntimeHandle();
  await flush();
  assert.equal(f.calls.createArgs, undefined);
  f.instance.destroy();
  await assert.rejects(creating, /cancelled/);
  assert.equal(f.calls.unregister, 1);
  f.network(); await flush();
  assert.equal(f.calls.unregister, 2);
  assert.equal(f.calls.createArgs, undefined);
});

test('destruction releases active listeners even if registration never completes', async () => {
  const f = fixture({ holdCommon: true, holdNetwork: true });
  const creating = f.instance.ensureRuntimeHandle();
  await flush();
  f.instance.destroy();
  await assert.rejects(creating, /cancelled/);
  assert.deepEqual([...f.calls.off].sort(), [...f.calls.on].sort());
  assert.equal(f.calls.unregister, 1);
  assert.equal(f.calls.subscribe, 0);
  assert.equal(f.calls.createArgs, undefined);
});

test('network state is refreshed after native creation and stale snapshots are ignored', async () => {
  const f = fixture({ holdNative: true, holdSnapshot: true });
  const creating = f.instance.ensureRuntimeHandle();
  await flush();
  f.monitor.callbacks.netCapabilitiesChange({ netHandle: { netId: 1 }, netCap: {
    networkCap: ['internet'], bearerTypes: ['wifi'] } });
  await flush();
  assert.equal(f.calls.events.length, 0);
  f.native();
  await creating;
  f.snapshot(); await flush();
  assert.equal(f.calls.events.at(-1).event.payload.connected, true);
  assert.equal(f.calls.events.at(-1).event.payload.metered, false);
  f.instance.destroy();

  const stale = fixture({ holdSnapshot: true });
  await stale.instance.ensureRuntimeHandle();
  stale.monitor.callbacks.netLost();
  stale.snapshot(); await flush();
  assert.deepEqual(stale.calls.events.map(value => value.event.payload.connected), [false]);
  stale.instance.destroy();
});

test('permission-free startup and late network callbacks cannot retain monitors or write DNS', async () => {
  const f = fixture({ granted: false, holdSnapshot: true });
  await f.instance.ensureRuntimeHandle();
  assert.ok(!f.calls.on.includes('bluetoothDeviceFind'));
  f.instance.destroy();
  assert.equal(f.calls.unsubscribe, 1);
  assert.equal(f.calls.unregister, 1);
  f.monitor.callbacks.netConnectionPropertiesChange({ connectionProperties: { dnses: [] } });
  f.monitor.callbacks.netCapabilitiesChange({ netHandle: {}, netCap: {} });
  f.snapshot(); await flush();
  assert.equal(f.calls.writes, 0);
});

test('native runtime and rescue use the same application-owned secret directory', () => {
  const read = path => readFileSync(new URL(path, import.meta.url), 'utf8');
  const cpp = read('../../apps/flutter/app/ohos/entry/src/main/cpp/operit_runtime_ohos.cpp');
  const exports = read('../../apps/flutter/native/operit-flutter-bridge/src/BridgeExports.rs');
  const host = read('../../apps/flutter/native/operit-flutter-bridge/src/platform_runtime/ohos.rs');
  const rescue = read('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/DataRescueAbility.ets');
  assert.match(cpp, /CallbackArgs\(env, info, 7\)/);
  assert.match(cpp, /OH_ResourceManager_InitNativeResourceManager\(env, args\[6\]\)/);
  assert.match(cpp, /work->files_dir\s*=\s*ReadString\(env, args\[5\]\)/);
  assert.match(cpp, /work->bundle_name,\s*work->files_dir,\s*work->resources\.release\(\)/);
  assert.match(exports, /bundle_name:\s*\*const c_char,\s*files_dir:\s*\*const c_char,\s*resource_manager:/);
  assert.match(host, /NativeDataRescue::acquire_runtime_lease\(&filesDir\.join\("runtime"\)\)/);
  assert.match(host, /OhosSecretStore::for_runtime\(filesDir\.clone\(\)\)/);
  assert.match(host, /OhosSecretStore::from_default_runtime\(default_runtime\)/);
  assert.match(rescue, /dataRescue\(`\$\{this\.context\.filesDir\}\/runtime`,\s*encoded\)/);
});
