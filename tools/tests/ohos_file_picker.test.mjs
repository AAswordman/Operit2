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
      this.uri = uri.startsWith('/') ? `file://app${uri.replaceAll(' ', '%20')}` : uri;
      this.name = { 'file://docs/project.zip': 'project.zip', 'file://docs/provider/encoded%2Ftoken': '中文 文档.zip',
        'file://docs/photo.JPG': 'photo.JPG', 'file://docs/clip.mp4': 'clip.mp4',
        'file://docs/notes.txt': 'notes.txt' }[uri];
    }
    toString() { return this.uri; }
  } };
  const descriptors = {
    'general.pdf': { mimeTypes: ['application/pdf'], filenameExtensions: ['.pdf'] },
    'general.text': { mimeTypes: ['text/plain'], filenameExtensions: ['.txt', 'text'] },
    'general.jpeg': { mimeTypes: ['image/jpeg'], filenameExtensions: ['.jpeg', '.jpg'] },
    'general.png': { mimeTypes: ['image/png'], filenameExtensions: ['.png'] },
    'general.mp4': { mimeTypes: ['video/mp4'], filenameExtensions: ['.mp4'] },
    'general.mp3': { mimeTypes: ['audio/mpeg'], filenameExtensions: ['.mp3'] },
    'flexible.unknown': { mimeTypes: ['application/unknown'], filenameExtensions: [] },
  };
  const uniformTypeDescriptor = {
    UniformDataType: { PDF: 'general.pdf', TEXT: 'general.text', JPEG: 'general.jpeg',
      PNG: 'general.png', MP4: 'general.mp4', MP3: 'general.mp3', UNKNOWN: 'general.unregistered' },
    getUniformDataTypesByMIMEType(mime) {
      return { 'application/pdf': ['general.pdf'], 'text/plain': ['general.text'],
        'application/unknown': ['flexible.unknown'] }[mime] ?? [];
    },
    getTypeDescriptor(id) { return descriptors[id] ?? null; },
  };
  const util = stripTypeScriptTypes(read('FIleSelectorUtil.ets').replace(/^import .*;\s*/gm, '').replace(/^export (?=(?:async )?function)/gm, ''));
  const { filePicker, pickerFileSuffixes } = new Function('picker', 'fileUri', 'uniformTypeDescriptor',
    `${util}\nreturn { filePicker, pickerFileSuffixes };`)(picker, fileUri, uniformTypeDescriptor);
  /// Simulates the platform dialog opening and reports its exact native failure.
  async function pickAuthorizedDirectory() {
    if (dialogFailure) throw dialogFailure;
    return null;
  }
  const text = read('FileSelectorApiImpl.ets');
  const impl = stripTypeScriptTypes(text.slice(text.indexOf('const TAG =')).replace('export class', 'class'), { mode: 'transform' });
  const FileSelectorApiImpl = new Function('fs', 'fileUri', 'picker', 'filePicker', 'pickerFileSuffixes', 'Log', 'FileResponse', 'FileSelectorApiCodec',
    'BasicMessageChannel', 'MethodChannel', 'pickAuthorizedDirectory', `${impl}\nreturn FileSelectorApiImpl;`)(
    fs, fileUri, picker, filePicker, pickerFileSuffixes, { d() {}, i() {}, e() {} }, FileResponse, { INSTANCE: {} }, Channel, Channel,
    pickAuthorizedDirectory);
  const binding = { getAbility: () => ({ context: abilityContext }) };
  new FileSelectorApiImpl(binding, Promise.resolve()).setup({}, binding);
  const types = { extensions: ['zip', 'json'], mimeTypes: [], getExtensions() { return this.extensions; } };
  return {
    calls, types, abilityContext, pickerFileSuffixes,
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
  assert.deepEqual(f.calls[1][1].fileSuffixFilters, ['.zip,.json']);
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

test('converts sandbox paths to initial-directory URIs for opening and saving', async () => {
  const f = fixture();
  const directory = '/data/storage/el2/base/files/My folder';
  for (const method of ['openFile', 'openFiles', 'getSavePath']) {
    const args = method === 'getSavePath' ? [directory, 'result.zip', f.types] : [directory, f.types];
    await f.request(method, args);
  }
  const pickerOptions = f.calls.filter(call => call[0] === 'select' || call[0] === 'save');
  assert.deepEqual(pickerOptions.map(call => call[1].defaultFilePathUri), [
    'file://app/data/storage/el2/base/files/My%20folder',
    'file://app/data/storage/el2/base/files/My%20folder',
    'file://app/data/storage/el2/base/files/My%20folder',
  ]);
});

test('maps registered MIME-only requests to the system picker suffix filters', async () => {
  const f = fixture();
  const types = { extensions: [], mimeTypes: ['APPLICATION/PDF', 'text/plain'] };
  await f.request('openFile', [null, types]);
  await f.request('openFiles', [null, types]);
  await f.request('getSavePath', [null, 'result.pdf', types]);
  const pickerOptions = f.calls.filter(call => call[0] === 'select' || call[0] === 'save');
  assert.deepEqual(pickerOptions[0][1].fileSuffixFilters, ['.pdf,.txt,.text']);
  assert.deepEqual(pickerOptions[1][1].fileSuffixFilters, ['.pdf,.txt,.text']);
  assert.deepEqual(pickerOptions[2][1].fileSuffixChoices, ['.pdf', '.txt', '.text']);
  f.select(['file://docs/project.zip']);
  assert.equal((await f.request('openFile', [null, types]))[0].mimeType, '*/*');
});

test('combines explicit extensions and MIME suffixes for opening and saving', async () => {
  const f = fixture();
  const types = { extensions: ['opsnapshot', '.pdf'], mimeTypes: ['application/pdf', 'text/plain'] };
  await f.request('openFile', [null, types]);
  await f.request('openFiles', [null, types]);
  await f.request('getSavePath', [null, 'result.pdf', types]);
  const options = f.calls.filter(call => call[0] === 'select' || call[0] === 'save');
  assert.deepEqual(options[0][1].fileSuffixFilters, ['.opsnapshot,.pdf,.txt,.text']);
  assert.deepEqual(options[1][1].fileSuffixFilters, ['.opsnapshot,.pdf,.txt,.text']);
  assert.deepEqual(options[2][1].fileSuffixChoices, ['.opsnapshot', '.pdf', '.txt', '.text']);
});

test('rejects unsupported MIME-only filters and preserves explicit unrestricted requests', async () => {
  for (const mime of ['chemical/*', 'application/unknown', 'application/not-registered']) {
    const f = fixture();
    const types = { extensions: [], mimeTypes: [mime] };
    for (const method of ['openFile', 'openFiles', 'getSavePath']) {
      const args = method === 'getSavePath' ? [null, null, types] : [null, types];
      const result = await f.request(method, args);
      assert.match(result[1], /cannot filter/);
    }
    assert.equal(f.calls.some(call => call[0] === 'select' || call[0] === 'save'), false);
  }
  const f = fixture();
  const types = { extensions: ['zip'], mimeTypes: ['image/*', '*/*'] };
  await f.request('openFile', [null, types]);
  assert.equal('fileSuffixFilters' in f.calls.find(call => call[0] === 'select')[1], false);
});

test('reports unsupported MIME even when explicit extensions are provided', async () => {
  for (const mime of ['chemical/*', 'application/not-registered']) {
    const f = fixture();
    const result = await f.request('openFile', [null, { extensions: ['txt'], mimeTypes: [mime] }]);
    assert.match(result[1], /cannot filter/);
    assert.equal(f.calls.some(call => call[0] === 'select'), false);
  }
});

test('expands system MIME wildcards for actual photo, video, audio and mixed calls', async () => {
  const cases = [
    [{ extensions: ['jpg', 'jpeg', 'png', 'webp', 'bmp', 'gif', 'heic', 'heif'], mimeTypes: ['image/*'] },
      '.jpg,.jpeg,.png,.webp,.bmp,.gif,.heic,.heif'],
    [{ extensions: ['mp4', 'mov', 'm4v', 'avi', 'mkv', 'webm', '3gp'], mimeTypes: ['video/*'] },
      '.mp4,.mov,.m4v,.avi,.mkv,.webm,.3gp'],
    [{ extensions: ['mp3', 'wav', 'ogg', 'opus', 'flac', 'aac', 'm4a', 'aiff'], mimeTypes: ['audio/*'] },
      '.mp3,.wav,.ogg,.opus,.flac,.aac,.m4a,.aiff'],
    [{ extensions: ['jpg', 'jpeg', 'png', 'gif', 'webp', 'heic', 'heif', 'bmp', 'tif', 'tiff',
      'mp4', 'mov', 'm4v', 'avi', 'mkv', 'webm', '3gp'], mimeTypes: ['image/*', 'video/*'] },
      '.jpg,.jpeg,.png,.gif,.webp,.heic,.heif,.bmp,.tif,.tiff,.mp4,.mov,.m4v,.avi,.mkv,.webm,.3gp'],
    [{ extensions: [], mimeTypes: ['IMAGE/*'] }, '.jpeg,.jpg,.png'],
  ];
  for (const [types, expected] of cases) {
    const f = fixture();
    assert.deepEqual(f.pickerFileSuffixes(types), expected.split(','));
    for (const method of ['openFile', 'openFiles']) {
      const result = await f.request(method, [null, types]);
      assert.equal(result.length, 1);
      assert.equal('fileSuffixFilters' in f.calls.filter(call => call[0] === 'select').at(-1)[1], false);
    }
    await f.request('getSavePath', [null, 'result', types]);
    assert.deepEqual(f.calls.filter(call => call[0] === 'save').at(-1)[1].fileSuffixChoices, expected.split(','));
  }
});

test('validates every wildcard selection by URI filename while preserving cancellation', async () => {
  const f = fixture();
  const types = { extensions: ['jpg', 'mp4'], mimeTypes: ['image/*', 'video/*'] };
  assert.deepEqual(await f.request('openFiles', [null, types]), [[]]);
  f.select(['file://docs/photo.JPG', 'file://docs/clip.mp4']);
  const [accepted] = await f.request('openFiles', [null, types]);
  assert.deepEqual(accepted.map(file => file.name), ['photo.JPG', 'clip.mp4']);
  f.select(['file://docs/photo.JPG', 'file://docs/notes.txt']);
  const rejected = await f.request('openFiles', [null, types]);
  assert.match(rejected[1], /does not match the requested file types/);
  const single = await f.request('openFile', [null, types]);
  assert.match(single[1], /does not match the requested file types/);
});

test('rejects more than 100 exact suffixes instead of silently truncating', async () => {
  const f = fixture();
  const types = { extensions: Array.from({ length: 101 }, (_, i) => `ext${i}`), mimeTypes: [] };
  const result = await f.request('openFile', [null, types]);
  assert.match(result[1], /at most 100/);
  assert.equal(f.calls.some(call => call[0] === 'select'), false);
  const save = await f.request('getSavePath', [null, 'result', types]);
  assert.match(save[1], /at most 100/);
  assert.equal(f.calls.some(call => call[0] === 'save'), false);
});
