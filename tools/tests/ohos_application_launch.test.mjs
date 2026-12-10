import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

/** Loads the actual OHOS application-launch method with a mocked ability owner. */
function launchFixture(startAbility) {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
  const first = source.indexOf('  private async systemStartApp(');
  const last = source.indexOf('  /// Reports unavailable arbitrary application stop control.', first);
  assert.ok(first >= 0 && last > first);
  const context = vm.createContext({});
  vm.runInContext(stripTypeScriptTypes(`class Runtime { ${source.slice(first, last)} }\nthis.Runtime = Runtime;`), context);
  const runtime = new context.Runtime();
  runtime.objectString = (values, key) => values[key];
  runtime.context = { startAbility };
  return runtime;
}

test('opens the requested bundle through the ordinary application entry ability', async () => {
  let want;
  const runtime = launchFixture(async value => { want = value; });
  const result = await runtime.systemStartApp({ packageName: 'example.target' });
  assert.equal(want.bundleName, 'example.target');
  assert.equal(want.action, 'ohos.want.action.home');
  assert.deepEqual(Array.from(want.entities), ['entity.system.home']);
  assert.equal(result.packageName, 'example.target');
  assert.equal(result.success, true);
});

test('propagates system refusal without reporting an application was opened', async () => {
  const runtime = launchFixture(async () => { throw Error('ability unavailable'); });
  await assert.rejects(runtime.systemStartApp({ packageName: 'example.missing' }), /ability unavailable/);
});
