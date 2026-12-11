import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';
import vm from 'node:vm';

const path = '../../apps/flutter/thirdparty/file_selector_ohos/ohos/src/main/ets/file_selector/OhosDirectoryPicker.ets';
let source = readFileSync(new URL(path, import.meta.url), 'utf8');
source = source.slice(0, source.indexOf('@Component\nstruct SandboxDirectoryDialog'))
  .replace(/^import .*;\s*/gm, '')
  .replace(/@Builder\s+function buildSandboxDirectoryDialog\(params: SandboxDirectoryDialogParams\) \{[\s\S]*?\n\}/, 'function buildSandboxDirectoryDialog() {}')
  .replace('export function pickSandboxDirectory', 'function pickSandboxDirectory');
const script = new vm.Script(`${stripTypeScriptTypes(source)}\nglobalThis.pick = pickSandboxDirectory;`);

/// Creates a controllable UI-context and executes the actual dialog lifecycle code.
function createPicker(syncFailure) {
  let resolveOpen;
  let rejectOpen;
  const open = new Promise((resolve, reject) => { resolveOpen = resolve; rejectOpen = reject; });
  const state = { closed: 0, disposed: 0, values: [], failures: [] };
  let options;
  class ComponentContent {
    constructor(ui, builder, params) { this.params = params; state.content = this; }
    dispose() { state.disposed++; }
  }
  const prompt = {
    openCustomDialog(content, value) { options = value; if (syncFailure) throw syncFailure; return open; },
    async closeCustomDialog() { state.closed++; },
  };
  const ui = { getPromptAction: () => prompt };
  const context = { filesDir: '/sandbox/files', windowStage: { getMainWindowSync: () => ({ getUIContext: () => ui }) } };
  const runtime = { ComponentContent, OhosLocalDirectoryAccess: class {}, wrapBuilder: (builder) => builder, console };
  script.runInNewContext(runtime);
  try {
    state.cancel = runtime.pick(context, null, (value) => state.values.push(value), (error) => state.failures.push(error));
  } catch (error) {
    state.thrown = error;
  }
  state.select = (value) => state.content.params.complete(value);
  state.dismiss = () => options.onWillDismiss({});
  state.resolveOpen = resolveOpen;
  state.rejectOpen = rejectOpen;
  return state;
}

test('selection closes the owning dialog and completes only once', async () => {
  const picker = createPicker();
  picker.resolveOpen();
  await Promise.resolve();
  picker.select('/sandbox/files/project');
  picker.dismiss();
  picker.cancel();
  await new Promise(setImmediate);
  assert.deepEqual(picker.values, ['/sandbox/files/project']);
  assert.equal(picker.closed, 1);
  assert.equal(picker.disposed, 1);
});

test('detachment during dialog opening cancels once and closes after open', async () => {
  const picker = createPicker();
  picker.cancel();
  picker.resolveOpen();
  await new Promise(setImmediate);
  assert.deepEqual(picker.values, [null]);
  assert.equal(picker.closed, 1);
  assert.equal(picker.disposed, 1);
});

test('opening failure propagates instead of being mistaken for cancellation', async () => {
  const picker = createPicker();
  picker.rejectOpen(Error('window unavailable'));
  await new Promise(setImmediate);
  assert.equal(picker.values.length, 0);
  assert.equal(picker.failures[0].message, 'window unavailable');
  assert.equal(picker.disposed, 1);
  picker.cancel();
  assert.equal(picker.values.length, 0);
});

test('synchronous opening failure preserves the original error and disposes its content', () => {
  const failure = Object.assign(new Error('window unavailable'), { code: 1300002 });
  const picker = createPicker(failure);
  assert.equal(picker.thrown, failure);
  assert.equal(picker.disposed, 1);
  assert.deepEqual(picker.failures, []);
});

test('a transient directory listing failure can be retried explicitly', async () => {
  const text = readFileSync(new URL(path, import.meta.url), 'utf8');
  const start = text.indexOf('@Component\nstruct SandboxDirectoryDialog');
  const end = text.indexOf('  /// Renders the app-owned path', start);
  assert.ok(start >= 0 && end > start);
  assert.match(text.slice(end), /Button\('重试'\).*this\.open\(this\.retryPath\)/);
  const component = text.slice(start, end)
    .replace('@Component\nstruct SandboxDirectoryDialog', 'class SandboxDirectoryDialog')
    .replace(/@State\s+/g, '');
  const context = {
    SandboxDirectoryDialogParams: class {},
    OhosLocalDirectoryAccess: class {},
  };
  new vm.Script(`${stripTypeScriptTypes(`${component}\n}`)}\nglobalThis.Dialog = SandboxDirectoryDialog;`)
    .runInNewContext(context);
  const dialog = new context.Dialog();
  let attempts = 0;
  dialog.params = {
    initialDirectory: null,
    access: {
      root: '/sandbox/files',
      async list(path) {
        attempts++;
        if (attempts === 1) throw new Error('File disappeared while listing');
        return { path, directories: ['Documents'], writable: true };
      },
    },
  };
  dialog.aboutToAppear();
  await new Promise(setImmediate);
  assert.match(dialog.error, /File disappeared while listing/);
  assert.equal(dialog.retryPath, '/sandbox/files');
  dialog.open(dialog.retryPath);
  await new Promise(setImmediate);
  assert.equal(attempts, 2);
  assert.equal(dialog.error, '');
  assert.equal(dialog.retryPath, '');
  assert.equal(dialog.path, '/sandbox/files');
  assert.deepEqual(dialog.directories, ['Documents']);
});
