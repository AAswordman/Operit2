import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';
import vm from 'node:vm';

const source = path => readFileSync(new URL('../../' + path, import.meta.url), 'utf8');

// Exercise the plugin and real snapshot validator without querying a device.
async function usage(params) {
  let response, request;
  const context = vm.createContext({
    exports: {},
    complete(value) { response = value; },
    __operitExpose(name, value) { context[name] = value; },
    Tools: { System: { getAppUsageTime(options) {
      request = context.__operitHostSnapshotJsonObject(options);
      return { entries: [] };
    } } },
  });
  vm.runInContext(source('hosts/web/src/javascript_promises.js'), context);
  vm.runInContext(source('core/crates/plugin/sdk/src/JsExecutionRuntimeBridge.script.js'), context);
  vm.runInContext(stripTypeScriptTypes(source('plugins/packages/buildin/system_tools.ts')), context);
  await context.exports.get_app_usage_time(params);
  return { response, request };
}

test('usage without a package omits the filter and preserves defaults', async () => {
  const { response, request } = await usage({});
  assert.equal(response.success, true, response.message);
  assert.deepEqual({ ...request }, { sinceHours: 24, limit: 10, includeSystemApps: false });
});

test('usage forwards explicit filters', async () => {
  const { request } = await usage({ package_name: 'example.app', since_hours: 6, limit: 3, include_system_apps: true });
  assert.deepEqual({ ...request }, { packageName: 'example.app', sinceHours: 6, limit: 3, includeSystemApps: true });
});

test('invalid usage options identify the field and type before dispatch', async () => {
  const { response, request } = await usage({ limit: NaN });
  assert.equal(request, undefined);
  assert.equal(response.success, false);
  assert.match(response.message, /参数 "limit" 必须是有限数字/);
});
