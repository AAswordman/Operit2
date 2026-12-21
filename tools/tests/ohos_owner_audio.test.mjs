import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { test } from 'node:test';

const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitRuntimeChannel.ets', import.meta.url), 'utf8');
const start = source.indexOf('  /// Prepares a local file descriptor');
const end = source.indexOf('  /// Returns the current OpenHarmony onboarding permission statuses.', start);
assert.ok(start >= 0 && end > start);
const methods = stripTypeScriptTypes(`class Runtime { ${source.slice(start, end)} }`);

/// Runs the actual owner audio methods against a player with the OHOS source contract.
function fixture({ failPreparation = false } = {}) {
  const files = new Map();
  const players = [];
  const events = [];
  const fs = {
    OpenMode: { READ_ONLY: 0 },
    openSync(path) {
      const file = { fd: files.size + 10, path };
      files.set(file.fd, file);
      return file;
    },
    statSync(fd) {
      assert.ok(files.has(fd));
      return { size: 128 };
    },
    closeSync(file) {
      assert.ok(files.delete(file.fd));
      events.push('close');
    },
  };
  class Player {
    state = 'idle';
    handlers = new Map();
    on(event, handler) { this.handlers.set(event, handler); }
    emit(state) {
      this.state = state;
      this.handlers.get('stateChange')?.(state);
    }
    set fdSrc(value) {
      assert.ok(files.has(value.fd));
      this.source = value;
      this.emit('initialized');
    }
    set url(value) {
      assert.match(value, /^(https?:|fd:)/);
      this.source = value;
      this.emit('initialized');
    }
    async prepare() {
      if (failPreparation) throw Error('prepare failed');
      this.emit('prepared');
    }
    async play() { this.emit('playing'); }
    async pause() { this.emit('paused'); }
    async release() {
      assert.notEqual(this.state, 'released');
      if (typeof this.source === 'object') assert.ok(files.has(this.source.fd));
      events.push('release');
      this.emit('released');
    }
    setVolume() {}
    seek() {}
  }
  const media = { createAVPlayer: async () => {
    const player = new Player();
    players.push(player);
    return player;
  } };
  const Runtime = new Function('fs', 'media', `${methods}; return Runtime;`)(fs, media);
  const runtime = Object.assign(new Runtime(), {
    audioSources: new Map(),
    ttsPlayer: null, ttsState: 'stopped', ttsPath: '',
    musicPlayer: null, musicState: 'stopped',
    mapString: (call, key) => call[key],
    mapNumber: (call, key) => call[key],
    mapBool: (call, key) => call[key],
    mapOptionalString: (call, key) => call[key] ?? null,
    requireAccessibleFile: () => {},
  });
  return { runtime, files, players, events };
}

test('TTS opens a descriptor and keeps it through pause, resume and stop', async () => {
  const { runtime, files, players, events } = fixture();
  await runtime.ownerTtsPlayback({ command: 'play', audioPath: '/cache/reply.wav' });
  assert.deepEqual(players[0].source, { fd: 10, offset: 0, length: 128 });
  assert.equal(files.get(10).path, '/cache/reply.wav');
  await runtime.ownerTtsPlayback({ command: 'pause' });
  await runtime.ownerTtsPlayback({ command: 'resume' });
  assert.equal(files.size, 1);
  await runtime.ownerTtsPlayback({ command: 'stop' });
  assert.deepEqual(events, ['release', 'close']);
  assert.equal(files.size, 0);
});

test('natural completion releases local audio and TTS descriptors', async () => {
  const { runtime, files, players, events } = fixture();
  await runtime.ownerAudioPlay({ path: '/cache/sound.wav' });
  players[0].emit('completed');
  await Promise.resolve();
  await runtime.ownerTtsPlayback({ command: 'play', audioPath: '/cache/reply.wav' });
  players[1].emit('completed');
  await Promise.resolve();
  assert.equal(files.size, 0);
  assert.deepEqual(events, ['release', 'close', 'release', 'close']);
});

test('failed preparation releases the player before closing the descriptor', async () => {
  const { runtime, files, events } = fixture({ failPreparation: true });
  await assert.rejects(runtime.ownerTtsPlayback({ command: 'play', audioPath: '/cache/reply.wav' }), /prepare failed/);
  assert.deepEqual(events, ['release', 'close']);
  assert.equal(files.size, 0);
});

test('music uses descriptors for local sources and URL sources for streaming', async () => {
  const { runtime, files, players, events } = fixture();
  const options = { command: 'play', positionMs: 0, volume: 1, loopPlayback: false };
  await runtime.ownerMusicPlayback({ ...options, source: '/music/local.mp3', sourceType: 'path' });
  assert.equal(files.get(players[0].source.fd).path, '/music/local.mp3');
  await runtime.ownerMusicPlayback({ ...options, source: 'file://app.operit/data/music.mp3', sourceType: 'uri' });
  assert.equal(files.get(players[1].source.fd).path, 'file://app.operit/data/music.mp3');
  await runtime.ownerMusicPlayback({ ...options, source: 'https://example.com/radio.mp3', sourceType: 'url' });
  assert.equal(players[2].source, 'https://example.com/radio.mp3');
  assert.equal(files.size, 0);
  await runtime.ownerMusicPlayback({ command: 'stop' });
  assert.deepEqual(events, ['release', 'close', 'release', 'close', 'release']);
});
