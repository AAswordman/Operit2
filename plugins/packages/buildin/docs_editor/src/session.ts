import type { ComposeWebViewController } from '../../../../types/v201/compose-dsl';
import { channel, record, type Device, type DocumentInfo, type Identity } from './protocol';

type Member = Pick<Identity, 'session' | 'node'>;

type Space = { currentNodeId: string; nodes: Device[] };

/** Reads device identities from the current Space independently of the originating chat. */
export async function readDeviceSpace(): Promise<Space> {
  return JSON.parse(await toolCall('list_core_nodes', {}));
}

/** Queries every online participant that can host this Space package. */
function participants(space: Space) {
  return space.nodes.filter(peer => peer.reachable && peer.canExecute).map(peer => peer.nodeId);
}

/** Looks up the device confirmed by the peer Office package. */
function identify(space: Space, member: Member): Identity {
  const device = space.nodes.find(item => item.nodeId === member.node);
  if (!device) throw new Error('Unknown document participant');
  const name = device.userName ? `${device.userName} · ${device.displayName}` : device.displayName;
  return { ...member, name };
}

/** Binds a single WebView to the Office main runtime hosting this file. */
export function documentSession(info: DocumentInfo, controller: ComposeWebViewController) {
  let closed = false;
  let connected = false;
  let unbind: (() => void) | undefined;

  /** Stops event delivery and releases the exact tab registered with the main runtime. */
  async function close() {
    closed = true;
    unbind?.();
    unbind = undefined;
    if (!connected) return;
    connected = false;
    await ToolPkg.ipc.call(channel.rooms, { kind: 'close', session: info.id });
  }

  /** Attaches identity labels from the Space roster before forwarding events to the WebView. */
  async function connect(key: string, version: string) {
    if (closed || unbind || info.saveAs) throw new Error('Invalid Office session');
    let space = await readDeviceSpace();
    if (closed) throw new Error('Document closed');
    const member = { node: space.currentNodeId, session: info.id };
    const me = identify(space, member);
    unbind = ToolPkg.ipc.on(channel.peer, async value => {
      if (closed) return false;
      const event = record(value);
      if (event.type === 'joined') {
        space = await readDeviceSpace();
        event.peer = identify(space, event.peer as Member);
      }
      await controller.evaluateJavascript(`window.OfficePeer?.(${JSON.stringify(info.id)},${JSON.stringify(event)})`);
      return true;
    });
    try {
      const nodes = participants(space);
      const peers: Member[] = await ToolPkg.ipc.call(channel.rooms, { kind: 'open', member, key, version, nodes });
      connected = true;
      if (closed) throw new Error('Document closed');
      return { me, peers: peers.map(peer => identify(space, peer)) };
    } catch (error) {
      await close();
      throw error;
    }
  }

  return {
    close,
    connect,
    /** Identifies the local tab independently of any browser-supplied frame. */
    async send(frame: unknown) {
      if (closed || !connected) throw new Error('Document session closed');
      const nodes = record(frame).type === 'save' ? participants(await readDeviceSpace()) : undefined;
      return ToolPkg.ipc.call(channel.rooms, { kind: 'send', session: info.id, frame, nodes });
    },
  };
}
