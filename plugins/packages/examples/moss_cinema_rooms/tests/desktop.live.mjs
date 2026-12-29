import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { createServer } from 'node:net';
import assert from 'node:assert/strict';
import { test } from 'node:test';

const cinema = resolve(process.argv[2]);
const entry = fileURLToPath(new URL('../desktop.mjs', import.meta.url));

async function freePort() {
  const server = createServer();
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const { port } = server.address();
  server.close();
  await once(server, 'close');
  return String(port);
}

test('desktop owns its loopback port, publishes genuine tools and shuts down with the MCP', {timeout: 45000}, async t => {
  const library = await mkdtemp(join(tmpdir(), 'operit-cinema-desktop-'));
  t.after(() => rm(library, {recursive:true, force:true}));
  const port = await freePort();
  const child = spawn(process.execPath, [entry, '--cinema', cinema, '--port', port], {
    env: {...process.env, OPERIT_CINEMA_LIBRARY: library}, windowsHide:true,
  });
  let diagnostics = '';
  child.stderr.on('data', data => { diagnostics += data; });
  const closed = once(child, 'close');
  t.after(async () => {
    if (child.exitCode === null) child.kill();
    await closed;
  });
  const lines = createInterface({input:child.stdout})[Symbol.asyncIterator]();
  let next = 0;
  async function call(method, params = {}) {
    const id = ++next;
    child.stdin.write(JSON.stringify({jsonrpc:'2.0', id, method, params}) + '\n');
    const line = await lines.next();
    assert.ok(!line.done, diagnostics);
    const reply = JSON.parse(line.value);
    assert.equal(reply.id, id);
    assert.equal(reply.error, undefined);
    return reply.result;
  }
  const init = await call('initialize', {protocolVersion:'2024-11-05', capabilities:{}});
  assert.equal(init.serverInfo.name, 'open-watch-cinema');
  child.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
  const list = await call('tools/list');
  assert.deepEqual(list.tools.map(item => item.name), ['open_watch_cinema_tick', 'cinema_manage']);
  assert.deepEqual(await call('ping'), {});
  const use = (name, args) => call('tools/call', {name, arguments:args});
  const empty = await use('cinema_manage', {action:'list_rooms'});
  assert.match(empty.content[0].text, /影院已连接，目前没有放映室/);
  for (const action of ['open_room','end_room','rescan','prepare_ai']) {
    assert.equal((await use('cinema_manage', {action})).isError, true);
  }
  assert.equal((await use('cinema_post_message', {})).isError, true);
  const url = 'http://127.0.0.1:' + port;
  const resp = await fetch(url + '/api/health');
  assert.equal(resp.headers.get('x-open-watch-cinema'),'open-watch-cinema');
  assert.equal((await resp.json()).mediaCount, 0);
  child.stdin.end();
  const [code] = await closed;
  assert.equal(code, 0, diagnostics);
  await assert.rejects(fetch(url + '/api/health', {signal:AbortSignal.timeout(1000)}));
});

test('an occupied port never authorizes a connection to a different cinema', {timeout: 30000}, async t => {
  const library = await mkdtemp(join(tmpdir(), 'operit-cinema-bind-'));
  t.after(() => rm(library, {recursive:true, force:true}));
  let requests = 0;
  const owner = createServer(socket => {
    requests++;
    socket.end();
  });
  owner.listen(0, '127.0.0.1');
  await once(owner, 'listening');
  t.after(() => owner.close());
  const port = String(owner.address().port);
  const child = spawn(process.execPath, [entry, '--cinema', cinema, '--port', port], {
    env: {...process.env, OPERIT_CINEMA_LIBRARY: library}, windowsHide:true,
  });
  const exit = once(child, 'close');
  t.after(async () => {
    if (child.exitCode === null) child.kill();
    await exit;
  });
  let stdout = '';
  child.stdout.on('data', data => { stdout += data; });
  child.stderr.resume();
  child.stdin.write('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}\n');
  const [code] = await exit;
  assert.notEqual(code, 0);
  assert.equal(requests, 0);
  assert.equal(stdout, '');
});
