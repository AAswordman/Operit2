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
  ${part('  /// Releases the native runtime bridge handle.', '  /// Returns default OpenHarmony runtime storage paths.')}
  ${part('  /// Stores OpenHarmony runtime storage roots.', '  /// Stages runtime assets only')}
  ${part('  /// Installs OpenHarmony common-event', '  /// Maps one documented OpenHarmony common event')}
  ${part("  /// Installs OpenHarmony's default-network", '  /// Publishes the active network DNS')}
  ${part('  /// Resolves OpenHarmony network metadata', '  /// Returns the current OpenHarmony system language code')}
}`);

/// Creates a host fixture that runs the actual stripped ArkTS lifecycle methods.
function fixture({ fail = '', failRelease = '', granted = true, holdNative = false, holdCommon = false,
  holdNetwork = false, holdSnapshot = false } = {}) {
  const calls = { on: [], off: [], destroyed: [], events: [], unregister: 0, subscribe: 0, unsubscribe: 0, writes: 0 };
  let resolveCommon, resolveSnapshot, finishNetwork, finishNative;
  let failPoint = fail;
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
      calls.createArgs = args;
      if (failPoint === 'native') throw Error('native creation failed');
      if (holdNative) return new Promise(resolve => { finishNative = resolve; });
      return 9n;
    },
    destroy: handle => calls.destroyed.push(handle),
    emitRuntimeEvent: (handle, event) => { calls.events.push({ handle, event: JSON.parse(event) }); return '{"ok":true}'; },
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
    runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace',
    hostEventMonitoringInstalled: false, hostEventGeneration: 0, hostNetworkRevision: 0, hostEventReleases: [],
    bluetoothMonitoringInstalled: false, bluetoothEventReleases: [],
    bluetoothStateCallback: () => {}, bluetoothDeviceFindCallback: () => {},
    bluetoothBondStateCallback: () => {}, audioDeviceChangeCallback: () => {},
    audioRoutingManager: { on: () => register('audio'), off: () => release('audio') },
    context: { filesDir: '/app/files', abilityInfo: { bundleName: 'app.operit' }, resourceManager: resources },
    storagePaths: call => call, stageOhosVrootAssets: async () => {},
    bluetoothPermissions: () => ['bluetooth'], hasAllPermissions: () => granted,
    handleCommonEvent: () => {}, writeGuestResolver: () => { calls.writes++; },
  });
  return { instance, calls, monitor, resources,
    common: () => resolveCommon?.({}), network: error => finishNetwork?.(error ?? null),
    native: () => finishNative?.(9n), snapshot: id => resolveSnapshot?.({ netId: id ?? 1 }),
    failAt: value => { failPoint = value; } };
}

/// Drains the platform completion continuations in deterministic order.
async function flush() { for (let i = 0; i < 8; i++) await Promise.resolve(); }

test('an early creation failure permits confirmed roots and a shared retry', async () => {
  const { instance: runtime, calls, resources } = fixture();
  runtime.runtimeRoot = '';
  await assert.rejects(runtime.ensureRuntimeHandle(), /roots must be set/);
  runtime.setStorageRoots({ runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace' });
  let completeStage;
  runtime.stageOhosVrootAssets = () => new Promise(resolve => { completeStage = resolve; });
  const creating = runtime.ensureRuntimeHandle();
  assert.equal(creating, runtime.ensureRuntimeHandle());
  assert.throws(() => runtime.setStorageRoots({ runtimeRoot: '/changed', workspaceRoot: '/selected/workspace' }), /roots cannot change/);
  completeStage();
  assert.equal(await creating, 9n);
  assert.deepEqual(calls.createArgs, ['/selected/runtime', '/selected/workspace', 'zh', 'device', 'app.operit', resources]);
  assert.throws(() => runtime.setStorageRoots({ runtimeRoot: '/changed', workspaceRoot: '/selected/workspace' }), /roots cannot change/);
  runtime.releaseHostEventMonitoring();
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
  Object.assign(second, { runtimeCreation: null, runtimeRoot: '', workspaceRoot: '', storagePaths: value => value });
  assert.throws(() => second.setStorageRoots({ runtimeRoot: '/different', workspaceRoot: '/workspace' }), /restart/);
  second.setStorageRoots({ runtimeRoot: '/selected/runtime', workspaceRoot: '/selected/workspace' });
  f.failAt('');
  assert.equal(await f.instance.ensureRuntimeHandle(), 9n);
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
