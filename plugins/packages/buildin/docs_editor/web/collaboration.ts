import type { Assistant } from './assistant';
import * as Y from 'yjs';
import { Awareness, removeAwarenessStates } from 'y-protocols/awareness';
import { maxBase64, type DocumentInfo, type Identity } from '../src/protocol';
import { base64, type Bytes, type Editor, type SlideEdit } from './editor';

export interface SessionHost {
  disconnect(): Promise<void>;
  connect(key: string, version: string): Promise<{ me: Identity; peers: Identity[] }>;
  send(value: object): Promise<boolean>;
  inspectVersion(): Promise<number>;
  readPart(offset: number): Promise<string>;
  acceptVersion(verified: boolean): Promise<boolean>;
}

type Event = { type: 'joined'; peer: Identity } | { type: 'left'; session: string }
  | { type: 'data'; session: string; data: string; more: boolean } | { type: 'saved'; version: string; session: string }
  | { type: 'disconnected'; reason: string };
type Packet = { kind: 'initial'; state: string; deck?: string; dirty: boolean; clocks: Record<string, number> }
  | { kind: 'presence'; state: Record<string, unknown> | null; client: number }
  | { kind: 'update'; update: string; clock: number; ai?: boolean }
  | { kind: 'slides'; base: string; edited: string; clock: number; ai?: SlideEdit }
  | { kind: 'checkpoint'; stamp: string };

export interface Collaboration {
  ydoc: Y.Doc;
  provider: { awareness: Awareness; synced: true };
  user: ReturnType<typeof user>;
  joining: boolean;
  hasPeers(): boolean;
  slides(base: Bytes, edited: Bytes, ai?: SlideEdit): void;
  fail(reason: unknown): void;
}

declare global {
  interface Window { OfficePeer?: (id: string, event: Event) => void }
}

/** Identifies a VFS file or one exact binary revision without exposing paths to peer discovery. */
async function digest(bytes: Bytes): Promise<string> {
  const hash = await crypto.subtle.digest('SHA-256', bytes);
  return [...new Uint8Array(hash)].map(n => n.toString(16).padStart(2, '0')).join('');
}

/** Decodes one binary update after the last ordered frame has arrived. */
function decode(value: string): Bytes {
  const data = atob(value);
  const bytes = new Uint8Array(data.length);
  for (let i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
  return bytes;
}

/** Uses the same stable identity and color on every participating screen. */
function user(peer: Identity) {
  const palette = ['#0765b4', '#b03667', '#05795b', '#9248bd', '#bc5215', '#036e81'];
  let index = 0;
  for (const char of peer.node) index = (index * 31 + char.charCodeAt(0)) >>> 0;
  return { name: peer.name, email: `${peer.node}@operit.local`, color: palette[index % palette.length] };
}

/** Exchanges Yjs changes, slide proposals and ephemeral cursor states over one ordered device channel. */
export async function collaborate(host: SessionHost, info: DocumentInfo, identity: string, source: Bytes, chunkSize: number, assistant: Assistant,
  dirty: () => boolean, markSaved: () => void, report: (reason: unknown) => void) {
  const peers = new Map<string, Identity>();
  const clients = new Map<string, number>();
  const fragments = new Map<string, string>();
  const clocks = new Map<string, number>();
  const checkpoints = new Map<string, string>();
  const waiting: Event[] = [];
  const pending: [Identity, Packet][] = [];
  const roster = document.querySelector<HTMLElement>('#participants')!;
  /** Hashes bounded views so Web Crypto never clones a whole large document. */
  async function fingerprint(file: Bytes) {
    const block = chunkSize / 4 * 3;
    const hashes = new Uint8Array(Math.ceil(file.length / block) * 32);
    for (let i = 0; i < file.length; i += block) {
      hashes.set(new Uint8Array(await crypto.subtle.digest('SHA-256', file.subarray(i, i + block))), i / block * 32);
    }
    return digest(hashes);
  }
  let version = await fingerprint(source);
  const key = await digest(new TextEncoder().encode(identity));
  const ydoc = new Y.Doc();
  const awareness = new Awareness(ydoc);
  let baseline = version;
  let editor: Editor | undefined;
  let output = Promise.resolve();
  let input = Promise.resolve();
  let disconnected = false;
  let heartbeat: ReturnType<typeof setInterval> | undefined;
  let joinTimer: ReturnType<typeof setTimeout> | undefined;
  let closing: Promise<void> | undefined;
  let initial: ((packet: Extract<Packet, {kind: 'initial'}>) => void) | undefined;
  let rejectJoin: ((reason: unknown) => void) | undefined;
  let started = false;
  let seeding = false;
  let ownClock = 0;

  /** Removes remote cursor state immediately when a Watch ends. */
  function leave(session: string) {
    const client = clients.get(session);
    if (client !== undefined) removeAwarenessStates(awareness, [client], 'remote');
    clients.delete(session);
    peers.delete(session);
    fragments.delete(session);
    checkpoints.delete(session);
    render();
  }

  /** Releases the WebView and host halves on every exit, including partial startup. */
  function close(): Promise<void> {
    if (closing) return closing;
    disconnected = true;
    clearInterval(heartbeat);
    clearTimeout(joinTimer);
    if (window.OfficePeer === onPeer) delete window.OfficePeer;
    window.removeEventListener('pagehide', onPageHide);
    rejectJoin?.(new Error('Office session closed'));
    initial = rejectJoin = undefined;
    waiting.length = pending.length = 0;
    for (const id of peers.keys()) leave(id);
    ydoc.destroy();
    closing = host.disconnect();
    return closing;
  }

  /** Stops delivery before the host removes the WebView. */
  function onPageHide() { void close().catch(report); }

  /** Preserves the initiating error while releasing the failed session. */
  function fail(reason: unknown) {
    if (disconnected) return;
    rejectJoin?.(reason);
    void close().catch(report);
    report(reason);
  }

  /** Serializes writes because the SDK permits one outstanding send per channel. */
  function enqueue(operation: () => Promise<void>) {
    output = output.then(async () => {
      if (disconnected) throw new Error('Document disconnected');
      await operation();
    });
    void output.catch(fail);
    return output;
  }

  /** Splits a logical message below the bridge and Link frame limits. */
  function send(packet: Packet, to?: string) {
    if (peers.size <= 1 || disconnected) return;
    const json = JSON.stringify(packet);
    void enqueue(async () => {
      for (let i = 0; i < json.length;) {
        let end = i + 60000;
        if (/[\uD800-\uDBFF]/.test(json.charAt(end - 1))) end--;
        await host.send({ type: 'data', to: to ?? null, data: json.slice(i, end), more: end < json.length });
        i = end;
      }
    });
  }

  /** Sends a current cursor on join even when the user has stopped typing. */
  function presence(to?: string) {
    send({ kind: 'presence', client: ydoc.clientID, state: awareness.getLocalState() }, to);
  }

  /** Tracks only document mutations, never cursor movement or roster changes. */
  function advance() {
    clocks.set(info.id, ++ownClock);
    return ownClock;
  }

  /** Compares the exact set of edits observed at the start of a save. */
  function stamp() { return JSON.stringify([...clocks].sort(([a], [b]) => a.localeCompare(b))); }

  /** Publishes the live state only after the first editor has seeded its local document. */
  async function welcome(peer: Identity) {
    if (!editor) return;
    const first = peers.keys().next().value;
    if (first === info.id) {
      seeding = true;
      let snapshot: Bytes | void;
      try { snapshot = await editor.share?.(); } finally { seeding = false; }
      const deck = snapshot ? base64(snapshot) : undefined;
      send({ kind: 'initial', state: base64(Y.encodeStateAsUpdate(ydoc)), dirty: dirty(), clocks: Object.fromEntries(clocks), deck }, peer.session);
    }
    presence(peer.session);
  }

  /** Applies cursor data with the node name from the router, ignoring names supplied in the packet. */
  function showCursor(peer: Identity, packet: Extract<Packet, {kind: 'presence'}>) {
    const id = packet.client;
    if (!Number.isSafeInteger(id) || id === ydoc.clientID || [...clients].some(([key, value]) => key !== peer.session && value === id)) return;
    const known = awareness.states.has(id);
    clients.set(peer.session, id);
    if (!packet.state) { removeAwarenessStates(awareness, [id], 'remote'); return; }
    awareness.states.set(id, { ...packet.state, user: user(peer) });
    awareness.meta.set(id, { clock: (awareness.meta.get(id)?.clock ?? 0) + 1, lastUpdated: Date.now() });
    const changes = { added: known ? [] : [id], updated: known ? [id] : [], removed: [] };
    awareness.emit('change', [changes, 'remote']);
    awareness.emit('update', [changes, 'remote']);
  }

  /** Integrates ordered messages, retaining deltas that arrive during editor startup. */
  async function apply(peer: Identity, packet: Packet) {
    if (packet.kind === 'initial') {
      if (peer.session === peers.keys().next().value) initial?.(packet);
      return;
    }
    if (!editor) { pending.push([peer, packet]); return; }
    if (!peers.has(peer.session)) return;
    if (packet.kind === 'presence') { showCursor(peer, packet); return; }
    if (packet.kind === 'checkpoint') { checkpoints.set(peer.session, packet.stamp); return; }
    if (packet.clock <= (clocks.get(peer.session) ?? 0)) return;
    clocks.set(peer.session, packet.clock);
    if (packet.kind === 'update') {
      const applyUpdate = () => Y.applyUpdate(ydoc, decode(packet.update), 'remote');
      if (packet.ai) assistant.run(applyUpdate, `AI · ${peer.name}`);
      else applyUpdate();
    }
    if (packet.kind === 'slides') await editor.mergeSlides?.(decode(packet.base), decode(packet.edited), peer.name, packet.ai);
  }

  /** Handles server announcements separately from client data. */
  async function receive(event: Event) {
    switch (event.type) {
      case 'joined':
        peers.set(event.peer.session, event.peer);
        render();
        await welcome(event.peer);
        break;
      case 'left':
        leave(event.session);
        break;
      case 'disconnected': fail(new Error(event.reason)); break;
      case 'saved':
        version = event.version;
        if (checkpoints.get(event.session) === stamp()) markSaved();
        break;
      case 'data': {
        const peer = peers.get(event.session);
        if (!peer) break;
        const data = (fragments.get(event.session) ?? '') + event.data;
        if (data.length > 2 * maxBase64 + 65536) throw new Error('Shared document update is too large');
        if (event.more) fragments.set(event.session, data);
        else {
          fragments.delete(event.session);
          await apply(peer, JSON.parse(data));
        }
      }
    }
  }

  /** Shows other participants without adding a separate sharing action. */
  function render() {
    const names = [...peers.values()].filter(peer => peer.session !== info.id).map(peer => peer.name).join(' · ');
    roster.parentElement!.hidden = !names;
    roster.textContent = names;
    roster.parentElement!.title = names;
  }

  /** Dispatches asynchronously so applying a remote operation cannot reenter the WebView bridge. */
  function dispatch(event: Event) {
    input = input.then(() => { if (!disconnected) return receive(event); }).catch(fail);
  }

  /** Queues announcements that race the initial roster. */
  function onPeer(id: string, event: Event) {
    if (id !== info.id || disconnected) return;
    if (started) dispatch(event); else waiting.push(event);
  }
  window.OfficePeer = onPeer;
  window.addEventListener('pagehide', onPageHide);
  let bytes = source, unsaved = false;
  let options: Collaboration;
  try {
    const connected = await host.connect(key, version);
    if (disconnected) throw new Error('Office session closed');
    const joining = connected.peers.length > 0;
    for (const peer of [...connected.peers, connected.me]) peers.set(peer.session, peer);
    render();
    options = {
      ydoc, provider: { awareness, synced: true }, user: user(connected.me), joining, fail, hasPeers: () => peers.size > 1,
      slides: (base, edited, ai) => { if (peers.size > 1) send({ kind: 'slides', base: base64(base), edited: base64(edited), clock: advance(), ai }); },
    };
    awareness.setLocalStateField('user', options.user);
    awareness.on('update', (_changes: unknown, origin: unknown) => { if (origin === 'local' && peers.size > 1) presence(); });
    ydoc.on('update', (update: Uint8Array, origin: unknown) => {
      if (origin !== 'remote' && !seeding && peers.size > 1) send({ kind: 'update', update: base64(update), clock: advance(), ai: !!assistant.author });
    });
    heartbeat = setInterval(() => {
      void enqueue(async () => { await host.send({ type: 'ping' }); });
    }, 12000);
    started = true;
    if (joining) {
      const seed = await new Promise<Extract<Packet, {kind: 'initial'}>>((resolve, reject) => {
        rejectJoin = reject;
        joinTimer = setTimeout(() => reject(new Error('Timed out joining shared document')), 30000);
        initial = packet => { clearTimeout(joinTimer); resolve(packet); };
        waiting.splice(0).forEach(dispatch);
      });
      initial = undefined;
      rejectJoin = undefined;
      Y.applyUpdate(ydoc, decode(seed.state), 'remote');
      for (const [id, clock] of Object.entries(seed.clocks)) clocks.set(id, clock);
      if (seed.deck) bytes = decode(seed.deck);
      unsaved = seed.dirty;
    } else waiting.splice(0).forEach(dispatch);
  } catch (error) {
    await close().catch(report);
    throw error;
  }

  return {
    options, bytes, unsaved, close,
    /** Delivers pending edits after the editor has mounted its own collaboration binding. */
    async ready(surface: Editor) {
      if (disconnected) throw new Error('Office session closed');
      editor = surface;
      input = input.then(async () => {
        for (const [peer, packet] of pending.splice(0)) await apply(peer, packet);
        const order = [...peers.keys()];
        for (const id of order.slice(order.indexOf(info.id) + 1)) await welcome(peers.get(id)!);
        if (peers.size > 1) presence();
      });
      await input;
    },
    /** Serializes file writes and verifies the last acknowledged revision before accepting an updated baseline. */
    async save(bytes: Bytes, write: () => Promise<boolean>) {
      const receipt = stamp();
      let granted = false;
      await enqueue(async () => { granted = await host.send({ type: 'save', version }); });
      if (!granted) throw new Error('Another editor is saving this document. Try again.');
      let committed: string | undefined;
      try {
        if (baseline !== version) {
          const length = await host.inspectVersion();
          let verified = false;
          try {
            const block = chunkSize / 4 * 3;
            const hashes = new Uint8Array(Math.ceil(length / block) * 32);
            for (let offset = 0; offset < length; offset += block) {
              const part = decode(await host.readPart(offset / 3 * 4));
              hashes.set(new Uint8Array(await crypto.subtle.digest('SHA-256', part)), offset / block * 32);
            }
            verified = await digest(hashes) === version;
            if (!verified) throw new Error('The shared file changed or has not synced yet.');
            baseline = version;
          } finally { await host.acceptVersion(verified); }
        }
        if (!await write()) return false;
        committed = await fingerprint(bytes);
        baseline = version = committed;
        send({ kind: 'checkpoint', stamp: receipt });
        return true;
      } finally {
        await enqueue(async () => { await host.send({ type: 'release', version: committed ?? null }); });
      }
    },
  };
}
