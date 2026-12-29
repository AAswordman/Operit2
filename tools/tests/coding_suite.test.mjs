import assert from 'node:assert/strict';
import test from 'node:test';
import { loadModule } from '../../plugins/packages/buildin/character_cards/tests/runtime.mjs';

/** Runs production TypeScript in a retained realm, with only Host boundaries replaced. */
function fixture(persisted = null) {
  const files = new Map(), reads = [], writes = [], calls = [], hooks = [], channels = new Map();
  const state = { settings: persisted, failAppend: false, toasts: [] };
  const main = loadModule('../coding_suite/src/main.ts', {
    console,
    PluginConfig: {
      /** Retains the same memory-backed settings object as the actual plugin runtime. */
      async use(_name, defaults) { state.settings ??= structuredClone(defaults); return state.settings; },
      /** Captures durable checkpoints for simulated restarts. */
      async flush() {},
    },
    Tools: {
      Files: {
        async exists(file) { return { exists: files.has(file), isDirectory: false }; },
        async read(file) { reads.push(file); return { content: files.get(file) }; },
        async mkdir() { return { successful: true }; },
        async grep(file, pattern) {
          return { matches: files.get(file).split('\n').some(line => new RegExp(pattern).test(line)) ? [{}] : [] };
        },
        async write(file, content, append) {
          writes.push({ file, content, append });
          if (state.failAppend) return { operation: { successful: false, details: 'disk unavailable' } };
          files.set(file, (append ? files.get(file) ?? '' : '') + content);
          return { operation: { successful: true } };
        },
      },
      Chat: {
        async getMessages() { assert.fail('Coding memory must not read back chat history'); },
        async call(options) { calls.push(options); assert.fail('Coding memory must not request a model'); },
      },
      System: { async toast(text) { state.toasts.push(text); } },
    },
    ToolPkg: {
      ipc: {
        on(channel, handler) { channels.set(channel, handler); },
        async call(channel, request, options) {
          assert.equal(options.targetRuntime, 'main');
          assert.ok(channels.has(channel), channel);
          return channels.get(channel)(request);
        },
      },
      ...Object.fromEntries([
        ['SystemPromptCompose', 'compose'], ['PromptInput', 'input'], ['PromptFinalize', 'send'], ['PromptEstimateFinalize', 'estimate'], ['ChatMessage', 'message'], ['HostEvent', 'clock'],
      ].map(([name, kind]) => [`register${name}Hook`, hook => hooks.push({ kind, ...hook })])),
      registerUiRoute() {}, registerNavigationEntry() {},
    },
  });
  main.registerToolPkg();
  /** Composes a fresh system prompt and records its destination at the actual send boundary. */
  async function send(input = event()) {
    const result = await main.onCodingPrompt(input);
    await main.onCodingBinding({ eventName: 'before_send_to_model', eventPayload: {
      ...input.eventPayload, stage: 'before_send_to_model',
    } });
    return result;
  }
  return { state, files, reads, writes, calls, hooks, main, send };
}

/** Constructs the system-composition hook payload with authoritative VFS roots. */
function event(chatId = 'chat-a', workspace = '/operitapp/workspaces/project') {
  return { eventName: 'compose_system_prompt_sections', eventPayload: { stage: 'compose_system_prompt_sections',
    promptFunctionType: 'CHAT', chatId, metadata: { workspacePath: workspace, outputPath: '/operitapp/outputs/family' },
    systemPrompt: 'Host prompt' } };
}

/** Delivers a stored summary with the host's separate conversation review. */
async function summary(f, timestamp = 200, variant = 0) {
  const body = 'Changed cancel.py. Six checks passed.';
  const review = '\n\n【对话回顾】\n- user: Fix cancellation';
  await f.main.onCodingMessage({ eventName: 'message_persisted', eventPayload: {
    chatId: 'chat-a', sender: 'summary', timestamp, selectedVariantIndex: variant, content: body + review,
    parts: [{ partId: 'summary-body', kind: 'markdown', content: body },
      { partId: 'summary-review', kind: 'markdown', content: review }],
  } });
}

test('MOSS does not read project instructions, create bindings or enqueue coding history', async () => {
  const f = fixture();
  f.files.set('/operitapp/workspaces/project/AGENTS.md', 'ordinary workspace only');
  const input = event('moss-main');
  assert.equal(await f.send(input), null);
  assert.deepEqual(f.reads, []);
  assert.equal(f.state.settings, null);
  await f.main.onCodingMessage({ eventName: 'message_persisted', eventPayload: {
    chatId: 'moss-main', sender: 'ai', timestamp: 300, selectedVariantIndex: 0, content: 'received',
  } });
  assert.equal(f.state.settings, null);
  const ordinary = await f.send(event('moss-main-branch'));
  assert.match(ordinary.systemPrompt, /ordinary workspace only/);
});

test('upgrade retires only MOSS jobs before retry and preserves ordinary timelines', async () => {
  const old = fixture();
  await old.send();
  await reply(old);
  const settings = structuredClone(old.state.settings);
  settings.bindings['moss-main'] = { base: '/operitapp/outputs/old', workspace: null };
  const path = '/operitapp/outputs/old/.operit/coding-memory.md';
  settings.jobs.unshift({ ...settings.jobs[0], chatId: 'moss-main', id: 'moss-main:300:0',
    path, summary: 'unwanted', error: 'retry pending' });
  const f = fixture(settings);
  f.files.set(path, 'stored before upgrade');
  await f.main.settingsRequest({ action: 'retry' });
  assert.equal(f.state.settings.bindings['moss-main'], undefined);
  assert.equal(f.state.settings.jobs.length, 1);
  assert.equal(f.state.settings.jobs[0].chatId, 'chat-a');
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 1);
  assert.equal(f.writes.length, 1);
  assert.equal(f.files.get(path), 'stored before upgrade');
  assert.equal(f.state.settings.jobs.length, 0);
});

test('fresh AGENTS.md and plain prompt edits appear without reading the timeline', async () => {
  const f = fixture();
  const path = '/operitapp/workspaces/project/AGENTS.md';
  f.files.set(path, 'Use Host APIs.');
  f.files.set('/operitapp/workspaces/project/.operit/coding-memory.md', 'PRIVATE OLD MEMORY');
  let result = await f.send();
  assert.match(result.systemPrompt, /Use Host APIs/);
  assert.match(result.systemPrompt, /Project timeline:/);
  assert.doesNotMatch(result.systemPrompt, /PRIVATE OLD MEMORY/);
  assert.ok(result.systemPrompt.startsWith(f.state.settings.prompt));
  assert.ok(result.systemPrompt.endsWith('\n\nHost prompt'));
  assert.equal(result.preparedHistory, undefined);
  assert.deepEqual(f.reads, [path]);
  await f.main.settingsRequest({ action: 'save', prompt: 'Editable coding prompt', memoryEnabled: true });
  f.files.set(path, 'New rule.');
  result = await f.send();
  assert.match(result.systemPrompt, /^Editable coding prompt[\s\S]*New rule[\s\S]*Host prompt$/);
});

test('send and independent estimates compose the same single system prompt without estimate binding writes', async () => {
  const f = fixture();
  const compose = f.hooks.find(hook => hook.kind === 'compose');
  assert.equal(f.hooks.filter(hook => hook.kind === 'compose').length, 1);
  assert.equal(f.hooks.filter(hook => hook.kind === 'estimate').length, 0);
  await compose.function(event('estimate-only'));
  assert.equal(f.state.settings.bindings['estimate-only'], undefined);
  const first = await f.send();
  const secondEvent = event('chat-a', '/operitapp/workspaces/estimate');
  const second = await compose.function(secondEvent);
  assert.equal(second.systemPrompt, first.systemPrompt);
  assert.equal(second.preparedHistory, undefined);
  assert.equal(secondEvent.eventPayload.systemPrompt, 'Host prompt');
  assert.equal(f.state.settings.bindings['chat-a'].workspace, '/operitapp/workspaces/project');
});

test('prompt composition and finalization preserve user input without a generated time attachment', async () => {
  const f = fixture();
  assert.equal(f.hooks.filter(hook => hook.kind === 'input').length, 0);
  for (const processedInput of ['Fix cancellation', 'Next question']) {
    const request = event();
    request.eventPayload.processedInput = processedInput;
    const result = await f.send(request);
    assert.equal(request.eventPayload.processedInput, processedInput);
    assert.equal(result.processedInput, undefined);
    assert.doesNotMatch(result.systemPrompt, /coding_time|Current time \d{4}-/);
    assert.equal(await f.main.onCodingBinding({ eventPayload: { ...request.eventPayload,
      stage: 'before_send_to_model' } }), null);
  }
});

/** Skips project files and detaches the old destination on a tool-free send. */
test('disabled tools skip coding prompts and remove the previous summary destination', async () => {
  const f = fixture(), input = event();
  await f.send(input);
  const previous = f.state.settings.bindings;
  assert.ok(previous['chat-a']);
  input.eventPayload.toolsEnabled = false;
  delete input.eventPayload.metadata;
  assert.equal(await f.send(input), null);
  assert.deepEqual(f.reads, []);
  assert.notEqual(f.state.settings.bindings, previous, 'PluginConfig persists top-level assignments');
  assert.equal(f.state.settings.bindings['chat-a'], undefined);
  await summary(f);
  assert.equal(f.state.settings.jobs.length, 0);
});

test('functional MEMORY calls and unrelated prompt stages do no context reads or writes', async () => {
  const f = fixture();
  const input = event(); input.eventPayload.promptFunctionType = 'MEMORY';
  assert.equal(await f.main.onCodingPrompt(input), null);
  input.eventPayload.promptFunctionType = 'CHAT'; input.eventPayload.stage = 'before_finalize_prompt';
  assert.equal(await f.main.onCodingPrompt(input), null);
  assert.equal(f.state.settings, null);
});

test('unbound chats use the actual inherited output directory; switching projects changes both rules and memory', async () => {
  const f = fixture();
  let result = await f.send(event('chat-a', null));
  assert.doesNotMatch(result.systemPrompt, /Project timeline:/);
  const file = '/operitapp/outputs/family/.operit/coding-memory.md';
  f.files.set(file, 'Previous decisions');
  result = await f.send(event('chat-a', null));
  assert.match(result.systemPrompt, /\/operitapp\/outputs\/family\/\.operit\/coding-memory.md/);
  assert.deepEqual(f.reads, []);
  f.files.delete(file);
  const input = event('chat-a', null);
  result = await f.main.onCodingPrompt(input);
  assert.doesNotMatch(result.systemPrompt, /Project timeline:/);
  await f.send(event('chat-a', '/operitapp/workspaces/second'));
  await summary(f);
  assert.equal(f.state.settings.jobs[0].path, '/operitapp/workspaces/second/.operit/coding-memory.md');
});

test('missing output identity is an explicit error instead of inventing a folder', async () => {
  const f = fixture(), input = event('chat-a', null);
  delete input.eventPayload.metadata.outputPath;
  await assert.rejects(f.main.onCodingPrompt(input), /host conversation output path/);
});

test('ordinary replies never queue memory, and persisted summaries append only their body without a model call', async () => {
  const f = fixture();
  await f.send();
  for (const sender of ['user', 'ai', 'assistant']) {
    await f.main.onCodingMessage({ eventName: 'message_persisted', eventPayload: {
      chatId: 'chat-a', sender, timestamp: 150, selectedVariantIndex: 0, content: 'Hello',
    } });
  }
  await f.main.onCodingClock();
  assert.equal(f.state.settings.jobs.length, 0);
  assert.equal(f.writes.length, 0);
  await summary(f); await summary(f);
  assert.equal(f.state.settings.jobs.length, 1);
  await f.main.onCodingClock();
  assert.equal(f.writes[0].append, true);
  assert.match(f.writes[0].content, /1970-01-01T00:00:00.200Z[\s\S]*cancel.py/);
  assert.doesNotMatch(f.writes[0].content, /Fix cancellation/);
  assert.equal(f.state.settings.jobs.length, 0);
  await summary(f); await f.main.onCodingClock();
  assert.equal(f.writes.length, 1);
  assert.equal(f.calls.length, 0);
});

test('append preserves existing history, and projects share one file across conversations', async () => {
  const f = fixture();
  const file = '/operitapp/workspaces/project/.operit/coding-memory.md';
  f.files.set(file, '# Historical entry\n');
  await f.send(); await summary(f); await f.main.onCodingClock();
  assert.ok(f.files.get(file).startsWith('# Historical entry\n'));
  await f.send(event('other-chat'));
  assert.equal(f.state.settings.bindings['other-chat'].base, f.state.settings.bindings['chat-a'].base);
});

test('restart resumes a saved summary without another model call; complete append receipts prevent duplicates', async () => {
  const f = fixture();
  await f.send(); await summary(f);
  f.state.failAppend = true;
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 0);
  assert.match(f.state.settings.jobs[0].error, /disk unavailable/);
  await f.main.onCodingClock();
  assert.equal(f.writes.length, 1, 'failed writes wait for explicit retry');
  const restarted = fixture(structuredClone(f.state.settings));
  await restarted.main.settingsRequest({ action: 'retry' });
  await restarted.main.onCodingClock();
  assert.equal(restarted.calls.length, 0);
  assert.equal(restarted.writes.length, 1);
  const finishedFile = restarted.files.get(restarted.writes[0].file);
  const lostCheckpoint = fixture(structuredClone(f.state.settings));
  lostCheckpoint.files.set(restarted.writes[0].file, finishedFile);
  await lostCheckpoint.main.settingsRequest({ action: 'retry' });
  await lostCheckpoint.main.onCodingClock();
  assert.equal(lostCheckpoint.calls.length, 0);
  assert.equal(lostCheckpoint.writes.length, 0);
});

test('upgrading retires per-reply model requests and keeps previously generated summaries', async () => {
  const job = { chatId: 'chat-a', path: '/project/.operit/coding-memory.md', variant: 0, error: null };
  const f = fixture({ prompt: '', memoryEnabled: true, bindings: {}, jobs: [
    { ...job, id: 'chat-a:100:0', timestamp: 100, turns: [{ kind: 'user', content: 'Pending' }], summary: null },
    { ...job, id: 'chat-a:200:0', timestamp: 200, turns: [], summary: 'Already generated' },
  ] });
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 0);
  assert.equal(f.writes.length, 1);
  assert.match(f.writes[0].content, /Already generated/);
  assert.equal(f.state.settings.jobs.length, 0);
});

test('clearing coding context preserves the host system prompt and queues no memory work', async () => {
  const f = fixture();
  await f.send();
  await f.main.settingsRequest({ action: 'save', prompt: '', memoryEnabled: false });
  const input = event();
  const result = await f.send(input);
  assert.equal(result, null);
  assert.equal(input.eventPayload.systemPrompt, 'Host prompt');
  await summary(f); await f.main.onCodingClock();
  assert.equal(f.calls.length, 0);
  assert.equal(f.state.settings.jobs.length, 0);
});

test('Host clock overlap is serialized and message revisions have separate append identities', async () => {
  const f = fixture();
  await f.send(); await summary(f);
  await Promise.all([f.main.onCodingClock(), f.main.onCodingClock()]);
  assert.equal(f.writes.length, 1);
  await summary(f, 200, 1); await f.main.onCodingClock();
  assert.equal(f.writes.length, 2);
  assert.match(f.writes[1].content, /revision 1/);
});
