import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';
import vm from 'node:vm';

const path = '../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitClipboardPasteDialog.ets';
let source = readFileSync(new URL(path, import.meta.url), 'utf8');
source = source.slice(0, source.indexOf('@Component\nstruct ClipboardPasteDialog'))
  .replace(/^import .*;\s*/gm, '')
  .replace(/@Builder\s+function buildClipboardPasteDialog\(params: ClipboardPasteDialogParams\) \{[\s\S]*?\n\}/, 'function buildClipboardPasteDialog() {}')
  .replace('export function requestClipboardPaste', 'function requestClipboardPaste');
const script = new vm.Script(`${stripTypeScriptTypes(source)}\nglobalThis.request = requestClipboardPaste;`);

/** Exercises the real dialog lifecycle against controllable ArkUI operations. */
function fixture({ closeError = null } = {}) {
  let open, failOpen, close;
  const opening = new Promise((resolve, reject) => { open = resolve; failOpen = reject; });
  const closing = new Promise(resolve => { close = resolve; });
  const state = { closed: 0, disposed: 0, completed: 0, failures: [] };
  class ComponentContent {
    constructor(_ui, _builder, params) { state.content = this; this.params = params; }
    dispose() { state.disposed++; }
  }
  const prompt = {
    openCustomDialog(_content, options) { state.options = options; return opening; },
    closeCustomDialog() { state.closed++; if (closeError) throw closeError; return closing; },
  };
  const context = { ComponentContent, wrapBuilder: builder => builder, console };
  script.runInNewContext(context);
  state.cancel = context.request({ getPromptAction: () => prompt }, () => state.completed++, error => state.failures.push(error));
  return Object.assign(state, { open, failOpen, close });
}

test('successful click resolves after closing and disposes the native dialog', async () => {
  const dialog = fixture();
  dialog.open();
  await Promise.resolve();
  dialog.content.params.finish(null);
  dialog.content.params.finish(Error('duplicate'));
  assert.equal(dialog.completed, 0);
  dialog.close();
  await new Promise(setImmediate);
  assert.equal(dialog.completed, 1);
  assert.deepEqual(dialog.failures, []);
  assert.equal(dialog.closed, 1);
  assert.equal(dialog.disposed, 1);
});

test('cancellation while opening settles immediately and closes after opening', async () => {
  const dialog = fixture();
  dialog.cancel();
  assert.match(dialog.failures[0].message, /cancelled/);
  dialog.open();
  await Promise.resolve();
  dialog.close();
  await new Promise(setImmediate);
  assert.equal(dialog.completed, 0);
  assert.equal(dialog.failures.length, 1);
  assert.equal(dialog.closed, 1);
  assert.equal(dialog.disposed, 1);
});

test('destruction while a successful close is pending cancels the waiter', async () => {
  const dialog = fixture();
  dialog.open();
  await Promise.resolve();
  dialog.content.params.finish(null);
  dialog.cancel();
  assert.match(dialog.failures[0].message, /cancelled/);
  dialog.close();
  await new Promise(setImmediate);
  assert.equal(dialog.completed, 0);
  assert.equal(dialog.failures.length, 1);
  assert.equal(dialog.disposed, 1);
});

test('dismissal and opening or closing failures settle without false success', async () => {
  const dismissed = fixture();
  dismissed.open();
  await Promise.resolve();
  dismissed.options.onWillDismiss();
  dismissed.close();
  await new Promise(setImmediate);
  assert.match(dismissed.failures[0].message, /cancelled/);
  assert.equal(dismissed.disposed, 1);

  const opening = fixture();
  opening.failOpen(Error('window unavailable'));
  await new Promise(setImmediate);
  assert.match(opening.failures[0].message, /window unavailable/);
  assert.equal(opening.disposed, 1);

  const closing = fixture({ closeError: Error('close failed') });
  closing.open();
  await Promise.resolve();
  closing.content.params.finish(null);
  assert.match(closing.failures[0].message, /close failed/);
  assert.equal(closing.completed, 0);
  assert.equal(closing.disposed, 1);
});
