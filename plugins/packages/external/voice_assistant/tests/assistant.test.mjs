import test from 'node:test';
import assert from 'node:assert/strict';
import { Assistant } from '../dist/assistant.js';
import { registerToolPkg } from '../dist/main.js';

/** Verifies system scope, the permission return path and preservation across backgrounding. */
test('both entry points open one system overlay only after user authorization', async () => {
  const entries = {}, calls = [], hooks = {};
  let screen, granted = false, pending = false;
  globalThis.ToolPkg = {
    registerUiRoute: spec => { screen = spec; },
    registerNavigationEntry: entry => { entries[entry.surface] = entry; },
    registerAppLifecycleHook: hook => { hooks[hook.event] = hook.function; },
    ui: { floatingWindows: {
      capabilities: async () => ({ supported: true, scope: 'system', permissionGranted: granted }),
      list: async () => pending ? [{ id: 'overlay-permission' }] : [],
      set: async (id, options) => {
        if (id === 'overlay-permission') pending = options !== null;
        calls.push([id, options]);
        return options ? 'shown' : 'closed';
      },
    } },
  };
  registerToolPkg();
  assert.equal(entries.app_bar.action, entries.system_assistant.action);
  assert.equal(hooks.application_on_background, undefined);
  await entries.app_bar.action();
  assert.equal(pending, true);
  await hooks.application_on_foreground();
  assert.equal(calls.length, 1);
  granted = true;
  await hooks.application_on_foreground();
  assert.equal(pending, false);
  await entries.system_assistant.action();
  assert.deepEqual(calls[2], ['assistant', {
    route: screen.route, fill: true, backgroundBlur: true, state: { assistantWindow: true },
  }]);
  assert.deepEqual(calls[3], calls[2]);
});

/** Exercises the assistant session with pending recording and speech callbacks. */
test('one utterance uses current chat, stops speaking before next capture and discards late STT', async () => {
  const events = [];
  const recording = Promise.withResolvers(), speech = Promise.withResolvers(), late = Promise.withResolvers();
  let transcriptions = 0;
  globalThis.ToolPkg = { ui: { floatingWindows: {
    record: () => { events.push('mic'); return recording.promise; },
    finishRecording: () => recording.resolve({ audio: [1] }),
  } } };
  globalThis.Tools = {
    Stt: { transcribe: () => ++transcriptions === 1 ? { text: ' hello ' } : late.promise },
    Chat: {
      listChats: () => ({ currentChatId: 'chat' }),
      sendMessage: request => {
        events.push([request.chatId, request.input.text]);
        return { outcome: { type: 'committed' }, aiResponse: 'Hi', sentAt: 7 };
      },
    },
    Tts: {
      speak: request => { events.push(request.text); return speech.promise; },
      cancel: id => { events.push(id); speech.resolve(); return true; },
    },
  };
  const assistant = new Assistant(() => {});
  await assistant.primary();
  await assistant.primary();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(assistant.snapshot().phase, 'speaking');
  await assistant.primary();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(assistant.snapshot().phase, 'recognizing');
  await assistant.dispose();
  late.resolve({ text: 'discard' });
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(events, ['mic', ['chat', 'hello'], 'Hi', 'assistant-chat-7', 'mic']);
});

/** Checks one-shot screen sharing, explicit review and a resize during recording. */
test('hides before capture, docks live speech and sends a confirmed image once', async () => {
  const steps = [], sent = [];
  const next = () => new Promise(resolve => setImmediate(resolve));
  const audio = Promise.withResolvers();
  globalThis.ToolPkg = {
    getSpaceDataDir: () => '/space/assistant',
    ui: { floatingWindows: {
      hide: async () => steps.push('hide'), show: async () => steps.push('show'),
      record: () => audio.promise,
      setBottomHalf: async id => steps.push(['half', id]),
      setBubble: async id => steps.push(['bubble', id]),
      setFullscreen: async (id, full) => steps.push(['full', id, full]),
    } },
  };
  globalThis.toolCall = async tool => { steps.push(tool); return '/temp/one.png'; };
  globalThis.Tools = {
    Files: {
      info: async () => ({ exists: true, size: 42 }),
      mkdir: async () => ({ successful: true }),
      copy: async (from, to) => { steps.push([from, to]); return { successful: true }; },
      deleteFile: async path => { steps.push(['delete', path]); return { successful: true }; },
    },
    Chat: {
      listChats: async () => ({ currentChatId: 'active' }),
      sendMessage: async ({ input }) => { sent.push(input); return { outcome: { type: 'committed' }, aiResponse: 'answer' }; },
    },
    Stt: { transcribe: async () => ({ text: 'What is here?' }) },
  };
  const assistant = new Assistant(() => {});
  await assistant.toggleAudio();
  await assistant.capture();
  assert.deepEqual(steps, ['hide', 'capture_screenshot', 'show']);
  assert.equal(assistant.snapshot().preview, '/temp/one.png');
  await assistant.primary();
  await assistant.resize('half');
  assert.equal(assistant.snapshot().layout, 'half');
  await assistant.resize('bubble');
  assert.equal(assistant.snapshot().layout, 'bubble');
  await assistant.capture();
  assert.equal(assistant.snapshot().phase, 'listening');
  assert.equal(assistant.snapshot().preview, '/temp/one.png');
  await assistant.resize('half');
  audio.resolve({ audio: [1] });
  await next();
  assert.equal(assistant.snapshot().phase, 'review');
  assert.equal(sent.length, 0);
  await assistant.resize('full');
  assert.deepEqual(steps.slice(3), [
    ['half', 'assistant'], ['bubble', 'assistant'], ['half', 'assistant'], ['full', 'assistant', true],
  ]);
  await assistant.primary();
  await next();
  assert.equal(sent[0].attachments[0].vfsPath, '/space/assistant/screens/one.png');
  assert.equal(sent[0].attachments[0].fileSize, 42);
  assert.equal(assistant.snapshot().preview, null);
  assert.deepEqual(steps.at(-1), ['delete', '/temp/one.png']);
  await assistant.primary();
  await next();
  assert.deepEqual(sent[1].attachments, []);
  await assistant.capture();
  await assistant.primary();
  await next();
  await assistant.removeScreen();
  assert.equal(sent.length, 2);
  await assistant.primary();
  await next();
  assert.deepEqual(sent[2].attachments, []);
  await assistant.capture();
  await assistant.dispose();
  assert.deepEqual(steps.at(-1), ['delete', '/temp/one.png']);
});

/** Ensures a denied screen request returns to a visible and usable session. */
test('capture errors restore the overlay without retaining a screenshot', async () => {
  const calls = [];
  globalThis.ToolPkg = { ui: { floatingWindows: {
    hide: async () => calls.push('hide'), show: async () => calls.push('show'),
  } } };
  globalThis.toolCall = async () => { throw new Error('capture denied'); };
  const assistant = new Assistant(() => {});
  await assistant.capture();
  assert.deepEqual(calls, ['hide', 'show']);
  assert.equal(assistant.snapshot().preview, null);
  assert.equal(assistant.snapshot().error, 'capture denied');
});
