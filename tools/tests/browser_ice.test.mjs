import assert from 'node:assert/strict';
import test from 'node:test';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import {stripTypeScriptTypes} from 'node:module';
import { createBrowserIceHost } from '../../apps/flutter/app/web/runtime/src/browser_ice.ts';
import { createBrowserIceClient } from '../../apps/flutter/app/web/runtime/src/browser_ice_client.ts';

class Channel {
  readyState = 'connecting';
  bufferedAmount = 0;
  sent = [];
  /** Records the browser's binary output for exact preservation assertions. */
  send(bytes) { this.sent.push(Uint8Array.from(bytes)); }
  /** Models the browser close event and invalidates future sends. */
  close() { this.readyState = 'closed'; this.onclose?.(); }
}
class Peer {
  static instances = [];
  iceGatheringState = 'complete';
  connectionState = 'new';
  channel = new Channel();
  /** Captures configuration without making operating-system network calls. */
  constructor(configuration) { this.configuration = configuration; Peer.instances.push(this); }
  /** Verifies the production provider requests reliable ordered negotiated channels. */
  createDataChannel(label, configuration) {
    assert.equal(label, 'operit-link');
    assert.deepEqual(configuration, {negotiated: true, id: 0, ordered: true});
    return this.channel;
  }
  /** Returns a deterministic description for callback bridge tests. */
  async createOffer() { return {type: 'offer', sdp: 'test-offer'}; }
  /** Returns the answering side's matching description. */
  async createAnswer() { return {type: 'answer', sdp: 'test-answer'}; }
  /** Stores the gathered local description used by the provider. */
  async setLocalDescription(value) { this.localDescription = value; }
  /** Marks the data channel ready after the answer is applied. */
  async setRemoteDescription(value) {
    if (value.type === 'answer') { this.channel.readyState = 'open'; this.channel.onopen?.(); }
  }
  /** Records cancellation so resource ownership can be checked. */
  close() { this.connectionState = 'closed'; }
}

/** Installs only the browser capabilities owned by this provider. */
function environment() {
  globalThis.RTCPeerConnection = Peer;
  globalThis.addEventListener = () => {};
  Peer.instances = [];
  const host = createBrowserIceHost();
  let polls = 0;
  const backend = {...host, poll(id) { polls++; return host.poll(id); }};
  globalThis.__operitHost = {ice: backend};
  return {host, client: createBrowserIceClient(), polls: () => polls};
}

/** Advances queued JS callbacks without a polling or timeout loop. */
const turn = () => new Promise(resolve => setImmediate(resolve));

test('worker bridge wakes on descriptions, preserves bytes, and sleeps when idle', async () => {
  const {client, polls} = environment();
  let described;
  const description = new Promise(resolve => { described = resolve; });
  const received = [];
  const states = [];
  client.startIce(1, ['stun:127.0.0.1:37197'], undefined, bytes => received.push(bytes),
    value => states.push(value), described, () => {});
  assert.equal(await description, 'test-offer');
  await client.answerIce(1, 'test-answer');
  assert.ok(states.includes(1));
  const channel = Peer.instances[0].channel;
  for (let index = 0; index < 100; index++) {
    channel.onmessage({data: new Uint8Array([index, 255]).buffer});
  }
  await turn();
  assert.equal(received.length, 100);
  received.forEach((bytes, index) => assert.deepEqual(bytes, new Uint8Array([index, 255])));
  assert.equal(client.sendIce(1, new Uint8Array([0, 255, 42])), true);
  assert.deepEqual(channel.sent[0], new Uint8Array([0, 255, 42]));
  const idle = polls();
  await turn(); await turn();
  assert.equal(polls(), idle, 'idle channels must not poll the main thread');
  client.closeIce(1);
  assert.equal(Peer.instances[0].connectionState, 'closed');
});

test('buffer backpressure wakes writers and cancellation disarms callbacks', async () => {
  const {client, host} = environment();
  let described;
  const description = new Promise(resolve => { described = resolve; });
  let writable;
  const drained = new Promise(resolve => { writable = resolve; });
  client.startIce(2, [], undefined, () => {}, () => {}, described, writable);
  await description;
  await client.answerIce(2, 'test-answer');
  const channel = Peer.instances[0].channel;
  channel.bufferedAmount = 256 * 1024 + 1;
  assert.equal(client.sendIce(2, new Uint8Array([1])), false);
  channel.bufferedAmount = 0;
  channel.onbufferedamountlow();
  await drained;
  assert.equal(client.sendIce(2, new Uint8Array([1])), true);
  client.closeIce(2); client.closeIce(2);
  assert.equal(channel.onmessage, null);
  assert.throws(() => host.poll(2), /closed/);
  assert.throws(() => client.sendIce(2, new Uint8Array([1])), /closed/);
});

test('invalid binary frames terminate the channel and never enter Core', async () => {
  const {client} = environment();
  let described;
  const description = new Promise(resolve => { described = resolve; });
  const received = [], states = [];
  client.startIce(3, [], undefined, bytes => received.push(bytes), value => states.push(value), described, () => {});
  await description;
  Peer.instances[0].channel.onmessage({data: 'unexpected text'});
  await turn();
  assert.equal(received.length, 0);
  assert.ok(states.includes(2));
  client.closeIce(3);
});

test('worker ICE proxy retains its creating page when later Core calls use another page', () => {
  const worker = readFileSync(new URL('../../apps/flutter/app/web/runtime/src/operit_runtime_worker.ts', import.meta.url), 'utf8');
  const start = worker.indexOf('function mainHostModule(');
  const end = worker.indexOf('/** Services guest filesystem', start);
  const calls = [];
  const context = vm.createContext({mainHostModules: new Map(), callMainHost: (...args) => calls.push(args)});
  vm.runInContext(stripTypeScriptTypes(worker.slice(start, end)), context);
  vm.runInContext(`
    const first = mainHostModule('ice', 'page-a');
    const second = mainHostModule('ice', 'page-b');
    first.start(1);
    second.start(2);
    first.poll(1);
    mainHostModule('webVisit').visitWeb('url');
  `, context);
  assert.deepEqual(calls.map(call => [call[1], call[3]]), [
    ['start', 'page-a'], ['start', 'page-b'], ['poll', 'page-a'], ['visitWeb', undefined],
  ]);
});
