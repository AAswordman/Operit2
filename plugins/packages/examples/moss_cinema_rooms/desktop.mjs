// Desktop mode owns the cinema for exactly one managed MCP session. Running
// the upstream HTTP server in a worker keeps its logs off the JSON-RPC pipe.
import { isAbsolute, join } from 'node:path';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { isMainThread, parentPort, Worker } from 'node:worker_threads';

const { values: { cinema, port } } = parseArgs({
  options: { cinema: { type: 'string' }, port: { type: 'string' } },
});
const library = process.env.OPERIT_CINEMA_LIBRARY;
if (!cinema || !library || !isAbsolute(library) || !isAbsolute(cinema) ||
    !/^[1-9][0-9]{0,4}$/.test(port) || Number(port) > 65535) {
  throw new Error('Set an absolute OPERIT_CINEMA_LIBRARY, --cinema directory and --port.');
}

if (!isMainThread) {
  process.env.LOCAL_DATA_ROOT = library;
  process.env.PORT = port;
  process.env.OPEN_BROWSER = '0';
  await import(pathToFileURL(join(cinema, 'server.mjs')).href);
  parentPort.once('message', () => process.emit('SIGTERM'));
} else {
  const host = new Worker(new URL(import.meta.url), {
    argv: process.argv.slice(2), stdout: true, stderr: true,
  });
  host.stderr.pipe(process.stderr, { end: false });
  const output = createInterface({ input: host.stdout });
  let closing = false;
  function stop() {
    if (closing) return;
    closing = true;
    host.postMessage('stop');
  }
  process.stdin.once('end', stop);
  process.once('SIGTERM', stop);
  process.once('SIGINT', stop);
  host.once('exit', code => {
    if (!closing || code !== 0) process.exitCode = 1;
    process.stdin.destroy();
  });
  try {
    await new Promise((resolve, reject) => {
      output.on('line', line => {
        if (line === `Open: http://127.0.0.1:${port}`) resolve();
      });
      output.once('close', () => reject(new Error('Cinema exited before opening the requested port.')));
      host.once('error', reject);
    });
    await import('./server.mjs');
  } catch (error) {
    await host.terminate();
    throw error;
  }
}
