import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

const base = '../../apps/flutter/thirdparty/file_selector_ohos/ohos/src/main/ets/file_selector/';
const read = name => readFileSync(new URL(base + name, import.meta.url), 'utf8');

/// Runs the native picker and Pigeon handlers with controllable system picker responses.
function fixture() {
  const calls = [];
  let selected = [];
  let saved = [];
  let failure;
  let metadataFailure;
  let uriFailure;
  let dialogFailure;
  const abilityContext = { owner: 'main ability' };
  const picker = {
    DocumentSelectOptions: class {},
    DocumentSaveOptions: class {},
    DocumentViewPicker: class {
      constructor(context) { calls.push(['context', context]); }
      async select(options) { calls.push(['select', options]); if (failure) throw failure; return selected; }
      async save(options) { calls.push(['save', options]); if (failure) throw failure; return saved; }
    },
  };
  const util = stripTypeScriptTypes(read('FIleSelectorUtil.ets').replace(/^import .*;\s*/gm, '').replace('export function', 'function'));
  const filePicker = new Function('picker', `${util}\nreturn filePicker;`)(picker);
  const channels = new Map();
  class Channel {
    constructor(_messenger, name) { channels.set(name, this); }
    setMessageHandler(handler) { this.handler = handler; }
    setMethodCallHandler() {}
  }
  class FileResponse {
    constructor(path, mimeType, name, size) { Object.assign(this, { path, mimeType, name, size }); }
  }
  const fs = {
    OpenMode: { READ_ONLY: 0 },
    async open(path) { return { fd: path }; },
    async stat(fd) { if (metadataFailure) throw metadataFailure; return { size: 7 }; },
    async close(file) { calls.push(['close', file.fd]); },
  };
  const fileUri = { FileUri: class {
    constructor(uri) {
      calls.push(['filename', uri]);
      if (uriFailure) throw uriFailure;
      this.name = { 'file://docs/project.zip': 'project.zip', 'file://docs/provider/encoded%2Ftoken': '中文 文档.zip' }[uri];
    }
  } };
  /// Simulates the platform dialog opening and reports its exact native failure.
  function pickSandboxDirectory() {
    if (dialogFailure) throw dialogFailure;
    return () => {};
  }
  const text = read('FileSelectorApiImpl.ets');
  const impl = stripTypeScriptTypes(text.slice(text.indexOf('const TAG =')).replace('export class', 'class'), { mode: 'transform' });
  const FileSelectorApiImpl = new Function('fs', 'fileUri', 'picker', 'filePicker', 'Log', 'FileResponse', 'FileSelectorApiCodec',
    'BasicMessageChannel', 'MethodChannel', 'pickSandboxDirectory', `${impl}\nreturn FileSelectorApiImpl;`)(
    fs, fileUri, picker, filePicker, { d() {}, i() {}, e() {} }, FileResponse, { INSTANCE: {} }, Channel, Channel,
    pickSandboxDirectory);
  const binding = { getAbility: () => ({ context: abilityContext }) };
  new FileSelectorApiImpl(binding).setup({}, binding);
  const types = { extensions: ['zip', 'json'], getExtensions() { return this.extensions; } };
  return {
    calls, types, abilityContext,
    select(value) { selected = value; },
    save(value) { saved = value; },
    fail(value) { failure = value; },
    failMetadata(value) { metadataFailure = value; },
    failUri(value) { uriFailure = value; },
    failDialog(value) { dialogFailure = value; },
    request(method, args) {
      const channel = channels.get(`dev.flutter.pigeon.FileSelectorApi.${method}`);
      return new Promise(resolve => channel.handler.onMessage(args, { reply: resolve }));
    },
  };
}

test('single and multiple selection preserve cancellation and requested extensions', async () => {
  const f = fixture();
  assert.deepEqual(await f.request('openFile', [null, f.types]), [null]);
  assert.deepEqual(await f.request('openFiles', [null, f.types]), [[]]);
  assert.equal(f.calls[0][1], f.abilityContext);
  assert.deepEqual(f.calls[1][1].fileSuffixFilters, ['.zip', '.json']);
  assert.equal(f.calls[1][1].maxSelectNumber, 1);
  assert.equal('defaultFilePathUri' in f.calls[1][1], false);
  f.select(['file://docs/project.zip']);
  const [file] = await f.request('openFile', ['file://docs/', f.types]);
  assert.equal(file.path, 'file://docs/project.zip');
  assert.equal(file.size, 7);
  assert.equal(f.calls.filter(call => call[0] === 'select').at(-1)[1].defaultFilePathUri, 'file://docs/');
});

test('uses the platform file URI name for single and multiple selection', async () => {
  const f = fixture();
  const uri = 'file://docs/provider/encoded%2Ftoken';
  f.select([uri]);
  const [single] = await f.request('openFile', [null, f.types]);
  const [multiple] = await f.request('openFiles', [null, f.types]);
  assert.equal(single.path, uri);
  assert.equal(single.name, '中文 文档.zip');
  assert.equal(multiple[0].name, '中文 文档.zip');
  assert.deepEqual(f.calls.filter(call => call[0] === 'filename').map(call => call[1]), [uri, uri]);
});

test('propagates URI name lookup failures through both picker methods', async () => {
  const f = fixture();
  f.select(['file://docs/project.zip']);
  f.failUri(Object.assign(new Error('Invalid file URI'), { code: 14300002 }));
  for (const method of ['openFile', 'openFiles']) {
    const response = await f.request(method, [null, f.types]);
    assert.equal(response[0], '14300002');
    assert.equal(response[1], 'Invalid file URI');
  }
  assert.equal(f.calls.filter(call => call[0] === 'close').length, 2);
});

test('native picker failures retain their code and message in the Pigeon response', async () => {
  const f = fixture();
  const failure = Object.assign(new Error('Picker permission denied'), { code: 13900012 });
  f.fail(failure);
  for (const method of ['openFile', 'openFiles', 'getSavePath']) {
    const args = method === 'getSavePath' ? [null, null, f.types] : [null, f.types];
    const response = await f.request(method, args);
    assert.equal(response[0], '13900012');
    assert.equal(response[1], 'Picker permission denied');
    assert.match(response[2], /Picker permission denied/);
  }
});

test('ordinary file and directory picker errors expose the message to Flutter', async () => {
  const f = fixture();
  const failure = new Error('Main window unavailable');
  f.fail(failure);
  f.failDialog(failure);
  for (const method of ['openFile', 'openFiles', 'getSavePath', 'getDirectoryPath']) {
    const args = method === 'getSavePath' ? [null, null, f.types]
      : method === 'getDirectoryPath' ? [null] : [null, f.types];
    const response = await f.request(method, args);
    assert.equal(response[0], 'Error');
    assert.equal(response[1], 'Main window unavailable');
  }
  f.failDialog(Object.assign(new Error('Window destroyed'), { code: 1300002 }));
  const response = await f.request('getDirectoryPath', [null]);
  assert.equal(response[0], '1300002');
  assert.equal(response[1], 'Window destroyed');
});

test('metadata failure after selection keeps the native error details', async () => {
  const f = fixture();
  f.select(['file://docs/project.zip']);
  f.failMetadata(Object.assign(new Error('Document grant expired'), { code: 13900012 }));
  for (const method of ['openFile', 'openFiles']) {
    const response = await f.request(method, [null, f.types]);
    assert.equal(response[0], '13900012');
    assert.equal(response[1], 'Document grant expired');
  }
});

test('save cancellation and selected destination retain optional parameters', async () => {
  const f = fixture();
  assert.deepEqual(await f.request('getSavePath', [null, null, f.types]), [null]);
  const options = f.calls.at(-1)[1];
  assert.equal('defaultFilePathUri' in options, false);
  assert.equal('newFileNames' in options, false);
  assert.deepEqual(options.fileSuffixChoices, ['.zip', '.json']);
  f.save(['file://docs/result.zip']);
  assert.deepEqual(await f.request('getSavePath', ['file://docs/', 'result.zip', f.types]), ['file://docs/result.zip']);
});
