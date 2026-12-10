import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

/** Runs the production location adapter with recorded native requests. */
function locationFixture() {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
  const first = source.indexOf('  private async systemGetDeviceLocation(');
  const last = source.indexOf('  /// Reads OpenHarmony device information.', first);
  assert.ok(first >= 0 && last > first);
  const requests = [];
  const geoLocationManager = {
    LocationRequestPriority: { ACCURACY: 'accurate', LOW_POWER: 'low-power' },
    LocationRequestScenario: { NAVIGATION: 'navigation', DAILY_LIFE_SERVICE: 'daily' },
    async getCurrentLocation(request) {
      requests.push(request);
      return { latitude: 1, longitude: 2, accuracy: 3, timeStamp: 123 };
    },
    async getAddressesFromLocation(request) {
      requests.push(request);
      return [{ countryName: 'CN', administrativeArea: 'Province', locality: 'City', roadName: 'Street' }];
    },
  };
  const context = vm.createContext({ geoLocationManager });
  vm.runInContext(stripTypeScriptTypes(`class Runtime { ${source.slice(first, last)} }\nthis.Runtime = Runtime;`), context);
  const runtime = new context.Runtime();
  runtime.objectNumber = (value, key) => value[key];
  runtime.objectBool = (value, key) => value[key];
  return { runtime, requests };
}

test('converts the default 10-second location timeout into 10000 milliseconds', async () => {
  const { runtime, requests } = locationFixture();
  const result = await runtime.systemGetDeviceLocation({ timeout: 10, highAccuracy: true, includeAddress: true });
  assert.equal(requests[0].timeoutMs, 10000);
  assert.equal(requests[0].priority, 'accurate');
  assert.equal(requests[0].scenario, 'navigation');
  assert.equal(requests[1].maxItems, 1);
  assert.equal(result.city, 'City');
  assert.equal(result.timestamp, 123);
});

test('honors low-accuracy requests and does not geocode unless requested', async () => {
  const { runtime, requests } = locationFixture();
  const result = await runtime.systemGetDeviceLocation({ timeout: 1, highAccuracy: false, includeAddress: false });
  assert.equal(requests[0].timeoutMs, 1000);
  assert.equal(requests[0].priority, 'low-power');
  assert.equal(requests.length, 1);
  assert.equal(result.address, '');
});

test('rejects non-positive timeout before calling the system location API', async () => {
  const { runtime, requests } = locationFixture();
  await assert.rejects(runtime.systemGetDeviceLocation({ timeout: 0, highAccuracy: false, includeAddress: false }), /greater than zero/);
  assert.equal(requests.length, 0);
});
