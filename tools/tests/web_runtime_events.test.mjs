import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import test from 'node:test';
import { stripTypeScriptTypes } from 'node:module';

const root = new URL('../../', import.meta.url);
const source = path => readFileSync(new URL(path, root), 'utf8');
const worker = source('apps/flutter/app/web/runtime/src/operit_runtime_worker.ts');

/** Runs startup without browser capabilities to ensure failures precede shared-memory allocation. */
test('runtime startup explains missing shared memory before allocating worker channels', () => {
  const capabilities = stripTypeScriptTypes(source('apps/flutter/app/web/runtime/src/browser_system_capabilities.ts'))
    .replace(/^export /gm, '');
  const startup = stripTypeScriptTypes(worker, { mode: 'transform' }).replace(/^import .*\n/gm, '').replace(/^export \{\s*\};?\n/gm, '');
  for (const [environment, reason] of [
    [{ isSecureContext: false, crossOriginIsolated: false }, /requires HTTPS/],
    [{ isSecureContext: true, crossOriginIsolated: false }, /requires cross-origin isolation/],
    [{ isSecureContext: true, crossOriginIsolated: true }, /browser does not expose SharedArrayBuffer/],
  ]) {
    const context = vm.createContext({ ...environment, SharedArrayBuffer: undefined });
    vm.runInContext(capabilities, context);
    assert.throws(() => vm.runInContext(startup, context), reason);
  }
  const supported = vm.createContext({ isSecureContext: true, crossOriginIsolated: true, SharedArrayBuffer });
  vm.runInContext(capabilities, supported);
  assert.doesNotThrow(() => vm.runInContext('requireBrowserSharedMemory()', supported));
});

/** Executes the actual worker registrations without starting a browser/OPFS runtime. */
function registrations() {
  const start = worker.indexOf('const workerCoreOperationRegistrations =');
  const end = worker.indexOf('\n]);', start);
  assert.ok(start >= 0 && end > start);
  const code = worker.slice(start, end + 4).replace(
    'new Map<WorkerCoreOperation, WorkerCoreOperationRegistration>', 'new Map',
  );
  return vm.runInNewContext(`${code}\nworkerCoreOperationRegistrations`, {
    TextEncoder,
    requireBytesPayload: message => message.payload,
    requireStringPayload(message) {
      if (typeof message.payload !== 'string') throw new Error('string payload required');
      return message.payload;
    },
    postWorkerMessage() { throw new Error('unexpected watch callback'); },
  });
}

test('worker preserves binary Core calls and watches without a parallel decoded payload', async () => {
  const vendor = vm.createContext({ TextEncoder, TextDecoder });
  vm.runInContext(source('apps/flutter/app/web/runtime/vendor/msgpack.min.js'), vendor);
  const codec = vendor.MessagePack;
  const replies = [];
  const calls = [];
  const runtime = {
    async call(bytes) {
      calls.push(codec.decode(bytes));
      return codec.encode({ Ok: { text: '输出', binary: new Uint8Array([0, 255]) } });
    },
    async watchStream(bytes, onEvent) {
      const request = codec.decode(bytes);
      const body = codec.encode([request[0], { Ok: { type: 'Event', body: { value: '内容' } } }]);
      const frame = new Uint8Array(9 + body.length);
      frame[0] = 1;
      frame.set(body, 9);
      onEvent(frame);
      return codec.encode({ Ok: request[0] });
    },
  };
  const start = worker.indexOf('async function executeCoreRequest(');
  const end = worker.indexOf('/** Replaces DOM-bound host modules', start);
  const code = stripTypeScriptTypes(worker.slice(start, end), { mode: 'transform' });
  const context = vm.createContext({ Uint8Array, TextEncoder, MessagePack: codec,
    workerGlobal: { __operitRuntime: runtime }, activeHostClientId: null,
    postWorkerMessage(message) { replies.push(message); }, errorMessage: String,
  });
  vm.runInContext(code, context);
  await vm.runInContext(`executeCoreRequest({id: 1, operation: 'call', payload: Uint8Array.from(MessagePack.encode(['r', 'core/test', 'echo', '中文']))})`, context);
  assert.equal(calls[0][3], '中文');
  assert.equal(codec.decode(replies[0].response).Ok.text, '输出');
  assert.deepEqual(Array.from(codec.decode(replies[0].response).Ok.binary), [0, 255]);
  await vm.runInContext(`executeCoreRequest({id: 2, operation: 'watchStream', payload: Uint8Array.from(MessagePack.encode(['w', 'r', 'core/test', 'items', null]))})`, context);
  assert.equal(replies[1].event[0], 1);
  assert.ok(replies.every(reply => !('decoded' in reply)));
  assert.equal(codec.decode(replies[1].event.subarray(9))[1].Ok.body.value, '内容');
  assert.equal(codec.decode(replies[2].response).Ok, 'w');
});

test('owner events reach the worker ABI and preserve UTF-8 responses', async () => {
  const registration = registrations().get('emitRuntimeEvent');
  assert.equal(registration.execution, 'serialized');
  const calls = [];
  const result = await registration.invoke({
    async emitRuntimeEvent(event) {
      calls.push(event);
      return JSON.stringify({ ok: true, result: '前台恢复' });
    },
  }, { payload: '{"state":"resumed"}' });
  assert.deepEqual(calls, ['{"state":"resumed"}']);
  assert.deepEqual(JSON.parse(new TextDecoder().decode(result)), { ok: true, result: '前台恢复' });
});

test('binary owner events are rejected before dispatch', async () => {
  await assert.rejects(registrations().get('emitRuntimeEvent').invoke({
    emitRuntimeEvent() { throw new Error('must not dispatch invalid input'); },
  }, { payload: new Uint8Array([1]) }), /string payload required/);
});

test('both page and worker runtime proxies expose event ingress', () => {
  const runtime = source('apps/flutter/app/web/runtime/src/operit_runtime_bridge.ts');
  assert.match(runtime, /request\("emitRuntimeEvent", eventJson\)/);
  assert.match(runtime, /return \(await bridge\(\)\)\.emitRuntimeEvent\(eventJson\)/);
  const factory = source('apps/flutter/native/operit-flutter-bridge/src/PlatformRuntimeFactory.rs');
  assert.doesNotMatch(factory, /target_arch|target_os|target_env/);
  assert.match(factory, /"ingestRuntimeEvent"/);
  const execution = source('apps/flutter/native/operit-flutter-bridge/src/PlatformRuntimeExecution.rs');
  assert.equal((execution.match(/runtimeEventRequest\(encoded\)/g) ?? []).length, 2);
  assert.match(source('apps/flutter/native/operit-flutter-bridge/src/BridgeExports.rs'),
    /pub async fn emitRuntimeEvent[\s\S]*?self\.inner\.emitRuntimeEvent\(eventJson\)\.await/);
});

/** Ensures transitive TypeScript imports survive the explicit deployment asset list. */
test('web build stages the complete runtime module dependency graph', async () => {
  const { stripTypeScriptTypes } = await import('node:module');
  const runtimeRoot = 'apps/flutter/app/web/runtime/src/';
  const config = JSON.parse(source(`${runtimeRoot}tsconfig.json`));
  const hook = source('apps/flutter/app/hook/build.dart');
  const declaration = hook.match(/const Set<String> _webRuntimeArtifactNames = <String>\{([\s\S]*?)\n\};/);
  assert.ok(declaration, 'runtime deployment artifact list must be declared');
  const staged = new Set([...declaration[1].matchAll(/'([^']+)'/g)].map(match => match[1]));
  const pending = [...config.include];
  const visited = new Set();
  while (pending.length > 0) {
    const filename = pending.pop();
    if (visited.has(filename)) continue;
    visited.add(filename);
    const artifact = filename.replace(/\.ts$/, '.js');
    assert.ok(staged.has(artifact), `${artifact} is missing from the Web deployment`);
    const javascript = stripTypeScriptTypes(source(`${runtimeRoot}${filename}`), { mode: 'transform' });
    const imports = javascript.matchAll(/(?:^|\n)\s*(?:import|export)\s+(?:[^;]*?\bfrom\s+)?["'](\.\/[^"']+\.js)["']/g);
    for (const [, specifier] of imports) {
      const dependency = specifier.slice(2);
      assert.ok(staged.has(dependency), `${artifact} imports unstaged module ${dependency}`);
      const input = dependency.replace(/\.js$/, '.ts');
      try {
        source(`${runtimeRoot}${input}`);
        pending.push(input);
      } catch (error) {
        // MessagePack and wasm-bindgen modules are generated outside TypeScript.
        if (error.code !== 'ENOENT') throw error;
      }
    }
  }
});
