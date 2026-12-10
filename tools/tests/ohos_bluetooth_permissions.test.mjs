import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

/** Executes the owner's actual permission and event-monitoring methods against native mocks. */
function fixture({ supported = true } = {}) {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
  const first = source.indexOf('  private async installHostEventMonitoring()');
  const last = source.indexOf('  /// Subscribes to documented OpenHarmony system common events.', first);
  const callbackStart = source.indexOf('  private readonly bluetoothStateCallback');
  const callbackEnd = source.indexOf('  private readonly audioDeviceChangeCallback', callbackStart);
  const commandStart = source.indexOf('  private async ownerBluetooth(');
  const commandEnd = source.indexOf('  /// Reads the current OpenHarmony Bluetooth state.', commandStart);
  const onboardingStart = source.indexOf('  private async hostOnboardingRequestPermission(');
  const onboardingEnd = source.indexOf('  /// Validates that the onboarding call targets', onboardingStart);
  const snapshotStart = source.indexOf('  private hostOnboardingPermissionSnapshot(');
  const snapshotEnd = source.indexOf('  /// Requests the OpenHarmony permissions attached', snapshotStart);
  assert.ok(first >= 0 && last > first && callbackEnd > callbackStart && commandEnd > commandStart && onboardingEnd > onboardingStart && snapshotEnd > snapshotStart);
  let granted = false;
  let permissionCallback;
  let failOn = null;
  let rejectRevokedOff = false;
  let requestGranted = false;
  const calls = [];
  const listeners = new Map();
  const bluetoothManager = {
    BondState: { BOND_STATE_BONDED: 1 },
    getRemoteDeviceName: address => `device-${address}`,
    on(name, callback) {
      calls.push(`on:${name}`);
      if (!granted) throw Error('201 permission denied');
      if (name === failOn) throw Error(`failed:${name}`);
      if (listeners.has(name)) throw Error(`duplicate:${name}`);
      listeners.set(name, callback);
    },
    off(name, callback) {
      calls.push(`off:${name}`);
      if (!granted && rejectRevokedOff) throw Error('201 permission denied');
      if (listeners.get(name) !== callback) throw Error(`unknown:${name}`);
      listeners.delete(name);
    },
  };
  const atManager = {
    async requestPermissionsFromUser() { calls.push('request'); granted = requestGranted; },
    on(type, permissions, callback) {
      calls.push(`on:${type}`);
      assert.deepEqual(Array.from(permissions), ['ohos.permission.ACCESS_BLUETOOTH']);
      permissionCallback = callback;
    },
    off(type) { calls.push(`off:${type}`); permissionCallback = null; },
  };
  const globals = {
    bluetoothManager,
    canIUse: () => supported,
    bluetoothAccess: {
      BluetoothState: { STATE_ON: 1, STATE_BLE_ON: 2 },
      on: (name, callback) => { calls.push(`access:on:${name}`); listeners.set(`access:${name}`, callback); },
      off: name => { calls.push(`access:off:${name}`); listeners.delete(`access:${name}`); },
    },
    abilityAccessCtrl: { createAtManager: () => atManager },
    audio: { DeviceFlag: { OUTPUT_DEVICES_FLAG: 1 } },
    console: { error: message => calls.push(`error:${message}`) },
  };
  const context = vm.createContext(globals);
  vm.runInContext(stripTypeScriptTypes(`class Runtime { ${source.slice(callbackStart, callbackEnd)} ${source.slice(first, last)} ${source.slice(commandStart, commandEnd)} ${source.slice(onboardingStart, onboardingEnd)} ${source.slice(snapshotStart, snapshotEnd)} }\nthis.Runtime = Runtime;`), context);
  const runtime = new context.Runtime();
  const events = [];
  Object.assign(runtime, {
    hostEventMonitoringInstalled: false, bluetoothMonitoringInstalled: false,
    bluetoothEventReleases: [], hostEventReleases: [], hostEventGeneration: 0,
    context: {}, mapString: (call, key) => call[key], emitHostEvent: (topic, value) => events.push({ topic, value }),
    requireOhosOnboardingHost: () => {}, onboardingRequirementPermissions: () => ['ohos.permission.ACCESS_BLUETOOTH'],
    onboardingRequirement: (id, granted) => ({ id, status: granted ? 'Satisfied' : 'Missing' }),
    locationPermissions: () => ['ohos.permission.LOCATION'],
    audioDeviceChangeCallback: () => {},
    audioRoutingManager: { on: () => calls.push('audio:on'), off: () => calls.push('audio:off') },
    installCommonEventSubscriber: async () => {}, installNetworkMonitoring: async () => {},
    bluetoothPermissions: () => ['ohos.permission.ACCESS_BLUETOOTH'],
    hasAllPermissions: () => granted,
  });
  return {
    runtime, calls, listeners, events,
    grant(value) { granted = value; permissionCallback?.(); },
    permissionCallback() { return permissionCallback; },
    failRegistration(name) { failOn = name; },
    denyOffAfterRevoke() { rejectRevokedOff = true; },
    allowRequest(value) { requestGranted = value; },
  };
}

test('devices without Bluetooth start without registering unavailable native APIs', async () => {
  const { runtime, calls, listeners } = fixture({ supported: false });
  await runtime.installHostEventMonitoring();
  assert.deepEqual(calls, ['audio:on']);
  assert.equal(listeners.size, 0);
  assert.equal(runtime.hostOnboardingPermissionSnapshot({})['ohos.bluetooth'].status, 'Unavailable');
  await assert.rejects(runtime.ownerBluetooth({ command: 'request_permission', paramsJson: '{}' }), /unavailable/);
  runtime.releaseHostEventMonitoring();
});

test('first-run startup requires no Bluetooth permission and subscribes after grant', async () => {
  const { runtime, calls, listeners, grant } = fixture();
  await runtime.installHostEventMonitoring();
  assert.deepEqual([...listeners.keys()], ['access:stateChange']);
  assert.deepEqual(calls, ['access:on:stateChange', 'on:selfPermissionStateChange', 'audio:on']);
  grant(true);
  assert.deepEqual([...listeners.keys()], ['access:stateChange', 'bluetoothDeviceFind', 'bondStateChange']);
  runtime.syncBluetoothMonitoring();
  assert.equal(calls.filter(call => call === 'on:bluetoothDeviceFind').length, 1);
  runtime.releaseHostEventMonitoring();
  assert.equal(listeners.size, 0);
  assert.ok(calls.includes('off:selfPermissionStateChange'));
});

test('revocation unregisters listeners and settings grant reinstalls them once', async () => {
  const { runtime, listeners, grant } = fixture();
  grant(true);
  await runtime.installHostEventMonitoring();
  assert.equal(listeners.size, 3);
  grant(false);
  assert.deepEqual([...listeners.keys()], ['access:stateChange']);
  assert.equal(runtime.bluetoothMonitoringInstalled, false);
  grant(true);
  assert.equal(listeners.size, 3);
  runtime.releaseHostEventMonitoring();
});

test('permission callbacks queued before teardown cannot install listeners afterward', async () => {
  const { runtime, calls, listeners, grant, permissionCallback } = fixture();
  await runtime.installHostEventMonitoring();
  const queued = permissionCallback();
  runtime.releaseHostEventMonitoring();
  grant(true);
  queued();
  assert.equal(listeners.size, 0);
  assert.equal(calls.some(call => call === 'on:bluetoothDeviceFind'), false);
});

test('teardown while network registration is pending cancels Bluetooth monitoring', async () => {
  const { runtime, calls, listeners, grant, permissionCallback } = fixture();
  let finishNetwork;
  runtime.installNetworkMonitoring = () => new Promise(resolve => { finishNetwork = resolve; });
  const installing = runtime.installHostEventMonitoring();
  const queued = permissionCallback();
  runtime.releaseHostEventMonitoring();
  grant(true);
  queued();
  finishNetwork();
  await assert.rejects(installing, /registration was cancelled/);
  assert.equal(listeners.size, 0);
  assert.equal(calls.some(call => call === 'on:bluetoothDeviceFind'), false);
});

test('revoked off failures are retained, suppressed, and cleaned on regrant', async () => {
  const { runtime, calls, listeners, events, grant, denyOffAfterRevoke } = fixture();
  grant(true);
  await runtime.installHostEventMonitoring();
  denyOffAfterRevoke();
  grant(false);
  listeners.get('access:stateChange')(1);
  listeners.get('bluetoothDeviceFind')(['a']);
  listeners.get('bondStateChange')({ deviceId: 'a', state: 1 });
  assert.deepEqual(events.map(event => event.topic), ['bluetooth.adapter.powered_changed']);
  assert.equal(runtime.bluetoothMonitoringInstalled, false);
  assert.equal(runtime.bluetoothEventReleases.length, 2);
  assert.equal(listeners.size, 3);
  grant(true);
  assert.equal(runtime.bluetoothMonitoringInstalled, true);
  assert.equal(runtime.bluetoothEventReleases.length, 2);
  assert.equal(listeners.size, 3);
  assert.equal(calls.filter(call => call.startsWith('error:')).length, 2);
  runtime.releaseHostEventMonitoring();
});

test('Bluetooth tool reports denial and registers producers only after a real grant', async () => {
  const { runtime, calls, listeners, allowRequest } = fixture();
  await runtime.installHostEventMonitoring();
  const request = { command: 'request_permission', paramsJson: '{}' };
  await assert.rejects(runtime.ownerBluetooth(request), /not authorized/);
  assert.equal(listeners.size, 1);
  allowRequest(true);
  const response = await runtime.ownerBluetooth(request);
  assert.equal(JSON.parse(response.resultJson), 'ohos_bluetooth_permission_granted');
  assert.equal(listeners.size, 3);
  assert.equal(calls.filter(call => call === 'request').length, 2);
  runtime.releaseHostEventMonitoring();
});

test('onboarding denial reports missing permission and a later grant installs listeners', async () => {
  const { runtime, calls, listeners, allowRequest } = fixture();
  await runtime.installHostEventMonitoring();
  await runtime.hostOnboardingRequestPermission({ requirementId: 'ohos.bluetooth' });
  assert.deepEqual([...listeners.keys()], ['access:stateChange']);
  assert.equal(runtime.hostOnboardingPermissionSnapshot({})['ohos.bluetooth'].status, 'Missing');
  allowRequest(true);
  await runtime.hostOnboardingRequestPermission({ requirementId: 'ohos.bluetooth' });
  assert.equal(listeners.size, 3);
  assert.equal(runtime.hostOnboardingPermissionSnapshot({})['ohos.bluetooth'].status, 'Satisfied');
  assert.equal(calls.filter(call => call === 'request').length, 2);
  runtime.releaseHostEventMonitoring();
});

test('partial listener registration is rolled back and can be retried', () => {
  const { runtime, listeners, grant, failRegistration } = fixture();
  runtime.hostEventMonitoringInstalled = true;
  grant(true);
  failRegistration('bondStateChange');
  assert.throws(() => runtime.installBluetoothMonitoring(), /failed:bondStateChange/);
  assert.equal(listeners.size, 0);
  assert.equal(runtime.bluetoothMonitoringInstalled, false);
  failRegistration(null);
  runtime.installBluetoothMonitoring();
  assert.equal(listeners.size, 2);
  runtime.releaseBluetoothMonitoring();
});
