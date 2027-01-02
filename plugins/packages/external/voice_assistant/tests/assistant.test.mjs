import test from 'node:test';
import assert from 'node:assert/strict';
import { Assistant } from '../dist/assistant.js';
import { registerToolPkg } from '../dist/main.js';
import screenModule from '../dist/assistant.ui.js';
import { strings } from '../dist/strings.js';

/** Emits a complete snapshot for the same assistant message on each revision. */
function snapshot(content, other = []) {
  return { type: 'part', messageTimestamp: 7, parts: [...other, { kind: 'markdown', content, attributes: {} }] };
}

const completed = { type: 'completed', result: { outcome: { type: 'committed', status: 'completed' } } };
const tick = () => new Promise(resolve => setImmediate(resolve));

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
      async *sendMessageStreaming(request) {
        events.push([request.chatId, request.input.text]);
        yield snapshot('Hi');
        yield completed;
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
  assert.deepEqual(events, ['mic', ['chat', 'hello'], 'Hi', 'assistant-1-1', 'mic']);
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
      async *sendMessageStreaming({ input }) { sent.push(input); yield snapshot('answer'); yield completed; },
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

/** Holds speech and generation independently so the test observes real intermediate states. */
test('streams structured work and revises queued text without waiting for narration', async () => {
  const speech = Promise.withResolvers(), more = Promise.withResolvers(), finish = Promise.withResolvers();
  const spoken = [];
  const work = [
    { kind: 'thinking', content: '查一下。', attributes: {} },
    { kind: 'tool_call', toolName: 'weather', content: '', attributes: {} },
    { kind: 'tool_result', toolName: 'weather', content: '晴。', attributes: { status: 'success' } },
    { kind: 'status', content: '完成。', attributes: {} },
  ];
  globalThis.ToolPkg = { ui: { floatingWindows: { record: async () => ({ audio: [1] }) } } };
  globalThis.Tools = {
    Stt: { transcribe: async () => ({ text: '天气？' }) },
    Chat: {
      listChats: async () => ({ currentChatId: 'chat' }),
      async *sendMessageStreaming() {
        yield snapshot('**晴天**。待修改。', work);
        await more.promise;
        yield snapshot('**晴天**。温度 3.5 度。带水', work);
        await finish.promise;
        yield completed;
      },
    },
    Tts: { speak: ({ text }) => { spoken.push(text); return speech.promise; } },
  };
  const assistant = new Assistant(() => {});
  await assistant.primary();
  await tick();
  assert.deepEqual(assistant.snapshot().parts.map(p => p.kind), [...work.map(p => p.kind), 'markdown']);
  assert.equal(assistant.snapshot().parts[1].toolName, 'weather');
  assert.equal(assistant.snapshot().generating, true);
  assert.deepEqual(spoken, ['晴天。']);
  more.resolve();
  await tick();
  assert.equal(assistant.snapshot().answer, '**晴天**。温度 3.5 度。带水');
  assert.deepEqual(spoken, ['晴天。']);
  speech.resolve();
  await tick();
  assert.deepEqual(spoken, ['晴天。', '温度 3.5 度。']);
  finish.resolve();
  await tick();
  assert.deepEqual(spoken, ['晴天。', '温度 3.5 度。', '带水']);
  assert.equal(assistant.snapshot().phase, 'done');
});

/** Muting stops the current sentence only. Closing cancels both ongoing operations. */
test('mute keeps streaming and closing drops late speech and text', async () => {
  const next = Promise.withResolvers(), end = Promise.withResolvers(), speech = Promise.withResolvers();
  const spoken = [], stopped = [];
  globalThis.ToolPkg = { ui: { floatingWindows: { record: async () => ({ audio: [1] }) } } };
  globalThis.Tools = {
    Stt: { transcribe: async () => ({ text: 'hello' }) },
    Chat: {
      listChats: async () => ({ currentChatId: 'chat' }),
      async *sendMessageStreaming() {
        yield snapshot('One. Two.');
        await next.promise;
        yield snapshot('One. Two. Three.');
        await end.promise;
        yield snapshot('Late.');
      },
      cancel: async id => stopped.push(id),
    },
    Tts: {
      speak: ({ text }) => { spoken.push(text); return speech.promise; },
      cancel: async id => stopped.push(id),
    },
  };
  const assistant = new Assistant(() => {});
  await assistant.primary();
  await tick();
  await assistant.toggleAudio();
  assert.deepEqual(stopped, ['assistant-1-1']);
  assert.equal(assistant.snapshot().generating, true);
  await assistant.toggleAudio();
  next.resolve();
  await tick();
  assert.deepEqual(spoken, ['One.', 'Three.']);
  await assistant.dispose();
  speech.resolve();
  end.resolve();
  await tick();
  assert.deepEqual(stopped, ['assistant-1-1', 'assistant-1-3', 'chat']);
  assert.equal(assistant.snapshot().answer, 'One. Two. Three.');
  assert.deepEqual(spoken, ['One.', 'Three.']);
});

/** Checks compiled screen props only; native semantics and TalkBack remain Flutter/device checks. */
test('phase names are localized once, independent of level, and preserve the bubble expand gesture', async () => {
  const state = { ...new Assistant(() => {}).snapshot(), layout: 'bubble' };
  const resized = [];
  let level = 0;
  const session = { snapshot: () => state, resize: async layout => { resized.push(layout); } };
  const ctx = {
    UI: new Proxy({}, { get: (_, type) => (props = {}, children = []) => ({
      type, props, children: Array.isArray(children) ? children : [children],
    }) }),
    Modifier: new Proxy({}, { get: (_, name) => (...args) => ({ name, args }) }),
    useState(key, initial) { return [key === 'assistantWindow' ? true : key === 'level' ? level : initial, () => {}]; },
    useRef(key, initial) { return { current: key === 'session' ? session : initial }; },
    useEffect() {}, // No microphone polling, timers or host effects in this props check.
    reportError(error) { throw error; },
  };
  const render = (energy = 0) => { level = energy; return screenModule.default(ctx); };
  const nodes = node => [node, ...node.children.flatMap(nodes)];
  const phases = {
    idle: 'ready', listening: 'listen', recognizing: 'transcribe', thinking: 'think', speaking: 'speaking',
    done: 'done', error: 'error', capturing: 'capturing', review: 'check', preparing: 'preparing',
    silent: 'again', noChat: 'missing', noReply: 'empty', stopping: 'stopping',
  };
  const translations = {
    'zh-CN': ['我在听', '正在识别你的话…', '正在思考…', '正在朗读', '本轮已结束', '语音助理出错', '展开为半屏'],
    en: ['I’m listening', 'Transcribing…', 'Thinking…', 'Reading aloud', 'Response complete', 'Assistant error', 'Expand to half screen'],
    fr: ['Je vous écoute', 'Transcription…', 'Je réfléchis…', 'Lecture à voix haute', 'Réponse terminée', 'Erreur de l’assistant', 'Ouvrir en demi-écran'],
    ru_RU: ['Я слушаю', 'Распознаю речь…', 'Думаю…', 'Читаю ответ вслух', 'Ответ завершён', 'Ошибка помощника', 'Развернуть на половину экрана'],
  };
  for (const [locale, expected] of Object.entries(translations)) {
    globalThis.getLang = () => locale;
    const copy = strings();
    assert.deepEqual(['listen', 'transcribe', 'think', 'speaking', 'done', 'error', 'expand'].map(key => copy[key]), expected);
    let root;
    for (const [phase, key] of Object.entries(phases)) {
      Object.assign(state, { phase, error: phase === 'error' ? 'Audio unavailable' : '' });
      root = render();
      const tree = nodes(root), tip = root.children[0], canvas = tip.children[0];
      assert.deepEqual(tree.map(node => node.type), ['Box', 'Tooltip', 'Canvas']);
      assert.equal(tip.props.message, [copy[key], ...(state.error ? [state.error] : []), copy.expand].join('. '));
      assert.equal(tree.some(node => node.props.semantics?.label || node.props.onClick), false, 'no additive label or second click');
      assert.deepEqual([canvas.props.key, canvas.props.width, canvas.props.height], ['orb', 56, 56]);
      assert.equal(root.props.fillMaxSize, true);
      assert.equal(root.props.contentAlignment, 'center');
    }
    const gestures = nodes(root).filter(node => node.props.modifier);
    assert.equal(gestures.length, 1);
    assert.equal(root.props.modifier.name, 'tapGestures');
    await root.props.modifier.args[0].onTap();
  }
  assert.deepEqual(resized, ['half', 'half', 'half', 'half']);

  globalThis.getLang = () => 'en';
  Object.assign(state, { phase: 'listening', error: '' });
  const quiet = render(0), loud = render(1);
  assert.equal(quiet.children[0].props.message, loud.children[0].props.message);
  assert.notDeepEqual(quiet.children[0].children[0].props.commands, loud.children[0].children[0].props.commands);
});
