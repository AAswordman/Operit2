import assert from 'node:assert/strict';
import { test } from 'node:test';
import { MANAGE, TICK, cinemaTools, roomSummary } from '../rooms.mjs';

function mock() {
  const calls = [];
  const activeRoom = {
    id: 'session-id', mediaId: 'film-id', status: 'active',
    mediaTitle: '纸桥', lastPositionMs: 3723123, token: 'not-for-the-viewer',
  };
  const upstream = {
    definitions: [
      { name: TICK, inputSchema: { type: 'object' } },
      { name: 'cinema_post_message' },
      { name: MANAGE, inputSchema: { properties: { action: { enum: ['list_rooms', 'open_room', 'end_room'] } } } },
    ],
    async call(name, args, context) {
      calls.push({ name, args, context });
      if (name === TICK) return { state: 'waiting' };
      return { activeRoom, rooms: [activeRoom] };
    },
  };
  const error = (code, message) => Object.assign(new Error(message), { code });
  return { activeRoom, upstream, calls, error, tools: cinemaTools(upstream, error) };
}

test('only the real tick and room list are published', () => {
  const { tools, calls, upstream } = mock();
  assert.deepEqual(tools.definitions.map(x => x.name), [TICK, MANAGE]);
  assert.equal(tools.definitions[0], upstream.definitions[0]);
  assert.deepEqual(tools.definitions[1].inputSchema.properties.action.enum, ['list_rooms']);
  assert.equal(calls.length, 0);
});

test('rejects unsupported upstream registries', () => {
  const { upstream, error } = mock();
  assert.throws(() => cinemaTools({ definitions: [] }, error));
  upstream.definitions[2].inputSchema.properties.action.enum = ['rescan'];
  assert.throws(() => cinemaTools(upstream, error));
});

test('no write action, message, room selection or unknown argument dispatches', async () => {
  const { tools, calls } = mock();
  for (const action of ['open_room', 'end_room', 'rescan', 'prepare_ai', 'list_media', '', null]) {
    await assert.rejects(tools.call(MANAGE, { action }));
  }
  for (const args of [{ action: 'list_rooms', parameters: {} }, null, [], {}, 'list_rooms']) {
    await assert.rejects(tools.call(MANAGE, args));
  }
  await assert.rejects(tools.call('cinema_post_message', {}));
  await assert.rejects(tools.call(TICK, { mediaId: 'a' }));
  assert.equal(calls.length, 0);
});

test('the current room is listed once without transport or private fields', async () => {
  const { tools, calls } = mock();
  const context = { requestId: 19, signal: new AbortController().signal };
  const result = await tools.call(MANAGE, { action: 'list_rooms' }, context);
  assert.deepEqual(result.mcpContent, [{ type: 'text', text: '当前放映：《纸桥》 · 01:02:03' }]);
  assert.deepEqual(calls, [{ name: MANAGE, args: { action: 'list_rooms' }, context }]);
});

test('the upstream tick keeps its cancellation and cursor context', async () => {
  const { tools, calls } = mock();
  const context = { requestId: 2 };
  assert.deepEqual(await tools.call(TICK, {}, context), { state: 'waiting' });
  assert.deepEqual(calls, [{ name: TICK, args: {}, context }]);
});

test('an empty library is distinct from malformed or inconsistent replies', () => {
  assert.match(roomSummary({ activeRoom: null, rooms: [] }), /没有放映室/);
  const { activeRoom } = mock();
  for (const data of [
    {}, null, { activeRoom: null, rooms: [activeRoom] },
    { activeRoom: { ...activeRoom, lastPositionMs: -1 }, rooms: [] },
    { activeRoom, rooms: [activeRoom, activeRoom] },
    { activeRoom: null, rooms: [{ ...activeRoom, status: 'invalid' }] },
    { activeRoom: { ...activeRoom, mediaTitle: '' }, rooms: [] },
  ]) assert.throws(() => roomSummary(data));
});

test('long room history is bounded and each title stays on one line', () => {
  const past = Array.from({ length: 12 }, (_, i) => ({
    status: 'ended', mediaTitle: '纸\n桥' + i, lastPositionMs: i * 1000,
  }));
  const text = roomSummary({ activeRoom: null, rooms: past });
  assert.equal(text.match(/《纸 桥/g).length, 8);
  assert.match(text, /00:00:07/);
  assert.doesNotMatch(text, /00:00:08/);
  assert.match(text, /更早/);
});
