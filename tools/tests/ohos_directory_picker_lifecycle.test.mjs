import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

const base = '../../apps/flutter/thirdparty/file_selector_ohos/ohos/src/main/ets/file_selector/';

/** Loads the actual ArkTS directory owner without replacing its permission lifecycle. */
function source(name) {
  return stripTypeScriptTypes(readFileSync(new URL(base + name, import.meta.url), 'utf8')
    .replace(/^import .*;\s*/gm, '').replace(/^export /gm, ''));
}

/** Models the system picker and grant APIs while keeping their failures independent. */
function fixture() {
  const calls = [];
  const stored = new Map();
  const state = {
    uris: ['file://docs/storage/Users/currentUser/Download/My%20folder'],
    available: true,
    states: [true],
    fail: null,
    pickerError: null,
    pendingActivation: null,
  };
  const context = { filesDir: '/sandbox/files' };
  const store = {
    async get(key, defaultValue) { return [...(stored.get(key) ?? defaultValue)]; },
    async put(key, value) { calls.push(['record', [...value]]); stored.set(key, [...value]); },
    async flush() { calls.push(['flush']); },
  };
  const preferences = { async getPreferences(owner) { assert.equal(owner, context); return store; } };
  const fileShare = {
    OperationMode: { READ_MODE: 1, WRITE_MODE: 2 },
    async persistPermission(policies) {
      calls.push(['persist', policies]);
      if (state.fail === 'persist') throw new Error('persist denied');
    },
    async activatePermission(policies) {
      calls.push(['activate', policies]);
      if (state.fail === 'activate') throw new Error('activate denied');
      await state.pendingActivation;
    },
    async checkPersistentPermission(policies) { calls.push(['check', policies]); return state.states; },
  };
  const grants = new Function('fileShare', 'preferences', 'console',
    `${source('OhosFolderGrantStore.ets')}\nreturn { persistFolderGrant, restoreFolderGrants };`)(
    fileShare, preferences, { error: value => calls.push(['error', value]) });
  const picker = {
    DocumentSelectOptions: class {},
    DocumentSelectMode: { FOLDER: 1 },
    DocumentViewPicker: class {
      constructor(owner) { assert.equal(owner, context); }
      async select(options) {
        calls.push(['select', options]);
        if (state.pickerError) throw state.pickerError;
        return state.uris;
      }
    },
  };
  const fileUri = { FileUri: class { constructor(uri) { this.path = decodeURIComponent(uri.replace('file://docs', '')); } } };
  const pick = new Function('picker', 'fileUri', 'persistFolderGrant', 'canIUse',
    `${source('OhosDirectoryPicker.ets')}\nreturn pickAuthorizedDirectory;`)(
    picker, fileUri, grants.persistFolderGrant, () => state.available);
  return { calls, stored, state, pick: () => pick(context), restore: () => grants.restoreFolderGrants(context) };
}

test('system folder selection records read/write access only after activation and verification', async () => {
  const f = fixture();
  assert.equal(await f.pick(), '/storage/Users/currentUser/Download/My folder');
  assert.deepEqual(f.calls.map(call => call[0]), ['select', 'persist', 'activate', 'check', 'record', 'flush']);
  assert.equal(f.calls[0][1].selectMode, 1);
  assert.equal(f.calls[0][1].maxSelectNumber, 1);
  assert.deepEqual(f.calls[1][1], [{ uri: f.state.uris[0], operationMode: 3 }]);
  assert.deepEqual(f.stored.get('authorized_folder_uris'), f.state.uris);
});

test('directory paths are not published while activation is pending', async () => {
  const f = fixture();
  let activate;
  f.state.pendingActivation = new Promise(resolve => { activate = resolve; });
  let completed = false;
  const selection = f.pick().then(value => { completed = true; return value; });
  await new Promise(setImmediate);
  assert.equal(completed, false);
  assert.equal(f.stored.size, 0);
  activate();
  assert.equal(await selection, '/storage/Users/currentUser/Download/My folder');
});

test('cancelled and unavailable selectors never register a directory', async () => {
  for (const code of [null, 0, 13900020]) {
    const f = fixture();
    f.state.uris = [];
    if (code !== null) f.state.pickerError = Object.assign(new Error('cancelled'), { code });
    assert.equal(await f.pick(), null);
    assert.deepEqual(f.calls.map(call => call[0]), ['select']);
    assert.equal(f.stored.size, 0);
  }
  const f = fixture();
  f.state.available = false;
  await assert.rejects(f.pick(), /does not provide the system folder picker/);
  assert.deepEqual(f.calls, []);
});

test('picker and grant failures are reported without recording unsuccessful authorizations', async () => {
  for (const stage of ['picker', 'persist', 'activate', 'check']) {
    const f = fixture();
    if (stage === 'picker') f.state.pickerError = Object.assign(new Error('picker denied'), { code: 13900012 });
    if (stage === 'persist' || stage === 'activate') f.state.fail = stage;
    if (stage === 'check') f.state.states = [false];
    await assert.rejects(f.pick(), stage === 'check' ? /did not retain access/ : /denied/);
    assert.equal(f.stored.size, 0);
  }
});

test('reselection avoids duplicate records and stored URIs regain access on restart', async () => {
  const f = fixture();
  await f.pick();
  await f.pick();
  assert.deepEqual(f.stored.get('authorized_folder_uris'), f.state.uris);
  assert.equal(f.calls.filter(call => call[0] === 'record').length, 1);
  f.calls.length = 0;
  await f.restore();
  assert.deepEqual(f.calls, [['activate', [{ uri: f.state.uris[0], operationMode: 3 }]]]);
});
