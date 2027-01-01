import assert from 'node:assert/strict';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { readSdkScript, wrapComposeScript } from '../../../../tools/compose_scripts.mjs';
import { composeStreamFixture } from '../../../../../tools/tests/support/compose_stream_fixture.mjs';

/** Bundles current package source for isolated execution without replacing its implementation. */
export async function bundle(relative) {
  const output = await build({ entryPoints: [fileURLToPath(new URL(relative, import.meta.url))], bundle: true, write: false, format: 'cjs', platform: 'neutral', target: 'es2020' });
  return output.outputFiles[0].text;
}

/** Projects cross-realm data into ordinary assertion objects. */
export function plain(value) { return JSON.parse(JSON.stringify(value)); }

/** Models native atomic version guards and exact-key storage subscriptions across independent engines. */
function objectStorage() {
  const databases = new Map();
  let sequence = 0;
  /** Opens an existing database without sharing mutable values with JavaScript callers. */
  async function open({ path }) {
    if (databases.has(path)) return databases.get(path);
    const records = new Map(), listeners = new Map();
    const identity = (collection, key) => JSON.stringify([collection, key]);
    const get = (collection, key) => plain(records.get(identity(collection, key)) ?? null);
    const database = { path,
      /** Applies the complete batch only after every optimistic precondition passes. */
      async commit(mutations) {
        for (const item of mutations) {
          if (item.op === 'put') assert.deepEqual(structuredClone(item.value), plain(item.value), 'Storage cannot persist undefined fields');
          if (Object.hasOwn(item, 'expectedVersion') && item.expectedVersion !== (get(item.collection, item.key)?.version ?? null)) throw new Error('Storage version conflict');
        }
        const version = String(++sequence);
        for (const item of mutations) {
          const key = identity(item.collection, item.key);
          if (item.op === 'put') records.set(key, { value: plain(item.value), version });
          else records.delete(key);
        }
        for (const item of mutations) for (const listener of listeners.get(identity(item.collection, item.key)) ?? []) listener();
        return { version };
      },
      /** Exposes the same ordered and versioned collection operations as the Host. */
      collection(collection) {
        return {
          get: async key => get(collection, key),
          put: async (key, value, options = {}) => database.commit([{ op: 'put', collection, key, value, ...options }]),
          remove: async (key, options = {}) => database.commit([{ op: 'delete', collection, key, ...options }]),
          list: async (after = null, limit = 100) => [...records.entries()].map(([key, value]) => ({ id: JSON.parse(key), ...plain(value) }))
            .filter(entry => entry.id[0] === collection && (after === null || entry.id[1] > after)).sort((left, right) => left.id[1].localeCompare(right.id[1]))
            .slice(0, limit).map(entry => ({ key: entry.id[1], value: entry.value, version: entry.version })),
          /** Wakes only the exact task observer and releases it on view disposal. */
          async *watch(key, { signal } = {}) {
            const token = identity(collection, key), queue = [get(collection, key)];
            let wake, closed = signal?.aborted === true;
            const changed = () => { queue.push(get(collection, key)); wake?.(); };
            const stop = () => { closed = true; wake?.(); };
            if (!listeners.has(token)) listeners.set(token, new Set());
            listeners.get(token).add(changed); signal?.addEventListener('abort', stop);
            try {
              while (!closed) {
                if (queue.length) yield queue.shift();
                else await new Promise(resolve => { wake = resolve; });
              }
            } finally { listeners.get(token).delete(changed); signal?.removeEventListener('abort', stop); }
          },
        };
      },
    };
    databases.set(path, database);
    return database;
  }
  return { open, databases };
}

/** Models only Host IO while recording all service requests, uploads and saved artifacts. */
export function host(responses = [], environment = {}) {
  const requests = [], writes = [], uploads = [], dirs = new Set(), clipboard = [];
  const files = new Map(), messages = [], timers = new Map();
  const storage = objectStorage();
  let now = 1000;
  const tools = {
    Storage: { objects: { open: storage.open } },
    Files: {
      exists: async path => ({ exists: dirs.has(path) || writes.some(file => file.path === path), isDirectory: dirs.has(path), size: 1024 }),
      mkdir: async path => { dirs.add(path); return { successful: true }; },
      write: async (path, value) => { files.set(path, value); return { operation: { successful: true } }; },
      move: async (from, to) => { files.set(to, files.get(from)); files.delete(from); return { successful: true }; },
      read: async path => ({ content: files.get(path) }),
      list: async path => ({ entries: [...files.keys()].filter(file => file.startsWith(path + '/')).map(file => ({ name: file.slice(path.length + 1), isDirectory: false })) }),
      writeBinary: async (path, data) => { writes.push({ path, data }); return { successful: true }; },
      download: async (url, path) => { writes.push({ path, url }); return { successful: true }; },
      readBinary: async path => ({ contentBase64: Buffer.from(path).toString('base64') }),
    },
    Chat: { sendMessage: async message => { messages.push(plain(message)); return { outcome: { type: 'committed' } }; } },
    System: { sleep: async ms => { now += ms; }, setClipboardText: async text => { clipboard.push(text); return text; } },
    Net: { uploadFile: async config => { uploads.push(plain(config)); return { statusCode: 200, content: JSON.stringify({ files: { status: 'Success', url: 'https://images.test/uploaded.png' } }) }; } },
    SoftwareSettings: {
      readEnvironmentVariable: async (owner, key) => { assert.equal(owner, 'image_workbench'); return { key, exists: Object.hasOwn(environment, key), value: environment[key] ?? null }; },
      writeEnvironmentVariable: async (owner, key, value) => { assert.equal(owner, 'image_workbench'); environment[key] = value; return { key, value }; },
    },
  };
  /** Emulates the existing Host HTTP builder and consumes one explicit response per request. */
  function newBuilder() {
    const builder = { connectTimeout: () => builder, readTimeout: () => builder, writeTimeout: () => builder, build: () => ({ newRequest() {
      const record = {};
      const request = { url: value => { record.url = value; return request; }, method: value => { record.method = value; return request; }, headers: value => { record.headers = plain(value); return request; }, body: value => { record.body = JSON.parse(value); return request; }, build: () => ({ execute: async () => {
        requests.push(record);
        assert.ok(responses.length > 0, `Unexpected request: ${record.url}`);
        const response = responses.shift();
        const statusCode = response.httpStatus ?? 200;
        return { statusCode, content: response.raw ?? JSON.stringify(response), isSuccessful: () => statusCode >= 200 && statusCode < 300 };
      } }) };
      return request;
    } }) };
    return builder;
  }
  return { tools, environment, requests, writes, uploads, clipboard, files, messages, timers, storage,
    tick(ms) { now += ms; for (const action of timers.values()) action(); },
    globals: { console, AbortController, Tools: tools, OkHttp: { newBuilder }, getEnv: () => { throw new Error('Use the explicit subpackage settings namespace'); }, getLang: () => 'zh-CN',
      ToolPkg: { getSpaceDataDir: () => '/operitapp/data/plugin_data/space/com.operit.image_workbench', getLocalDataDir: () => '/operitapp/data/plugin_data/local/com.operit.image_workbench' },
      Jimp: { read: async () => ({ getWidth: async () => 320, getHeight: async () => 180, release: async () => {} }) },
      setInterval: action => { timers.set(action, action); return action; }, clearInterval: id => timers.delete(id), setTimeout, clearTimeout,
      toolCall: async (name, params) => {
        assert.equal(name, 'multipart_request');
        uploads.push({ ...plain(params), files: JSON.parse(params.files), headers: JSON.parse(params.headers), form_data: JSON.parse(params.form_data) });
        const response = responses.shift();
        return { statusCode: response.httpStatus ?? 200, content: JSON.stringify(response) };
      }, Date: class extends Date { static now() { return now; } } } };
}

/** Executes the actual unified tools with the provided Host IO boundary. */
export async function toolRuntime(io) {
  const context = vm.createContext({ ...io.globals, module: { exports: {} } });
  vm.runInContext(await bundle('../src/tools.ts'), context);
  return context.module.exports;
}

/** Executes the registered native worker in a separate engine over the same Host storage. */
export async function workerRuntime(io) {
  const context = vm.createContext({ ...io.globals, module: { exports: {} } });
  vm.runInContext(await bundle('../src/worker.ts'), context);
  return context.module.exports;
}

/** Joins public submission, native background execution and result observation for provider contract tests. */
export async function completedTools(io) {
  const tools = await toolRuntime(io), worker = await workerRuntime(io);
  const methods = { ...tools };
  for (const name of ['generate_image', 'edit_image', 'generate_video']) {
    methods[name] = async input => {
      const submitted = await tools[name](input);
      await worker.runGenerationQueue();
      const observed = await tools.get_generation({ id: submitted.data.id });
      if (observed.data.status === 'failed') throw new Error(observed.data.error);
      assert.equal(observed.data.status, 'completed');
      return { success: true, message: observed.message, data: observed.data.result };
    };
  }
  return methods;
}

/** Runs the workbench through the production Compose compiler and streamed-tree protocol. */
export async function screen(io, state = {}, toolCall = async () => { throw new Error('Unexpected tool call'); }, lang = 'zh-CN', entry = 'workbench') {
  const context = vm.createContext({ ...io.globals, module: { exports: {} }, toolCall, getLang: () => lang });
  vm.runInContext(readSdkScript('ToolPkgComposeDslBridge.rs'), context);
  vm.runInContext(wrapComposeScript(await bundle(`../src/ui/${entry}.ui.ts`)), context);
  const fixture = composeStreamFixture(context);
  fixture.adapt();
  await context.__operit_render_compose_dsl({ executionContextKey: 'workbench-test', theme: { brightness: 'light', colors: {} }, state });
  const page = { context, fixture,
    /** Reads native nodes, including composed content slots. */
    nodes() {
      /** Visits one committed node and all native descendants. */
      function walk(node) { return [node, ...node.children.flatMap(walk), ...Object.values(node.slots).flatMap(children => children.flatMap(walk))]; }
      return walk(fixture.latest.tree);
    },
    /** Dispatches a mounted callback and commits queued asynchronous state updates. */
    async dispatch(node, property = 'onClick', payload) {
      assert.ok(node?.props[property]?.__actionId, `Missing ${property} on ${node?.type}`);
      await context.__operit_dispatch_compose_dsl_action({ actionId: node.props[property].__actionId, payload });
      await page.settle();
    },
    /** Commits the normal asynchronous effect response without remounting the page. */
    async settle() {
      for (let index = 0; index < 4; index++) { await new Promise(resolve => setImmediate(resolve)); await context.__operit_render_compose_dsl({ executionContextKey: 'workbench-test' }); }
    },
  };
  await page.settle();
  return page;
}
