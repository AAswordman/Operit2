import assert from 'node:assert/strict';
import test from 'node:test';
import { loadModule } from '../../plugins/packages/buildin/character_cards/tests/runtime.mjs';

/** Drive both real prompt hooks with manually completed host operations. */
function fixture() {
  const requests = [];
  const weather = [];
  const settings = { masterEnabled: true, injectTime: false, injectLocation: true };
  let now = Date.now();
  class Clock extends Date {
    /** Advance cache age independently of the system clock. */
    static now() { return now; }
  }
  const plugin = loadModule('../../external/message_insert/src/main.ts', {
    Date: Clock,
    RuntimeContext: { register() {} },
    PluginConfig: { use: async (_, defaults) => ({ ...defaults, ...settings }) },
    getLang: () => 'en-US',
    Tools: {
      System: { getLocation(precise) { const request = Promise.withResolvers(); requests.push({ precise, ...request }); return request.promise; } },
      Net: { http() { const request = Promise.withResolvers(); weather.push(request); return request.promise; } },
    },
    console: { info() {}, error() {} },
  });
  /** Submit one message through the currently selected persistence mode. */
  function send() {
    const transient = settings.persistInjectedContent === false;
    const hook = transient ? plugin.onPromptFinalize : plugin.onPromptInput;
    return hook({ eventPayload: { stage: transient ? 'before_send_to_model' : 'before_process', rawInput: 'hello' } });
  }
  return { requests, weather, settings, send, advance(ms) { now += ms; } };
}

const fix = { latitude: 31, longitude: 121, city: 'TestCity' };
const settle = () => new Promise(resolve => setImmediate(resolve));

test('pending location never delays either hook and only fresh results are reused', async () => {
  const { send, requests, settings, advance } = fixture();
  assert.deepEqual(await Promise.all([send(), send()]), [null, null]);
  assert.equal(requests.length, 1);
  advance(8000);
  requests[0].resolve(fix);
  await settle();
  assert.match(await send(), /TestCity/);
  settings.persistInjectedContent = false;
  assert.match(await send(), /TestCity/);
  assert.equal(requests.length, 1);
  advance(60000);
  assert.equal(await send(), null);
  assert.equal(requests.length, 2);
});

test('late fixes cannot replace a new accuracy mode or restore disabled data', async () => {
  const { send, requests, settings } = fixture();
  settings.usePreciseLocation = true;
  await send();
  settings.usePreciseLocation = false;
  await send();
  assert.deepEqual(requests.map(r => r.precise), [true, false]);
  requests[1].resolve(fix);
  requests[0].resolve({ ...fix, city: 'OldCity' });
  await settle();
  assert.match(await send(), /TestCity/);
  settings.injectLocation = false;
  assert.equal(await send(), null);
  settings.injectLocation = true;
  assert.equal(await send(), null);
  requests[2].reject(new Error('location timed out'));
  await settle();
  assert.equal(await send(), null);
  assert.equal(requests.length, 4);
});

test('weather and live time can be attached while location is still pending', async () => {
  const { send, settings, weather, requests, advance } = fixture();
  settings.injectWeather = settings.injectTime = true;
  assert.match(await send(), /hello .*attachment/);
  const label = [{ value: 'Sunny' }];
  weather[0].resolve({ statusCode: 200, content: JSON.stringify({
    current_condition: [{ weatherDesc: label, lang_zh: label, temp_C: '20', FeelsLikeC: '21', humidity: '50', windspeedKmph: '2' }],
    nearest_area: [{ areaName: label, region: label, country: label }],
  }) });
  await settle();
  assert.match(await send(), /Sunny/);
  assert.equal(requests.length, 1);
  advance(600000);
  assert.doesNotMatch(await send(), /Sunny/);
  assert.equal(weather.length, 2);
});
