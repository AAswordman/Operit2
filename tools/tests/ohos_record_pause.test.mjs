import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

const base = '../../apps/flutter/thirdparty/record_ohos/ohos/src/main/ets/components/plugin/';

/** Loads the production ArkTS class using observable test dependencies. */
function loadClass(file, name, dependencies) {
  const source = readFileSync(new URL(base + file, import.meta.url), 'utf8');
  const start = source.indexOf(`export class ${name}`);
  assert.notEqual(start, -1);
  const body = stripTypeScriptTypes(source.slice(start).replace('export class', 'class'), { mode: 'transform' });
  return new Function(...Object.keys(dependencies), `${body}\nreturn ${name};`)(...Object.values(dependencies));
}

/** Creates a capturer with controllable native start and stop operations. */
function fixture() {
  const state = { STATE_RUNNING: 1, STATE_PAUSED: 2, STATE_STOPPED: 3, STATE_PREPARED: 4, STATE_RELEASED: 5 };
  const events = [];
  const chunks = [];
  const capturer = {
    state: state.STATE_PREPARED,
    on(_name, listener) { this.listener = listener; },
    off() { this.listener = null; },
    start(callback) {
      events.push('start');
      if (this.startError) { callback(this.startError); return; }
      this.state = state.STATE_RUNNING;
      callback(null);
    },
    stop(callback) {
      events.push('stop');
      const complete = () => {
        if (this.stopError) {
          if (callback) callback(this.stopError);
          else this.stopReject(this.stopError);
          return;
        }
        this.state = state.STATE_STOPPED;
        if (callback) callback(null);
        else this.stopResolve();
      };
      if (callback) { complete(); return; }
      return new Promise((resolve, reject) => {
        this.stopResolve = resolve;
        this.stopReject = reject;
        if (this.deferStop) this.completeStop = complete;
        else complete();
      });
    },
    async release() { events.push('release'); this.state = state.STATE_RELEASED; },
  };
  const Recorder = loadClass('AudioStreamRecorder.ets', 'AudioStreamRecorder', {
    audio: { AudioState: state, async createAudioCapturer() { return capturer; } },
    AudioEncoder: { pcm16bits: 'pcm16bits' },
    RecordState: { RECORD: 'record', PAUSE: 'pause', STOP: 'stop' },
    buildStreamCapturerOptions: config => config,
  });
  const recorder = new Recorder({ sendStateEvent: value => events.push(value) }, { sendRecordChunkEvent: value => chunks.push(Array.from(value)) });
  return { recorder, capturer, events, chunks };
}

test('pause stops the microphone and resume restarts the same capturer', async () => {
  const f = fixture();
  await f.recorder.startAsync({ encoder: 'pcm16bits' });
  await f.recorder.pause();
  assert.equal(f.recorder.isPaused, true);
  assert.deepEqual(f.events, ['start', 'record', 'stop', 'pause']);
  await f.recorder.resume();
  assert.equal(f.recorder.isPaused, false);
  assert.deepEqual(f.events, ['start', 'record', 'stop', 'pause', 'start', 'record']);
  await f.recorder.pause();
  await f.recorder.disposeAsync();
  assert.deepEqual(f.events.slice(-3), ['stop', 'pause', 'release']);
});

test('the existing stream receives new PCM chunks after resume without emitting paused data', async () => {
  const f = fixture();
  await f.recorder.startAsync({ encoder: 'pcm16bits' });
  f.capturer.listener(Uint8Array.from([1, 0]).buffer);
  await f.recorder.pause();
  f.capturer.listener(Uint8Array.from([2, 0]).buffer);
  await f.recorder.resume();
  f.capturer.listener(Uint8Array.from([3, 0]).buffer);
  assert.deepEqual(f.chunks, [[1, 0], [3, 0]]);
});

test('resume waits for an in-flight pause before restarting capture', async () => {
  const f = fixture();
  await f.recorder.startAsync({ encoder: 'pcm16bits' });
  f.capturer.deferStop = true;
  const pause = f.recorder.pause();
  const resume = f.recorder.resume();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(f.events, ['start', 'record', 'stop']);
  f.capturer.completeStop();
  await Promise.all([pause, resume]);
  assert.deepEqual(f.events, ['start', 'record', 'stop', 'pause', 'start', 'record']);
});

test('native pause and resume failures leave the last confirmed state and are retryable', async () => {
  const f = fixture();
  await f.recorder.startAsync({ encoder: 'pcm16bits' });
  f.capturer.stopError = new Error('stop failed');
  await assert.rejects(f.recorder.pause(), /stop failed/);
  assert.equal(f.recorder.isPaused, false);
  f.capturer.stopError = null;
  await f.recorder.pause();
  f.capturer.startError = new Error('start failed');
  await assert.rejects(f.recorder.resume(), /start failed/);
  assert.equal(f.recorder.isPaused, true);
  f.capturer.startError = null;
  await f.recorder.resume();
  assert.equal(f.recorder.isPaused, false);
});

test('the method-channel wrapper waits for pause and propagates failure', async () => {
  class EventChannel { setStreamHandler() {} }
  const Wrapper = loadClass('RecorderWrapper.ets', 'RecorderWrapper', {
    EventChannel,
    RecorderStateStreamHandler: class {},
    RecorderRecordStreamHandler: class {},
    AudioStreamRecorder: class {},
    MediaRecorder: class {},
  });
  const wrapper = new Wrapper('id', {});
  let reject;
  wrapper.recorder = { pause: () => new Promise((_, fail) => { reject = fail; }) };
  const calls = [];
  const pending = wrapper.pause({ success: value => calls.push(['success', value]), error: (...error) => calls.push(['error', ...error]) });
  assert.deepEqual(calls, []);
  reject(new Error('native pause failed'));
  await pending;
  assert.match(calls[0][2], /native pause failed/);
});
