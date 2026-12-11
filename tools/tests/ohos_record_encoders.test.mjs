import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

const base = '../../apps/flutter/thirdparty/record_ohos/ohos/src/main/ets/components/plugin/';

/** Loads a production ArkTS class with its imports supplied by the fixture. */
function loadClass(file, name, dependencies = {}) {
  const source = readFileSync(new URL(base + file, import.meta.url), 'utf8');
  const start = source.indexOf(`export class ${name}`);
  assert.notEqual(start, -1);
  const body = stripTypeScriptTypes(source.slice(start).replace('export class', 'class'), { mode: 'transform' });
  return new Function(...Object.keys(dependencies), `${body}\nreturn ${name};`)(...Object.values(dependencies));
}

/** Executes the native method handler against observable recording and permission stubs. */
function fixture() {
  const AudioEncoder = loadClass('AudioEncoder.ets', 'AudioEncoder');
  const calls = [];
  class RecorderWrapper {
    startRecordingToFile(config, result) { calls.push(['file', config.encoder]); result.success(null); }
    startRecordingToStream(config, result) { calls.push(['stream', config.encoder]); result.success(null); }
  }
  const Handler = loadClass('MethodCallHandlerImpl.ets', 'MethodCallHandlerImpl', {
    RecorderWrapper,
    RecordConfig: class {},
    AudioEncoder,
    Utils: loadClass('Utils.ets', 'Utils'),
  });
  const permission = { async checkPermission() { calls.push(['permission']); return true; } };
  const handler = new Handler({}, permission);
  return {
    calls,
    request(method, argumentsMap = {}) {
      const call = { method, argument: key => ({ recorderId: 'test', ...argumentsMap })[key] };
      return new Promise((resolve, reject) => {
        handler.onMethodCall(call, {
          success: value => resolve({ value }),
          error: (code, message, details) => resolve({ code, message, details }),
          notImplemented: () => reject(new Error(`Unexpected method: ${method}`)),
        }).catch(reject);
      });
    },
  };
}

test('encoder capability reports only implemented AAC-LC files and PCM16 streams', async () => {
  const f = fixture();
  await f.request('create');
  for (const encoder of ['aacLc', 'pcm16bits']) {
    assert.equal((await f.request('isEncoderSupported', { encoder })).value, true, encoder);
  }
  for (const encoder of ['aacHe', 'aacEld', 'amrNb', 'amrWb', 'flac', 'opus', 'wav', '', 'unknown', null]) {
    assert.equal((await f.request('isEncoderSupported', { encoder })).value, false, String(encoder));
  }
});

test('file recording rejects unsupported profiles before permission or recorder startup', async () => {
  const f = fixture();
  await f.request('create');
  for (const encoder of ['aacHe', 'aacEld', 'pcm16bits', 'wav', 'unknown']) {
    const response = await f.request('start', { encoder, path: '/recording.m4a' });
    assert.match(response.message, /not supported in file mode/);
  }
  assert.deepEqual(f.calls, []);
  assert.deepEqual(await f.request('start', { encoder: 'aacLc', path: '/recording.m4a' }), { value: null });
  assert.deepEqual(f.calls, [['permission'], ['file', 'aacLc']]);
});

test('stream recording accepts PCM16 and rejects file-only encoders', async () => {
  const f = fixture();
  await f.request('create');
  assert.match((await f.request('startStream', { encoder: 'aacLc' })).message, /not supported in streaming mode/);
  assert.deepEqual(f.calls, []);
  assert.deepEqual(await f.request('startStream', { encoder: 'pcm16bits' }), { value: null });
  assert.deepEqual(f.calls, [['permission'], ['stream', 'pcm16bits']]);
});

test('file codec and container never substitute AAC-LC for another profile', () => {
  const AudioEncoder = loadClass('AudioEncoder.ets', 'AudioEncoder');
  const media = { CodecMimeType: { AUDIO_AAC: 'aac' }, ContainerFormatType: { CFT_MPEG_4A: 'm4a' } };
  const MediaRecorder = loadClass('MediaRecorder.ets', 'MediaRecorder', { AudioEncoder, media });
  const recorder = new MediaRecorder({}, {});
  assert.equal(recorder.getEncoder('aacLc'), 'aac');
  assert.equal(recorder.getFormat('aacLc'), 'm4a');
  for (const encoder of ['aacHe', 'aacEld', 'pcm16bits', 'unknown']) {
    assert.throws(() => recorder.getEncoder(encoder), /Unsupported OHOS file encoder/);
    assert.throws(() => recorder.getFormat(encoder), /Unsupported OHOS file encoder/);
  }
});
