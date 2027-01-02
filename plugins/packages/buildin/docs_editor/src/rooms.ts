import { channel, record, text, type Identity } from './protocol';

type Member = Pick<Identity, 'session' | 'node'>;
type Registration = Member & { key: string; version: string; ticket: string };
type Local = { member: Registration; context: string; host?: string };
type Client = { member: Registration; seen: number; delivery: Promise<void> };
type Room = { members: Map<string, Client>; version: string; writer?: string };
type Open = { kind: 'open'; member: Member; key: string; version: string; nodes: string[] };
type Request = Open | { kind: 'send'; session: string; frame: unknown; nodes?: string[] } | { kind: 'close'; session: string };
const locals = new Map<string, Local>();
const rooms = new Map<string, Room>();

/** Checks a per-tab capability held only by the two Office main runtimes. */
function matches(client: Registration, member: Registration) {
  return client.ticket === member.ticket && client.node === member.node && client.key === member.key;
}

/** Releases the writer and removes the room when the last member leaves. */
async function remove(room: Room, member: Registration) {
  if (!room.members.delete(member.session)) return;
  if (room.writer === member.session) delete room.writer;
  if (!room.members.size) rooms.delete(member.key);
  else await publish(room, member.session, { type: 'left', session: member.session });
}

/** Preserves frame order per recipient and applies backpressure to large snapshots. */
async function publish(room: Room, sender: string, event: object, to?: string): Promise<void> {
  const deliveries: Promise<void>[] = [];
  for (const client of room.members.values()) {
    const { member } = client;
    if (member.session === sender || (to && member.session !== to)) continue;
    client.delivery = client.delivery.then(async () => {
      if (room.members.get(member.session) === client) await OfficeRooms.deliver(member.node, member, event);
    });
    deliveries.push(client.delivery.catch(() => remove(room, member)));
  }
  await Promise.all(deliveries);
}

/** Retires tabs that vanished without a close notification. */
async function current(key: string) {
  const room = rooms.get(key);
  if (room) for (const client of room.members.values()) {
    if (client.seen < Date.now() - 45000) await remove(room, client.member);
  }
  return rooms.get(key);
}

/** Only these methods are callable on another Space installation of Office. */
class OfficeRooms {
  /** Finds a live host or a simultaneous open without transferring paths or contents. */
  @ToolPkg.route({ target: 0 })
  static async locate(node: string, key: string) {
    if (await current(key)) return { host: node };
    const local = [...locals.values()].find(item => item.member.key === key && item.member.node === node);
    if (!local) return null;
    return local.host ? { host: local.host } : { opening: node };
  }

  /** Verifies membership on the claimed node before admitting a new participant. */
  @ToolPkg.route({ target: 0 })
  static async confirm(node: string, member: Registration) {
    const local = locals.get(member.session);
    return !!local && node === member.node && matches(local.member, member) && local.member.version === member.version;
  }

  /** Sends an event only to the specific UI that opened this document. */
  @ToolPkg.route({ target: 0 })
  static async deliver(node: string, member: Registration, event: object) {
    const local = locals.get(member.session);
    if (!local || node !== member.node || !matches(local.member, member)) throw new Error('Unknown Office editor');
    return ToolPkg.ipc.call(channel.peer, event, { targetRuntime: 'ui', targetContextKey: local.context });
  }

  /** Admits a verified editor and returns the ordered roster for initial synchronization. */
  @ToolPkg.route({ target: 0 })
  static async join(_host: string, member: Registration): Promise<Member[]> {
    if (!await OfficeRooms.confirm(member.node, member)) throw new Error('Unregistered Office editor');
    const { key, session, version, node } = member;
    let room = rooms.get(key);
    if (!room) {
      room = { members: new Map(), version };
      rooms.set(key, room);
    }
    if (version !== room.version) throw new Error('The shared file version differs. Sync and reopen the file.');
    if (room.members.has(session) || room.members.size >= 32) throw new Error('Office session already open or full');
    const peers = [...room.members.values()].map(({ member: { session, node } }) => ({ session, node }));
    room.members.set(session, { member, seen: Date.now(), delivery: Promise.resolve() });
    await publish(room, session, { type: 'joined', peer: { node, session } });
    return peers;
  }

  /** Relays edits and serializes saves against the last acknowledged revision. */
  @ToolPkg.route({ target: 0 })
  static async send(_host: string, member: Registration, value: unknown): Promise<boolean> {
    const { key, session } = member;
    const room = await current(key);
    const client = room?.members.get(session);
    if (!room || !client || !matches(client.member, member)) throw new Error('Document session ended');
    client.seen = Date.now();
    const frame = record(value);
    switch (frame.type) {
      case 'ping': return true;
      case 'data':
        await publish(room, session, { type: 'data', session, data: text(frame.data, 'frame', 60000), more: frame.more === true },
          frame.to === null ? undefined : text(frame.to, 'recipient', 128));
        return true;
      case 'save':
        if (room.writer || room.version !== frame.version) return false;
        room.writer = session;
        return true;
      case 'release':
        if (room.writer !== session) throw new Error('Invalid Office save lease');
        delete room.writer;
        if (frame.version !== null) {
          room.version = text(frame.version, 'saved version', 64);
          await publish(room, session, { type: 'saved', session, version: room.version });
        }
        return true;
      case 'leave': await remove(room, member); return true;
      default: throw new Error('Invalid Office frame');
    }
  }
}

/** Requires every participating device to answer before choosing or confirming a host. */
async function discover(key: string, nodes: string[]) {
  const answers = await Promise.all(nodes.map(node => OfficeRooms.locate(node, key)));
  const hosts = new Set<string>();
  const opening: string[] = [];
  for (const answer of answers) {
    if (answer === null) continue;
    if (answer.host) hosts.add(answer.host);
    else if (answer.opening) opening.push(answer.opening);
    else throw new Error('Invalid Office room response');
  }
  if (hosts.size > 1) throw new Error('Conflicting Office rooms. Close and reopen the document.');
  const [host] = hosts;
  return { host, opening };
}

/** Registers before discovery so concurrent opens can see each other. */
async function open(context: string, request: Open) {
  const { key, version, nodes } = request;
  const member = { ...request.member, key, version, ticket: CryptoJS.binary.randomHex(32) };
  if (locals.has(member.session)) throw new Error('Duplicate editor');
  const local: Local = { member, context };
  locals.set(member.session, local);
  try {
    const { host: active, opening } = await discover(key, nodes);
    const host = active ?? opening.sort()[0];
    if (!host || !nodes.includes(host)) throw new Error('Cannot confirm the Office room host');
    const peers = await OfficeRooms.join(host, member);
    local.host = host;
    // A peer may have opened between the first probe and admission.
    if (!peers.length && nodes.length > 1 && (await discover(key, nodes)).host !== host) {
      throw new Error('Cannot confirm the Office room host');
    }
    return peers;
  } catch (error) {
    locals.delete(member.session);
    if (local.host) await OfficeRooms.send(local.host, member, { type: 'leave' });
    throw error;
  }
}

/** Keeps UI registration and credentials inside the local plugin. */
export function registerRooms() {
  ToolPkg.ipc.on<Request, unknown>(channel.rooms, async (request, meta) => {
    const context = meta.callerContextKey;
    if (!context) throw new Error('Missing Office context');
    if (request.kind === 'open') return open(context, request);
    const local = locals.get(request.session);
    if (!local?.host || local.context !== context) throw new Error('Unknown editor context');
    if (request.kind === 'send' && record(request.frame).type === 'save') {
      if (!request.nodes) throw new Error('Missing Office device roster');
      const { host } = await discover(local.member.key, request.nodes);
      if (host !== local.host) throw new Error('Office room host changed. Reopen the document.');
    }
    if (request.kind === 'close') locals.delete(request.session);
    return OfficeRooms.send(local.host, local.member, request.kind === 'close' ? { type: 'leave' } : request.frame);
  });
}
