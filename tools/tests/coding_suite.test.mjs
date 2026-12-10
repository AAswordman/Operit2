import assert from 'node:assert/strict';
import test from 'node:test';
import { loadModule } from '../../plugins/packages/buildin/character_cards/tests/runtime.mjs';

/** Runs production TypeScript in a retained realm, with only Host boundaries replaced. */
function fixture(persisted = null) {
  const files = new Map(), reads = [], writes = [], calls = [], hooks = [], channels = new Map();
  const state = { settings: persisted, messages: [], failAppend: false, summaryError: false, toasts: [] };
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
        async getMessages() { return { messages: structuredClone(state.messages) }; },
        async call(options) {
          calls.push(options);
          if (state.summaryError) throw new Error('model unavailable');
          return { text: '- Changed cancel.py; verified six tests. Follow up on cancellation.' };
        },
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

/** Enqueues one exact persisted revision through the production message hook. */
async function reply(f, timestamp = 200, variant = 0) {
  f.state.messages = [
    { sender: 'ai', content: 'Old exchange should not be summarized again.', timestamp: 50, variantIndex: 0 },
    { sender: 'user', content: 'Fix cancellation', timestamp: 100, variantIndex: 0 },
    { sender: 'ai', content: 'Changed cancel.py. Six checks passed.', timestamp, variantIndex: variant },
  ];
  await f.main.onCodingMessage({ eventName: 'message_persisted', eventPayload: {
    chatId: 'chat-a', sender: 'ai', timestamp, selectedVariantIndex: variant, content: 'Changed cancel.py. Six checks passed.' } });
}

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

test('time is persisted as an input attachment and never regenerated at send time', async () => {
  const f = fixture(), input = f.hooks.find(hook => hook.kind === 'input');
  const payload = { stage: 'before_process', chatId: 'chat-a', processedInput: 'Fix cancellation' };
  const persisted = JSON.parse(JSON.stringify({ content: await input.function({ eventPayload: payload }) }));
  assert.match(persisted.content, /^Fix cancellation\n\n<attachment id="coding_time" filename="Time" type="text\/plain" size="37">Current time \d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z<\/attachment>$/);
  assert.equal(await input.function({ eventPayload: { ...payload, processedInput: persisted.content } }), null);
  for (const processedInput of [persisted.content, 'Next question']) {
    assert.equal(await f.main.onCodingBinding({ eventPayload: { ...event().eventPayload,
      stage: 'before_send_to_model', processedInput } }), null);
  }
  for (const patch of [{ stage: 'after_process' }, { chatId: null }, { processedInput: '  ' }]) {
    assert.equal(await input.function({ eventPayload: { ...payload, ...patch } }), null);
  }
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
  await reply(f);
  assert.equal(f.state.settings.jobs[0].path, '/operitapp/workspaces/second/.operit/coding-memory.md');
});

test('missing output identity is an explicit error instead of inventing a folder', async () => {
  const f = fixture(), input = event('chat-a', null);
  delete input.eventPayload.metadata.outputPath;
  await assert.rejects(f.main.onCodingPrompt(input), /host conversation output path/);
});

test('reply persistence queues work without making a model call; Host clock appends one dated entry', async () => {
  const f = fixture();
  await f.send();
  await reply(f);
  assert.equal(f.calls.length, 0);
  assert.equal(f.state.settings.jobs.length, 1);
  assert.equal(f.state.settings.jobs[0].turns.length, 2);
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 1);
  assert.equal(f.calls[0].functionType, 'MEMORY');
  assert.equal(f.calls[0].recordTokenUsage, true);
  assert.equal(f.writes[0].append, true);
  assert.match(f.writes[0].content, /1970-01-01T00:00:00.200Z[\s\S]*cancel.py/);
  assert.equal(f.state.settings.jobs.length, 0);
  await reply(f);
  await f.main.onCodingClock();
  assert.equal(f.writes.length, 1);
});

test('append preserves existing history, and projects share one file across conversations', async () => {
  const f = fixture();
  const file = '/operitapp/workspaces/project/.operit/coding-memory.md';
  f.files.set(file, '# Historical entry\n');
  await f.send(); await reply(f); await f.main.onCodingClock();
  assert.ok(f.files.get(file).startsWith('# Historical entry\n'));
  await f.send(event('other-chat'));
  assert.equal(f.state.settings.bindings['other-chat'].base, f.state.settings.bindings['chat-a'].base);
});

test('restart resumes a saved summary without another model call; complete append receipts prevent duplicates', async () => {
  const f = fixture();
  await f.send(); await reply(f);
  f.state.failAppend = true;
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 1);
  assert.match(f.state.settings.jobs[0].error, /disk unavailable/);
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 1, 'failed jobs wait for explicit retry');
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

test('memory model failure retains a retryable job and does not reject reply or clock hooks', async () => {
  const f = fixture();
  await f.send();
  f.state.summaryError = true;
  await reply(f);
  assert.equal(f.calls.length, 0, 'the persisted reply does not wait for the memory model');
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 1);
  assert.equal(f.writes.length, 0);
  assert.match(f.state.settings.jobs[0].error, /model unavailable/);
  assert.equal(f.state.settings.jobs[0].turns.length, 2);
  assert.match(f.state.toasts[0], /model unavailable/);
  await f.main.onCodingClock();
  assert.equal(f.calls.length, 1, 'failed jobs require explicit retry');
  f.state.summaryError = false;
  await f.main.settingsRequest({ action: 'retry' });
  await f.main.onCodingClock();
  assert.equal(f.writes.length, 1);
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
  await reply(f); await f.main.onCodingClock();
  assert.equal(f.calls.length, 0);
  assert.equal(f.state.settings.jobs.length, 0);
});

test('Host clock overlap is serialized and message revisions have separate append identities', async () => {
  const f = fixture();
  await f.send(); await reply(f);
  await Promise.all([f.main.onCodingClock(), f.main.onCodingClock()]);
  assert.equal(f.writes.length, 1);
  await reply(f, 200, 1); await f.main.onCodingClock();
  assert.equal(f.writes.length, 2);
  assert.match(f.writes[1].content, /revision 1/);
});
