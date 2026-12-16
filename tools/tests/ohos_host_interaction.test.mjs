import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

/** Runs the production device classifier against system-reported device metadata. */
function classify(deviceType) {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitHostInteraction.ets', import.meta.url), 'utf8');
  const body = stripTypeScriptTypes(source.replace(/^import .*;\r?\n/m, '').replace('export function', 'function'));
  return new Function('deviceInfo', `${body}\nreturn hostInteractionMode();`)({ deviceType });
}

test('HarmonyOS PCs use desktop interaction from the native device type', () => {
  assert.equal(classify('2in1'), 'desktop');
});

test('phones and tablets retain touch interaction regardless of display dimensions', () => {
  for (const type of ['default', 'phone', 'tablet']) assert.equal(classify(type), 'touch');
});

test('unsupported device metadata is rejected explicitly', () => {
  assert.throws(() => classify('unknown'), /Unsupported OpenHarmony device type/);
});
