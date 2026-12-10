import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

/** Runs the real screenshot method with a deterministic window and file system. */
function fixture({ failPack = false, failWrite = false } = {}) {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
  const first = source.indexOf('  private async ownerSystemCaptureScreenshot(');
  const last = source.indexOf('  /// Handles one generic OpenHarmony system operation command.', first);
  assert.ok(first >= 0 && last > first);
  const calls = [];
  const image = { createImagePacker: () => ({
    async packing() {
      calls.push('pack');
      if (failPack) throw Error('pack failed');
      return new Uint8Array([1, 2, 3, 4, 5]).buffer;
    },
    async release() { calls.push('packer-release'); },
  }) };
  const fs = {
    OpenMode: { CREATE: 1, TRUNC: 2, WRITE_ONLY: 4 },
    async open(path) { calls.push('open'); return { fd: 4 }; },
    async write(fd, buffer) {
      calls.push(`write:${buffer.byteLength}`);
      return failWrite ? 0 : Math.min(2, buffer.byteLength);
    },
    async close() { calls.push('close'); },
  };
  const context = vm.createContext({ image, fs });
  vm.runInContext(stripTypeScriptTypes(`class Runtime { ${source.slice(first, last)} }\nthis.Runtime = Runtime;`), context);
  const runtime = new context.Runtime();
  runtime.context = { filesDir: '/files' };
  runtime.windowStage = { async getMainWindow() { return { async snapshot() { return {
    async release() { calls.push('pixels-release'); },
  }; } }; } };
  return { runtime, calls };
}

test('fully writes partial writes and releases every native resource', async () => {
  const { runtime, calls } = fixture();
  const result = await runtime.ownerSystemCaptureScreenshot();
  assert.match(result.path, /^\/files\/screenshot_\d+\.png$/);
  assert.deepEqual(calls, ['pack', 'open', 'write:5', 'write:3', 'write:1', 'close', 'packer-release', 'pixels-release']);
});

test('releases the pixel map and packer when image encoding fails', async () => {
  const { runtime, calls } = fixture({ failPack: true });
  await assert.rejects(runtime.ownerSystemCaptureScreenshot(), /pack failed/);
  assert.deepEqual(calls, ['pack', 'packer-release', 'pixels-release']);
});

test('closes the file and releases images when a write makes no progress', async () => {
  const { runtime, calls } = fixture({ failWrite: true });
  await assert.rejects(runtime.ownerSystemCaptureScreenshot(), /Incomplete screenshot write/);
  assert.deepEqual(calls, ['pack', 'open', 'write:5', 'close', 'packer-release', 'pixels-release']);
});
