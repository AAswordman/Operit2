import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

const source = readFileSync(new URL(
  '../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url,
), 'utf8');

/** Runs the production file methods with SDK-shaped constants and a recorded ability owner. */
function fixture({ accessible = true, present = async () => {} } = {}) {
  const first = source.indexOf('  private async ownerFileOpen(');
  const last = source.indexOf('  /// Reads one required string argument.', first);
  assert.ok(first >= 0 && last > first);
  const wants = [];
  const shares = [];
  const uriPaths = [];
  const extensions = [];
  const wantConstant = {
    Flags: { FLAG_AUTH_READ_URI_PERMISSION: 1 },
  };
  const fileUri = {
    getUriFromPath(path) {
      uriPaths.push(path);
      return `file://app.operit.mobile${encodeURI(path)}`;
    },
  };
  const uniformTypeDescriptor = {
    UniformDataType: { FILE: 'general.file' },
    getUniformDataTypeByFilenameExtension(extension) {
      extensions.push(extension);
      return { '.txt': 'general.plain-text', '.png': 'general.png', '.zip': 'general.zip-archive' }[extension];
    },
  };
  const systemShare = {
    SelectionMode: { SINGLE: 0 },
    SharePreviewMode: { DETAIL: 1 },
    SharedData: class {
      constructor(record) { this.record = record; }
    },
    ShareController: class {
      constructor(data) { this.data = data; }
      async show(context, options) { shares.push({ context, record: this.data.record, options }); await present(); }
    },
  };
  const body = stripTypeScriptTypes(`class Runtime { ${source.slice(first, last)} }`, { mode: 'transform' });
  const Runtime = new Function('fs', 'fileUri', 'wantConstant', 'uniformTypeDescriptor', 'systemShare',
    `${body}\nreturn Runtime;`)(
    { accessSync: () => accessible }, fileUri, wantConstant, uniformTypeDescriptor, systemShare,
  );
  const runtime = new Runtime();
  runtime.mapString = (call, key) => call[key];
  runtime.context = { async startAbility(want) { wants.push(want); await present(); } };
  return { runtime, wants, shares, uriPaths, extensions };
}

test('opens a Unicode workspace file with its registered type and a read grant', async () => {
  const f = fixture();
  const path = '/data/storage/el2/base/files/workspaces/中文目录/反馈说明.TXT';
  const result = await f.runtime.ownerFileOpen({ path });
  assert.deepEqual(result, { success: true, error: null });
  assert.deepEqual(f.uriPaths, [path]);
  assert.deepEqual(f.extensions, ['.txt']);
  assert.deepEqual(f.wants, [{
    action: 'ohos.want.action.viewData',
    uri: `file://app.operit.mobile${encodeURI(path)}`,
    type: 'general.plain-text',
    flags: 1,
  }]);
});

test('shares the generated PNG through Share Kit with its original URI and exact type', async () => {
  const f = fixture();
  const path = '/data/storage/el2/base/haps/entry/cache/operit_share_123.png';
  const result = await f.runtime.ownerFileShare({ path, title: '聊天长图.png' });
  const uri = `file://app.operit.mobile${path}`;
  assert.deepEqual(result, { success: true, error: null });
  assert.deepEqual(f.wants, []);
  assert.deepEqual(f.shares, [{
    context: f.runtime.context,
    record: { utd: 'general.png', uri, title: '聊天长图.png' },
    options: { selectionMode: 0, previewMode: 1 },
  }]);
});

test('opens archives by their registered system type', async () => {
  const f = fixture();
  await f.runtime.ownerFileOpen({ path: '/data/storage/el2/base/files/evidence.zip' });
  assert.equal(f.wants[0].type, 'general.zip-archive');
});

test('classifies extensionless files as file records without guessing from parent directories', async () => {
  for (const path of ['/files/README', '/files/.config', '/files/folder.txt/README', '/files/report.']) {
    const f = fixture();
    await f.runtime.ownerFileOpen({ path });
    assert.equal(f.wants[0].type, 'general.file');
    assert.deepEqual(f.extensions, []);
  }
});

test('inaccessible files never launch another application', async () => {
  const f = fixture({ accessible: false });
  for (const operation of ['ownerFileOpen', 'ownerFileShare']) {
    await assert.rejects(f.runtime[operation]({ path: '/files/missing.png', title: 'Missing' }),
      /File is not accessible/);
  }
  assert.deepEqual(f.wants, []);
  assert.deepEqual(f.shares, []);
});

test('both operations await the platform result and propagate native refusal', async () => {
  for (const operation of ['ownerFileOpen', 'ownerFileShare']) {
    let reject;
    const f = fixture({ present: () => new Promise((_resolve, failure) => { reject = failure; }) });
    let completed = false;
    const pending = f.runtime[operation]({ path: '/files/report.txt', title: 'Report' })
      .finally(() => { completed = true; });
    assert.equal(completed, false);
    assert.equal(f.wants.length + f.shares.length, 1);
    const error = Object.assign(new Error('No matching application'), { code: 16000001 });
    reject(error);
    await assert.rejects(pending, value => value === error);
  }
});
