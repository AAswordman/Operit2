import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

const path = '../../apps/flutter/app/ohos/entry/src/main/ets/entryability/OperitAudioPlayers.ets';
const source = readFileSync(new URL(path, import.meta.url), 'utf8');
const body = source.slice(source.indexOf('export class OperitAudioPlayers')).replace('export class', 'class');
const js = stripTypeScriptTypes(body, { mode: 'transform' });
const speeds = {
  SPEED_FORWARD_0_75_X: 0, SPEED_FORWARD_1_00_X: 1, SPEED_FORWARD_1_25_X: 2,
  SPEED_FORWARD_1_75_X: 3, SPEED_FORWARD_2_00_X: 4, SPEED_FORWARD_0_50_X: 5,
  SPEED_FORWARD_1_50_X: 6, SPEED_FORWARD_3_00_X: 7, SPEED_FORWARD_0_25_X: 8,
  SPEED_FORWARD_0_125_X: 9,
};
const Adapter = new Function('media', `${js}\nreturn OperitAudioPlayers;`)({ PlaybackSpeed: speeds });

/** Calls the production method-channel handler against a prepared player. */
async function setRate(rate) {
  const values = [];
  const adapter = Object.create(Adapter.prototype);
  adapter.players = new Map([['test', { player: { state: 'prepared', setSpeed(value) { values.push(value); } } }]]);
  const call = { method: 'setPlaybackRate', argument(name) { return name === 'playerId' ? 'test' : rate; } };
  await adapter.handle(call);
  return values;
}

test('the audio adapter maps each SDK 18 playback rate to its native enum', async () => {
  for (const [rate, speed] of [[0.125, 9], [0.25, 8], [0.5, 5], [0.75, 0], [1, 1], [1.25, 2], [1.5, 6], [1.75, 3], [2, 4], [3, 7]]) {
    assert.deepEqual(await setRate(rate), [speed]);
  }
});

test('the audio adapter reports an unsupported rate without choosing a different speed', async () => {
  await assert.rejects(setRate(1.1), /Unsupported audio playback rate: 1.1/);
});
