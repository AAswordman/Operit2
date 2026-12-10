import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

/** Loads the production clipboard methods against controllable native APIs. */
function clipboardFixture({ types = [], records = [], granted = false, authorize = 0, packError = null } = {}) {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
  const start = source.indexOf('  private async readClipboardImages()');
  const end = source.indexOf('  /// Captures the active OpenHarmony window', start);
  assert.ok(start >= 0 && end > start);
  const calls = [];
  const clipboard = {
    hasDataType: type => types.includes(type),
    async getData() {
      calls.push('read');
      return { getRecordCount: () => records.length, getRecord: index => records[index] };
    },
  };
  const globals = {
    pasteboard: { MIMETYPE_PIXELMAP: 'pixelmap', getSystemPasteboard: () => clipboard },
    abilityAccessCtrl: {
      GrantStatus: { PERMISSION_GRANTED: 0 },
      createAtManager: () => ({ requestPermissionsFromUser: async (_, permissions) => {
        calls.push(`request:${permissions[0]}`);
        return { authResults: [authorize] };
      } }),
    },
    image: { createImagePacker: () => ({
      async packing(pixelMap, options) {
        calls.push(`pack:${pixelMap.name}:${options.format}`);
        if (packError) throw packError;
        return pixelMap.bytes;
      },
      async release() { calls.push('release-packer'); },
    }) },
  };
  const context = vm.createContext(globals);
  vm.runInContext(stripTypeScriptTypes(`class Clipboard { ${source.slice(start, end)} }\nthis.Clipboard = Clipboard;`), context);
  const instance = new context.Clipboard();
  instance.context = {};
  instance.hasAllPermissions = () => granted;
  return { instance, calls };
}

/** Creates a multi-type clipboard record with a retained pixel map. */
function imageRecord(name, calls) {
  const pixelMap = { name, bytes: new Uint8Array([1, 2]), async release() { calls.push(`release:${name}`); } };
  return { getValidTypes: types => types, async getData(type) { calls.push(`record:${type}`); return pixelMap; } };
}

test('ordinary text does not request restricted pasteboard access', async () => {
  const { instance, calls } = clipboardFixture();
  assert.equal((await instance.readClipboardImages()).length, 0);
  assert.deepEqual(calls, []);
});

test('a user-denied image read never accesses clipboard contents', async () => {
  const { instance, calls } = clipboardFixture({ types: ['pixelmap'], authorize: -1 });
  await assert.rejects(instance.readClipboardImages(), /not authorized/);
  assert.deepEqual(calls, ['request:ohos.permission.READ_PASTEBOARD']);
});

test('authorized image paste reads every matching record and releases resources', async () => {
  const records = [];
  const { instance, calls } = clipboardFixture({ types: ['pixelmap'], records });
  records.push(imageRecord('one', calls), { getValidTypes: () => [] }, imageRecord('two', calls));
  const images = await instance.readClipboardImages();
  assert.deepEqual(Array.from(images, item => [item.mimeType, ...item.bytes]), [['image/png', 1, 2], ['image/png', 1, 2]]);
  assert.deepEqual(calls, ['request:ohos.permission.READ_PASTEBOARD', 'read', 'record:pixelmap', 'pack:one:image/png', 'release-packer', 'release:one', 'record:pixelmap', 'pack:two:image/png', 'release-packer', 'release:two']);
});

test('already authorized reads skip the prompt and release failed packing', async () => {
  const records = [];
  const { instance, calls } = clipboardFixture({ types: ['pixelmap'], records, granted: true, packError: Error('packing failed') });
  records.push(imageRecord('one', calls));
  await assert.rejects(instance.readClipboardImages(), /packing failed/);
  assert.deepEqual(calls, ['read', 'record:pixelmap', 'pack:one:image/png', 'release-packer', 'release:one']);
});
