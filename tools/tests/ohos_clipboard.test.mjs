import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

/** Loads the production clipboard methods against controllable native APIs. */
function clipboardFixture({ types = [], records = [], authorize = 'accept', packError = null } = {}) {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
  const start = source.indexOf('  /// Shares one complete image read');
  const end = source.indexOf('  /// Captures the active OpenHarmony window', start);
  const formatsStart = source.indexOf('const CLIPBOARD_IMAGE_MIME_TYPES:');
  const formatsEnd = source.indexOf('];', formatsStart) + 2;
  const destroyStart = source.indexOf('  /// Releases the native runtime bridge handle.');
  const destroyEnd = source.indexOf('  /// Restarts the process', destroyStart);
  const stageStart = source.indexOf('  /// Updates the active WindowStage');
  const stageEnd = source.indexOf('  /// Handles one Dart runtime MethodChannel call', stageStart);
  assert.ok(start >= 0 && end > start && formatsStart >= 0 && formatsEnd > formatsStart &&
    destroyStart >= 0 && destroyEnd > destroyStart && stageStart >= 0 && stageEnd > stageStart);
  assert.doesNotMatch(source, /case 'readClipboardHtml':/);
  const calls = [];
  const clipboard = {
    async getMimeTypes() { return types; },
    async getData() {
      calls.push('read');
      return { getRecordCount: () => records.length, getRecord: index => records[index] };
    },
  };
  const globals = {
    ArrayBuffer,
    pasteboard: { MIMETYPE_PIXELMAP: 'pixelmap', getSystemPasteboard: () => clipboard },
    requestClipboardPaste: (_, complete, fail) => {
      calls.push('show');
      if (authorize === 'accept') queueMicrotask(complete);
      if (authorize === 'cancel') queueMicrotask(() => fail(Error('cancelled')));
      return () => { calls.push('cancel'); fail(Error('cancelled')); };
    },
    image: {
      createImagePacker: () => ({
        async packing(pixelMap, options) {
          calls.push(`pack:${pixelMap.name}:${options.format}`);
          if (packError) throw packError;
          return pixelMap.bytes;
        },
        async release() { calls.push('release-packer'); },
      }),
    },
  };
  const context = vm.createContext(globals);
  vm.runInContext(stripTypeScriptTypes(`${source.slice(formatsStart, formatsEnd)}\nclass Clipboard {\n${source.slice(start, end)}\n${source.slice(destroyStart, destroyEnd)}\n${source.slice(stageStart, stageEnd)}\n}\nthis.Clipboard = Clipboard;`), context);
  const instance = new context.Clipboard();
  instance.context = {};
  instance.clipboardRead = null;
  instance.cancelClipboardPaste = null;
  instance.destroyed = false;
  instance.runtimeHandle = 0n;
  instance.releaseHostEventMonitoring = () => {};
  instance.windowStage = { getMainWindow: async () => ({ getUIContext: () => ({}) }) };
  return { instance, calls, setPackError: error => { packError = error; } };
}

/** Creates a native image object with observable resource release. */
function pixels(name, calls) {
  return { name, bytes: new Uint8Array([1, 2]).buffer, async release() { calls.push(`release:${name}`); } };
}

/** Creates a multi-format clipboard record with observable reads. */
function record(values, calls) {
  return { getValidTypes: types => types.filter(type => Object.hasOwn(values, type)),
    async getData(type) { calls.push(`record:${type}`); return values[type]; } };
}

test('ordinary text and URIs do not request restricted pasteboard access', async () => {
  for (const types of [[], ['text/uri']]) {
    const { instance, calls } = clipboardFixture({ types });
    assert.equal((await instance.readClipboardImages()).length, 0);
    assert.deepEqual(calls, []);
  }
});

test('a user-denied image read never accesses clipboard contents', async () => {
  const { instance, calls } = clipboardFixture({ types: ['pixelmap'], authorize: 'cancel' });
  await assert.rejects(instance.readClipboardImages(), /cancelled/);
  assert.deepEqual(calls, ['show']);
  assert.equal(instance.clipboardRead, null);
});

test('concurrent image requests share permission and a clipboard snapshot', async () => {
  const records = [];
  const { instance, calls } = clipboardFixture({ types: ['image/png'], records });
  records.push(record({ 'image/png': new Uint8Array([1, 2]).buffer }, calls));
  const reads = await Promise.all([instance.readClipboardImages(), instance.readClipboardImages()]);
  for (const images of reads) {
    assert.deepEqual(Array.from(images, item => [item.mimeType, ...new Uint8Array(item.bytes)]), [['image/png', 1, 2]]);
  }
  assert.equal(calls.filter(value => value === 'show').length, 1);
  assert.equal(calls.filter(value => value === 'read').length, 1);
});

test('concurrent PixelMap requests encode and release the native image once', async () => {
  const records = [];
  const { instance, calls } = clipboardFixture({ types: ['pixelmap'], records });
  records.push(record({ pixelmap: pixels('one', calls) }, calls));
  const reads = await Promise.all([instance.readClipboardImages(), instance.readClipboardImages()]);
  for (const images of reads) {
    assert.deepEqual(Array.from(images, item => [item.mimeType, ...new Uint8Array(item.bytes)]), [['image/png', 1, 2]]);
  }
  assert.deepEqual(calls, ['show', 'read', 'record:pixelmap',
    'pack:one:image/png', 'release-packer', 'release:one']);
  assert.equal(instance.clipboardRead, null);
});

test('concurrent failed PixelMap encoding releases resources and the next request retries', async () => {
  const records = [];
  const { instance, calls, setPackError } = clipboardFixture({
    types: ['pixelmap'], records, packError: Error('packing failed'),
  });
  records.push(record({ pixelmap: pixels('first', calls) }, calls));
  const failed = await Promise.allSettled([instance.readClipboardImages(), instance.readClipboardImages()]);
  assert.deepEqual(failed.map(result => result.status), ['rejected', 'rejected']);
  assert.deepEqual(calls, ['show', 'read', 'record:pixelmap', 'pack:first:image/png', 'release-packer', 'release:first']);
  assert.equal(instance.clipboardRead, null);
  setPackError(null);
  records[0] = record({ pixelmap: pixels('retry', calls) }, calls);
  const images = await instance.readClipboardImages();
  assert.deepEqual(Array.from(images, item => [item.mimeType, ...new Uint8Array(item.bytes)]), [['image/png', 1, 2]]);
  assert.deepEqual(calls.slice(-5), ['read', 'record:pixelmap', 'pack:retry:image/png', 'release-packer', 'release:retry']);
  assert.equal(instance.clipboardRead, null);
});

test('encoded images keep their MIME and a multi-format record is attached once', async () => {
  const records = [];
  const { instance, calls } = clipboardFixture({ types: ['image/gif', 'pixelmap'], records });
  const animated = new Uint8Array([71, 73, 70]).buffer;
  records.push(record({ 'image/gif': animated, pixelmap: pixels('unused', calls) }, calls));
  const images = await instance.readClipboardImages();
  assert.equal(images.length, 1);
  assert.equal(images[0].mimeType, 'image/gif');
  assert.deepEqual([...new Uint8Array(images[0].bytes)], [71, 73, 70]);
  assert.deepEqual(calls, ['show', 'read', 'record:image/gif']);
});

test('authorized image records release pixels and packer even after a packing error', async () => {
  const records = [];
  const { instance, calls } = clipboardFixture({ types: ['pixelmap'], records, packError: Error('packing failed') });
  records.push(record({ pixelmap: pixels('one', calls) }, calls));
  await assert.rejects(instance.readClipboardImages(), /packing failed/);
  assert.deepEqual(calls, ['show', 'read', 'record:pixelmap', 'pack:one:image/png', 'release-packer', 'release:one']);
});

test('destroy or window removal cancels all concurrent pending image reads', async () => {
  for (const stop of [instance => instance.destroy(), instance => instance.setWindowStage(null)]) {
    const { instance, calls } = clipboardFixture({ types: ['pixelmap'], authorize: 'hold' });
    const results = Promise.allSettled([instance.readClipboardImages(), instance.readClipboardImages()]);
    await new Promise(setImmediate);
    stop(instance);
    const failed = await results;
    assert.deepEqual(failed.map(result => result.status), ['rejected', 'rejected']);
    assert.deepEqual(calls, ['show', 'cancel']);
    assert.equal(instance.clipboardRead, null);
    assert.equal(instance.cancelClipboardPaste, null);
  }
});

test('destruction cancels a pending main-window lookup before any dialog opens', async () => {
  const { instance, calls } = clipboardFixture({ types: ['pixelmap'] });
  let finishWindow;
  instance.windowStage = { getMainWindow: () => new Promise(resolve => { finishWindow = resolve; }) };
  const reading = instance.readClipboardImages();
  await new Promise(setImmediate);
  instance.destroy();
  await assert.rejects(reading, /cancelled/);
  assert.equal(instance.clipboardRead, null);
  assert.equal(instance.cancelClipboardPaste, null);
  finishWindow({ getUIContext: () => ({}) });
  await new Promise(setImmediate);
  assert.deepEqual(calls, []);
});
