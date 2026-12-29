// Import the installed Open Watch Cinema distribution. No project files or
// device credentials are copied into its catalog or sent across the Space.
import { parseArgs } from 'node:util';
import { isAbsolute, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { cinemaTools } from './rooms.mjs';

const { values } = parseArgs({
  options: { cinema: { type: 'string' }, port: { type: 'string' } },
});
if (!values.cinema || !isAbsolute(values.cinema) ||
    !/^[1-9][0-9]{0,4}$/.test(values.port) || Number(values.port) > 65535) {
  throw new Error('Usage: node server.mjs --cinema <absolute Open Watch Cinema directory> --port <loopback port>');
}
const modules = pathToFileURL(join(values.cinema, 'mcp') + '/');
const load = name => import(new URL(name, modules));
const [
  { createCinemaClient }, { createViewingSession }, { createToolRegistry },
  { createMcpProtocol, startStdio }, { DEFAULT_TICK_LIMITS }, validation, guidance,
] = await Promise.all([
  load('runtime/cinema-client.mjs'), load('viewing/viewing-session.mjs'), load('tools/index.mjs'),
  load('runtime/protocol.mjs'), load('runtime/configuration.mjs'), load('runtime/validation.mjs'),
  load('viewing/viewing-guidance.mjs'),
]);

const api = createCinemaClient({
  urls: [`http://127.0.0.1:${values.port}`],
  fetchImpl: (url, init) => fetch(url, { ...init, redirect: 'error' }),
});
const session = createViewingSession({ cinemaRequest: api.cinemaRequest });
const upstream = createToolRegistry({
  ...api, ...session, ...validation, ...guidance, DEFAULT_TICK_LIMITS,
  enableControl: true, enableHistory: false,
  CATCHUP_TIME_BUDGET_MS: 15000, IMAGE_BUDGET_BYTES: 1024 * 1024,
});
const scope = 'This integration lists local screenings. Viewing ticks use the profile selected by the viewer. It cannot manage playback, post messages or edit the library.';
const protocol = createMcpProtocol({
  toolRegistry: cinemaTools(upstream, validation.cinemaError),
  watchSkillText: scope,
});
// Check the actual cinema on initialization. A missing cinema must not
// advertise a working tool directory just because the adapter is running.
await api.discoverCinema();
startStdio({
  ...protocol,
  async handleRequest(message) {
    const response = await protocol.handleRequest(message);
    if (message.method === 'initialize' && response?.result) response.result.instructions = scope;
    return response;
  },
});
