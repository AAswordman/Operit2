// Open Watch Cinema's public registry is broader than the query that MOSS uses.
// Keep discovery and dispatch in agreement even for direct CLI tool calls.
export const MANAGE = 'cinema_manage';
export const TICK = 'open_watch_cinema_tick';

const object = value => value !== null && typeof value === 'object' && !Array.isArray(value);

function describeRoom(row) {
  if (!object(row) || !['active', 'ended'].includes(row.status) ||
      typeof row.mediaTitle !== 'string' || !row.mediaTitle.trim() ||
      !Number.isSafeInteger(row.lastPositionMs) || row.lastPositionMs < 0) {
    throw new TypeError('Invalid Open Watch Cinema room');
  }
  const title = [...row.mediaTitle.replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/gu, ' ').trim()]
    .slice(0, 100).join('');
  if (!title) throw new TypeError('Missing film title');
  const seconds = Math.floor(row.lastPositionMs / 1000);
  const time = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60]
    .map(part => String(part).padStart(2, '0')).join(':');
  return `《${title}》 · ${time}`;
}

// The server includes the active session in both fields. Don't count it twice.
// Only titles and playback positions leave this connector, never session IDs or paths.
export function roomSummary(list) {
  if (!object(list) || !Array.isArray(list.rooms) ||
      !(list.activeRoom === null || list.activeRoom?.status === 'active')) {
    throw new TypeError('Invalid Open Watch Cinema response');
  }
  if (list.rooms.some(row => !object(row) || !['active', 'ended'].includes(row.status))) {
    throw new TypeError('Invalid Open Watch Cinema room list');
  }
  const active = list.rooms.filter(row => row.status === 'active');
  if (active.length > 1 || (active.length && (!list.activeRoom || active[0].id !== list.activeRoom.id))) {
    throw new TypeError('Inconsistent active room');
  }
  const lines = [];
  if (list.activeRoom !== null) lines.push('当前放映：' + describeRoom(list.activeRoom));
  const past = list.rooms.filter(row => row.status === 'ended');
  if (past.length) {
    if (!lines.length) lines.push('当前没有正在放映的影片。');
    lines.push('最近结束的放映');
    for (const row of past.slice(0, 8)) lines.push('· ' + describeRoom(row));
    if (past.length > 8) lines.push('在影院的放映记录中可以查看更早的场次。');
  }
  if (!lines.length) return '影院已连接，目前没有放映室。在提供服务的设备上打开 Open Watch Cinema，选择影片并开启放映即可。';
  return lines.join('\n');
}

export function cinemaTools(registry, cinemaError) {
  const tick = registry.definitions.find(tool => tool.name === TICK);
  const manage = registry.definitions.find(tool => tool.name === MANAGE);
  if (!tick || !manage?.inputSchema?.properties?.action?.enum?.includes('list_rooms')) {
    throw new Error('This version of Open Watch Cinema lacks the required tools.');
  }
  const definition = {
    name: MANAGE, description: 'List the active screening and recent rooms on this device.',
    inputSchema: {
      type: 'object', additionalProperties: false, required: ['action'],
      properties: { action: { type: 'string', enum: ['list_rooms'] } },
    },
  };
  return {
    definitions: [tick, definition],
    async call(name, args, context) {
      if (!object(args)) throw cinemaError('INVALID_ARGUMENTS', 'Expected an object.');
      // Preserve the real viewer-bound tick for standard MCP clients. The MOSS
      // catalog only admits cinema_manage(list_rooms) as a Space operation.
      if (name === TICK && Object.keys(args).length === 0) return registry.call(TICK, {}, context);
      if (name !== MANAGE || Object.keys(args).length !== 1 ||
          !Object.hasOwn(args, 'action') || args.action !== 'list_rooms') {
        throw cinemaError('INVALID_ACTION', 'This connection lists rooms only.');
      }
      const list = await registry.call(MANAGE, { action: 'list_rooms' }, context);
      return { mcpContent: [{ type: 'text', text: roomSummary(list) }] };
    },
  };
}
