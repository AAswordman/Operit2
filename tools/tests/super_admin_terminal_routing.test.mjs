import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { loadSuperAdmin } from './fixtures/super_admin_runtime.mjs';
import test from 'node:test';
import vm from 'node:vm';

const root = new URL('../../', import.meta.url);
const androidImplementations = { bash: 'proot', shell: 'android-system' };

/** Reads current production source rather than generated package artifacts. */
function source(path) {
  return readFileSync(new URL(path, root), 'utf8');
}

/** Loads Super Admin with strict, explicitly typed terminal tools and complete host results. */
function fixture({ platform = 'android', defaultType = 'bash', implementations = androidImplementations, output = 'ok\n', timedOut = false, closeError } = {}) {
  const sessions = new Map();
  const receipts = new Map();
  const calls = [];
  const files = new Map();
  const errors = [];
  const intermediate = [];
  let chatId = 'chat-a';
  let sessionSequence = 0;
  let now = 0;
  const terminalInfo = {
    platform,
    terminal: implementations[defaultType],
    terminalType: defaultType,
    types: Object.entries(implementations).map(([terminalType, terminal]) => ({ terminal, terminalType, available: true })),
  };
  const context = vm.createContext({
    exports: {},
    Date: class extends Date { /** Supplies a deterministic idle clock. */ static now() { return now; } },
    OPERIT_CLEAN_ON_EXIT_DIR: '/operitapp/data/temp/clean_on_exit',
    /** Supplies the active chat identity without a platform-dependent branch. */
    getChatId() { return chatId; },
    /** Captures the live package execution output separately from its final return value. */
    sendIntermediateResult(event) { intermediate.push(structuredClone(event)); },
    console: {
      /** Keeps command logging out of test output. */
      log() {},
      /** Records errors without changing their propagation. */
      error(...args) { errors.push(args); },
    },
    Tools: {
      Files: {
        /** Records creation of the virtual temporary output directory. */
        async mkdir(path, parents) { calls.push({ operation: 'mkdir', path, parents }); },
        /** Saves oversized command output inside the mocked virtual filesystem. */
        async write(path, content, append) {
          assert.equal(append, false);
          files.set(path, content);
        },
      },
      System: {
        terminal: {
          /** Streams startup and output, retaining the invocation until the host completes it. */
          async *runStream(request) {
            calls.push({ operation: 'observe', observation: { op: 'runStream', ...structuredClone(request) } });
            const created = await this.open(request);
            const session = [...sessions.values()].find(value => value.sessionId === created.sessionId);
            const completion = new Promise(resolve => { session.finish = resolve; });
            session.receipt = { ...created, command: request.command, output, exitCode: 0, timedOut: false,
              internalMetadata: {command: request.command} };
            receipts.set(created.sessionId, session.receipt);
            yield {type:'start', ...created, command:request.command};
            yield {type:'chunk', ...created, command:request.command, chunk:output, chunkIndex:0, receivedChars:output.length};
            if (timedOut) await completion;
            session.commandRunning = false;
            yield {type:'completed', result:session.receipt};
          },
          /** Models a fresh PTY process rather than the legacy reusable session API. */
          async open(request) {
            const terminalType = request.terminalType;
            if (!Object.hasOwn(implementations, terminalType)) throw new Error(`Unsupported terminal type: ${terminalType}`);
            const selected = terminalInfo.profiles?.find(profile => profile.id === request.profileId);
            const session = { sessionId: `session-${++sessionSequence}`, sessionName: request.sessionName,
              platform, terminal: selected?.terminal ?? implementations[terminalType], terminalType, commandRunning: true, isNewSession: true };
            sessions.set(session.sessionId, session);
            return {...session};
          },
          /** Returns capabilities whose default may differ from the selected session. */
          async info() { return terminalInfo; },
          /** Requires exact interpreter selection and keys reusable sessions by name and type. */
          async create(name, terminalType) {
            calls.push({ operation: 'create', name, terminalType });
            if (!Object.hasOwn(implementations, terminalType)) {
              throw new Error(`Unsupported terminal type: ${terminalType}`);
            }
            const key = `${terminalType}:${name}`;
            const isNewSession = !sessions.has(key);
            if (isNewSession) {
              sessions.set(key, { sessionId: `session-${++sessionSequence}`, sessionName: name, platform, terminal: implementations[terminalType], terminalType });
            }
            return { ...sessions.get(key), isNewSession };
          },
          /** Closes only the requested session and preserves host failures. */
          async close(sessionId) {
            calls.push({ operation: 'close', sessionId });
            if (closeError) throw closeError;
            for (const [key, session] of sessions) {
              if (session.sessionId === sessionId) {
                sessions.delete(key);
                return { sessionId, success: true, message: 'Session closed' };
              }
            }
            throw new Error(`Terminal session not found: ${sessionId}`);
          },
          /** Atomically enforces identity and host idleness for cleanup. */
          async closeIfIdle(sessionId, sessionName) {
            calls.push({ operation: 'closeIfIdle', sessionId, sessionName });
            const session = [...sessions.values()].find(value => value.sessionId === sessionId);
            assert.ok(session);
            assert.ok(session.sessionName === sessionName || /^\d+$/.test(session.sessionName.slice(`${sessionName}_generation_`.length)) && session.sessionName.startsWith(`${sessionName}_generation_`));
            if (session.commandRunning) throw new Error('Command in progress');
            return this.close(sessionId);
          },
          /** Returns host state without marking the plugin's automatic checks as user activity. */
          async screen(sessionId) {
            const session = [...sessions.values()].find(value => value.sessionId === sessionId);
            if (!session) throw new Error('Session does not exist');
            return { ...session, rows: 24, cols: 80, content: output };
          },
          /** Models successful interactive input independently of command execution. */
          async input() { return 'Input accepted'; },
          /** Returns the actual selected session's identity with the command output. */
          async exec(...args) {
            const [sessionId, command] = args;
            calls.push({ operation: 'exec', args });
            const session = [...sessions.values()].find(value => value.sessionId === sessionId);
            assert.ok(session, 'Execution must target an explicitly created session');
            return { ...session, command, output, exitCode: 0, timedOut };
          },
          /** Uses the cancellable observation transport for foreground commands. */
          async execStreaming(...args) {
            const [sessionId, command] = args;
            calls.push({ operation: 'execStreaming', args });
            const session = [...sessions.values()].find(value => value.sessionId === sessionId);
            assert.ok(session, 'Execution must target an explicitly created session');
            return { ...session, command, output, exitCode: 0, timedOut };
          },
        },
      },
    },
  });
  const runtime = loadSuperAdmin(context);
  return {
    context, ...runtime, sessions, receipts, calls, files, errors, intermediate, terminalInfo,
    /** Advances the clock without sleeping. */
    setTime(value) { now = value; },
    /** Changes the active chat to exercise session identity isolation. */
    setChatId(value) { chatId = value; },
  };
}


/** Exercises the shared profile tools independently of platform-specific names. */
test('all platforms use the selected profile mapping without static path guesses', () => {
  const metadata = JSON.parse(source('plugins/packages/buildin/super_admin/src/tools.ts').match(/\/\* METADATA\s*([\s\S]*?)\*\//)[1]);
  const advice = metadata.tools.find(tool => tool.name === 'usage_advice');
  assert.equal(advice.advice, true);
  assert.deepEqual(metadata.states.map(state => state.id), ['windows', 'linux', 'macos', 'android', 'ios', 'ohos', 'web']);
  for (const state of metadata.states) {
    assert.equal(state.condition, `platform.${state.id}`);
    assert.equal(state.inheritTools, true);
    const paths = state.tools.find(tool => tool.name === 'platform_paths');
    assert.equal(paths.advice, true);
    assert.match(paths.description.zh, /^当前为 /);
    assert.match(paths.description.en, /^Current platform: /);
  }
  for (const text of Object.values(advice.description)) assert.match(text, /profileId/);
  assert.ok(metadata.tools.some(tool => tool.name === 'terminal'));
  assert.ok(metadata.tools.some(tool => tool.name === 'list_terminals'));
  assert.ok(metadata.tools.some(tool => tool.name === 'close'));
  assert.ok(!metadata.tools.some(tool => tool.name === 'terminal_wait'));
  assert.equal(fixture().tools.terminal_wait, undefined);
  assert.match(metadata.tools.find(tool => tool.name === 'terminal').description.en, /package_wait/);
  assert.deepEqual(metadata.tools.find(tool => tool.name === 'terminal').parameters.map(parameter => parameter.name), ['command', 'cwd', 'profileId']);
  assert.deepEqual(metadata.tools.find(tool => tool.name === 'terminal_open').parameters.map(parameter => parameter.name), ['cwd', 'profileId']);
  for (const name of ['powershell', 'bash', 'zsh', 'shell']) assert.ok(!metadata.tools.some(tool => tool.name === name));
});

/** Builds independent profiles sharing Bash to catch accidental interpreter-only selection. */
function profiles() {
  return [
    {id:'ubuntu_a',name:'Ubuntu A',terminal:'proot',terminalType:'bash',available:true},
    {id:'ubuntu_b',name:'Ubuntu B',terminal:'proot',terminalType:'bash',available:true},
    {id:'system',name:'System shell',terminal:'android-system',terminalType:'shell',available:true},
  ];
}

/** Creates a production-plugin fixture whose mock host routes by exact profile ID. */
function managedFixture(options = {}) {
  const f = fixture(options);
  f.terminalInfo.defaultProfileId = 'ubuntu_a';
  f.terminalInfo.profiles = profiles();
  // The fixture's old interpreter model remains useful for session lifetime and output handling.
  const originalRun = f.context.Tools.System.terminal.runStream;
  const originalOpen = f.context.Tools.System.terminal.open;
  f.context.Tools.System.terminal.runStream = async function*(request) {
    const profile = f.terminalInfo.profiles.find(value => value.id === request.profileId);
    f.calls.push({operation:'selectedProfile', profileId:request.profileId});
    yield* originalRun.call(this, {...request, sessionName:`${request.sessionName}_profile_${profile.id}`, terminalType:profile.terminalType});
  };
  f.context.Tools.System.terminal.open = async function(request) {
    if (request.terminalType !== undefined) return originalOpen.call(this, request);
    f.calls.push({operation:'interactiveDirectory', cwd:request.cwd});
    const profile = f.terminalInfo.profiles.find(value => value.id === request.profileId);
    return originalOpen.call(this, {...request, sessionName:`${request.sessionName}_profile_${profile.id}`, terminalType:profile.terminalType});
  };
  return f;
}

/** Both launch modes pass the folder separately from the unmodified command. */
test('relative workspace cwd reaches streaming and interactive launches', async () => {
  const f = managedFixture();
  const cwd = '../../../virtual/android/documents/id/项目 A';
  await f.tools.terminal({cwd, command:'ls .'});
  const request = f.calls.find(call => call.operation === 'observe').observation;
  assert.equal(request.cwd, cwd);
  assert.equal(request.command, 'ls .');
  await f.tools.terminal_open({cwd});
  assert.equal(f.calls.find(call => call.operation === 'interactiveDirectory').cwd, cwd);
});

/** Models a persistent interactive shell that exited before the plugin's next idle probe. */
async function exitedInteractive(f, profileId) {
  const result = await f.tools.terminal_open({profileId});
  f.sessions.get(result.sessionId).commandRunning = false;
  return result;
}

/** Completed one-shot commands must free bounded Host capacity without an idle clock event. */
test('one-shot commands close before returning and do not accumulate across repeated calls', async () => {
  const f = managedFixture();
  for (let index = 0; index < 32; index++) {
    const result = await f.tools.terminal({command:`echo ${index}`});
    assert.equal(result.exitCode, 0);
    assert.equal(f.sessions.size, 0);
    assert.equal(f.receipts.get(result.sessionId).output, 'ok\n');
    assert.equal(f.calls.filter(call => call.operation === 'close').length, index + 1);
  }
  await f.main.onClock();
  assert.equal(f.calls.some(call => call.operation === 'closeIfIdle'), false);
});

/** Final output must be saved before teardown and a pending close must delay the final receipt. */
test('one-shot completion saves output and awaits resource release before returning', async () => {
  const f = managedFixture({output:'x'.repeat(12001)});
  const close = f.context.Tools.System.terminal.close;
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  let settled = false;
  f.context.Tools.System.terminal.close = async function(sessionId) {
    assert.equal(f.files.size, 1);
    await gate;
    return close.call(this, sessionId);
  };
  const running = f.tools.terminal({command:'printf large'}).then(value => { settled = true; return value; });
  await new Promise(setImmediate);
  assert.equal(settled, false);
  assert.equal(f.sessions.size, 1);
  release();
  const result = await running;
  assert.equal(f.sessions.size, 0);
  assert.equal(f.files.get(result.output_saved_to), 'x'.repeat(12001));
});

/** Teardown failures must be visible instead of returning a successful receipt with leaked resources. */
test('one-shot completion reports thrown and structured close failures', async () => {
  for (const thrown of [true, false]) {
    const f = managedFixture();
    f.context.Tools.System.terminal.close = async function() {
      if (thrown) throw new Error('Host refused close');
      return {success:false, message:'Host refused close'};
    };
    await assert.rejects(f.tools.terminal({command:'pwd'}), /Host refused close/);
  }
});

/** Verifies default changes affect new commands and separate same-shell configurations keep context isolated. */
test('default and explicit profiles select separate same-interpreter sessions', async () => {
  const f = managedFixture();
  const a = await f.tools.terminal({command:'pwd'});
  const b = await f.tools.terminal({command:'pwd',profileId:'ubuntu_b'});
  const again = await f.tools.terminal({command:'pwd',profileId:'ubuntu_a'});
  assert.notEqual(a.sessionId,b.sessionId);
  assert.notEqual(a.sessionId,again.sessionId);
  assert.deepEqual({...again}, {exitCode:0, sessionId:again.sessionId, profileId:'ubuntu_a',
    terminal:'proot', terminalType:'bash', timedOut:false});
  f.terminalInfo.defaultProfileId = 'ubuntu_b';
  assert.notEqual((await f.tools.terminal({command:'pwd'})).sessionId,b.sessionId);
  assert.deepEqual(f.calls.filter(call => call.operation === 'selectedProfile').map(call => call.profileId),
    ['ubuntu_a','ubuntu_b','ubuntu_a','ubuntu_b']);
  const discovered = await f.tools.list_terminals();
  assert.equal(discovered.profiles.length,3);
  assert.equal(discovered.defaultProfileId,'ubuntu_b');
});

/** Native Bash shares its interpreter with PRoot and its host implementation with Android sh. */
test('Android Bash keeps the exact profile in both streaming and interactive launches', async () => {
  const f = managedFixture();
  const profile = {id:'android_bash', name:'Android Bash', terminal:'android-system', terminalType:'bash', available:true};
  f.terminalInfo.profiles.push(profile);
  f.terminalInfo.defaultProfileId = profile.id;
  const bash = await f.tools.terminal({command:'echo "$BASH_VERSION"'});
  assert.deepEqual({...bash}, {sessionId:bash.sessionId, profileId:profile.id, terminal:'android-system',
    terminalType:'bash', exitCode:0, timedOut:false});
  assert.deepEqual(f.intermediate[0], {sessionId:bash.sessionId, profileId:profile.id});
  const shell = await f.tools.terminal({command:'id', profileId:'system'});
  assert.equal(shell.terminalType, 'shell');
  const linux = await f.tools.terminal({command:'pwd', profileId:'ubuntu_a'});
  assert.equal(linux.terminal, 'proot');
  f.terminalInfo.defaultProfileId = 'ubuntu_a';
  const interactive = await f.tools.terminal_open({profileId:profile.id});
  assert.equal(interactive.profileId, profile.id);
  assert.equal(interactive.terminal, 'android-system');
  assert.equal(interactive.terminalType, 'bash');
  await f.tools.close({sessionId:interactive.sessionId});
});

/** Persistent interactive programs remain protected even after long periods without tool activity. */
test('interactive open preserves the live shell until explicit close', async () => {
  const f = managedFixture();
  const interactive = await f.tools.terminal_open({profileId:'ubuntu_a'});
  assert.equal(interactive.mode,'interactive');
  assert.equal(interactive.context_preserved,true);
  const command = await f.tools.terminal({command:'pwd',profileId:'ubuntu_a'});
  assert.notEqual(interactive.sessionId,command.sessionId);
  assert.equal(f.sessions.size,1);
  f.setTime(600000); await f.hooks[0].function();
  assert.equal(f.sessions.size,1);
  assert.equal([...f.sessions.values()][0].sessionId,interactive.sessionId);
  await f.tools.input({sessionId:interactive.sessionId,input:'c',control:'ctrl'});
  await f.tools.close({sessionId:interactive.sessionId});
  assert.equal(f.sessions.size,0);
});

/** Checks unknown and unavailable IDs fail before any execution reaches the host. */
test('invalid profile selection fails without starting a command', async () => {
  const f = managedFixture();
  await assert.rejects(f.tools.terminal({command:'id',profileId:'missing'}),
    /profile not configured or unavailable: missing\. Command not started\. Available profiles: .*profileId=system/);
  f.terminalInfo.profiles[0].available = false;
  await assert.rejects(f.tools.terminal({command:'id'}),/unavailable/);
  assert.equal(f.calls.length,0);
});

/** Preserves exact-profile identity and large output while the package runtime owns waiting. */
test('profile execution streams session identity and output without a terminal wait budget', async () => {
  const f = managedFixture({output:'x'.repeat(12001)});
  const first = await f.tools.terminal({command:'printf large'});
  assert.equal(first.exitCode, 0);
  assert.equal(Object.hasOwn(first, 'output'), false);
  assert.equal(f.files.get(first.output_saved_to).length,12001);
  const system = await f.tools.terminal({command:'id',profileId:'system'});
  assert.equal(f.receipts.get(system.sessionId).terminal,'android-system');
  assert.ok(f.calls.filter(call => call.operation === 'observe').every(call =>
    call.observation.op === 'runStream' && !Object.hasOwn(call.observation, 'waitMs')));
  assert.equal(f.sessions.size,0);
  assert.notEqual((await f.tools.terminal({command:'pwd'})).sessionId,first.sessionId);
});

/** Keeps one invocation alive and interactive until the original process completes. */
test('a running command streams progress and completes without another terminal invocation', async () => {
  const f = managedFixture({timedOut:true});
  let settled = false;
  const running = f.tools.terminal({command:'read answer'}).then(result => { settled = true; return result; });
  await new Promise(setImmediate);
  assert.equal(settled, false);
  const {sessionId} = f.intermediate[0];
  assert.deepEqual(f.intermediate[0], {sessionId, profileId:'ubuntu_a'});
  assert.equal(f.intermediate[1], 'ok\n');
  assert.equal((await f.tools.get_screen({sessionId})).commandRunning, true);
  await f.tools.input({sessionId,input:'answer',control:'enter'});
  f.sessions.get(sessionId).finish();
  const completed = await running;
  assert.deepEqual({...completed}, {sessionId, exitCode:0, profileId:'ubuntu_a',
    terminal:'proot', terminalType:'bash', timedOut:false});
  assert.equal(completed.exitCode, 0);
  assert.equal(f.sessions.size, 0);
  assert.equal(f.calls.filter(call => call.operation === 'observe').length, 1);
});

/** Keeps SDK scripts and internal metadata out of streamed events and final AI receipts. */
test('terminal AI results project execution data instead of forwarding SDK receipts', async () => {
  const command = `cat <<'SCRIPT'\n${'PRIVATE_SCRIPT_BODY\n'.repeat(2000)}SCRIPT`;
  for (const output of ['ok\n', '雪🌍\n'.repeat(4000)]) {
    const f = managedFixture({output});
    const first = await f.tools.terminal({command});
    const receipt = f.receipts.get(first.sessionId);
    assert.equal(receipt.command, command, 'The SDK receipt must retain the original script');
    for (const result of [first, ...f.intermediate.filter(event => typeof event === 'object')]) {
      assert.equal(Object.hasOwn(result, 'command'), false);
      assert.equal(Object.hasOwn(result, 'internalMetadata'), false);
      assert.equal(JSON.stringify(result).includes('PRIVATE_SCRIPT_BODY'), false);
      assert.equal(result.sessionId, first.sessionId);
      assert.deepEqual(Object.keys(result).sort(), result === first
        ? ['exitCode', ...(output.length > 12000 ? ['output_chars', 'output_saved_to'] : []),
          'profileId', 'sessionId', 'terminal', 'terminalType', 'timedOut']
        : ['profileId', 'sessionId']);
      if (result !== first) continue;
      assert.equal(Object.hasOwn(result, 'output'), false);
      if (output.length > 12000) {
        assert.equal(result.output_chars, output.length);
        assert.equal(f.files.get(result.output_saved_to), output);
      }
    }
    assert.equal(f.intermediate.filter(event => typeof event === 'string').join(''), output);
    assert.equal(receipt.output, output, 'The SDK receipt must retain its complete output');
    assert.equal(first.exitCode, 0);
    assert.equal(f.calls.filter(call => call.operation === 'observe').length, 1);
  }
});

/** Delivers each chunk once across early reads and completion, including repeated text and Unicode. */
test('completion metadata does not replay streamed output before or after foreground expiry', async () => {
  for (const chunks of [[], ['same\n', 'same\n', '雪🌍\r\n'], ['short output']]) {
    const output = chunks.join('');
    const f = managedFixture({output, timedOut:true});
    const original = f.context.Tools.System.terminal.runStream;
    f.context.Tools.System.terminal.runStream = async function*(request) {
      for await (const event of original.call(this, request)) {
        if (event.type !== 'chunk') { yield event; continue; }
        let receivedChars = 0;
        for (const [chunkIndex, chunk] of chunks.entries()) {
          receivedChars += chunk.length;
          yield {...event, chunk, chunkIndex, receivedChars};
        }
      }
    };
    const running = f.tools.terminal({command:'test output'});
    await new Promise(setImmediate);
    const receivedBeforeCompletion = f.intermediate.splice(0);
    const session = [...f.sessions.values()][0];
    session.finish();
    const result = await running;
    const delivered = [...receivedBeforeCompletion, ...f.intermediate];
    assert.equal(delivered.filter(event => typeof event === 'string').join(''), output);
    assert.deepEqual(delivered.filter(event => typeof event === 'object'), [{sessionId:result.sessionId, profileId:'ubuntu_a'}]);
    assert.equal(Object.hasOwn(result, 'output'), false);
    assert.equal(session.receipt.output, output);
    assert.equal(result.exitCode, 0);
  }
});

/** Compacts only terminal refresh controls while retaining diagnostic lines and completion state. */
test('terminal progress is throttled across chunks while logs and final progress survive', async () => {
  const chunks = ['diagnostic 雪🌍\r\n', ...Array.from({length:200}, (_, i) => `\rReceiving objects: ${(i + 1) / 2}%`),
    '\nwarning: keep this\nsame\nsame\n', '\rFinal phase: 1%', '\rFinal phase: 100%'];
  const output = chunks.join('');
  for (const fragments of [chunks, [output], Array.from(output)]) {
    const f = managedFixture({output});
    const original = f.context.Tools.System.terminal.runStream;
    f.context.Tools.System.terminal.runStream = async function*(request) {
      for await (const event of original.call(this, request)) {
        if (event.type !== 'chunk') { yield event; continue; }
        let receivedChars = 0;
        for (const [chunkIndex, chunk] of fragments.entries()) {
          receivedChars += chunk.length;
          f.setTime(Math.floor(receivedChars * 20000 / output.length));
          yield {...event, chunk, chunkIndex, receivedChars};
        }
      }
    };
    const result = await f.tools.terminal({command:'git clone fixture'});
    const compacted = f.intermediate.filter(event => typeof event === 'string').join('');
    assert.match(compacted, /diagnostic 雪🌍\r\n/);
    assert.match(compacted, /warning: keep this\nsame\nsame\n/);
    assert.match(compacted, /Receiving objects: 100%/);
    assert.match(compacted, /Final phase: 100%/);
    assert.ok((compacted.match(/Receiving objects:/g) ?? []).length <= 6, compacted);
    assert.ok(compacted.length < output.length / 5);
    assert.equal(result.exitCode, 0);
    assert.equal(f.receipts.get(result.sessionId).output, output);
  }
});

/** Keeps CRLF boundaries intact and flushes pending progress when the stream fails. */
test('terminal progress handles split controls and flushes before a stream failure', async () => {
  const chunks = ['log 雪🌍\r', '\n', '\r', 'progress 1%', '\r', 'progress 99%'];
  const f = managedFixture({output:chunks.join('')});
  const original = f.context.Tools.System.terminal.runStream;
  f.context.Tools.System.terminal.runStream = async function*(request) {
    for await (const event of original.call(this, request)) {
      if (event.type === 'completed') throw new Error('fixture stream failed');
      if (event.type !== 'chunk') { yield event; continue; }
      for (const [chunkIndex, chunk] of chunks.entries()) yield {...event, chunk, chunkIndex};
    }
  };
  await assert.rejects(f.tools.terminal({command:'fixture'}), /fixture stream failed/);
  const text = f.intermediate.filter(event => typeof event === 'string').join('');
  assert.match(text, /^log 雪🌍\r\n/);
  assert.match(text, /progress 99%/);
  assert.equal(f.sessions.size, 0);
});

/** Rejects an incomplete observation and closes its session without an idle cleanup delay. */
test('a stream without completion fails and immediately closes its session', async () => {
  const f = managedFixture();
  const original = f.context.Tools.System.terminal.runStream;
  f.context.Tools.System.terminal.runStream = async function*(request) {
    for await (const event of original.call(this, request)) {
      if (event.type !== 'completed') yield event;
    }
  };
  await assert.rejects(f.tools.terminal({command:'pwd'}), /without a completion result/);
  assert.equal(f.sessions.size, 0);
});

/** Preserves process failure codes and host errors while releasing the startup family lease. */
test('terminal streams preserve exit codes and startup failures', async () => {
  const f = managedFixture();
  const original = f.context.Tools.System.terminal.runStream;
  f.context.Tools.System.terminal.runStream = async function*() { throw new Error('Host launch failed'); };
  await assert.rejects(f.tools.terminal({command:'pwd'}), /Host launch failed/);
  assert.equal(f.calls.some(call => call.operation === 'close'), false);
  f.context.Tools.System.terminal.runStream = async function*(request) {
    for await (const event of original.call(this, request)) {
      if (event.type === 'completed') event.result.exitCode = 7;
      yield event;
    }
  };
  assert.equal((await f.tools.terminal({command:'exit 7'})).exitCode, 7);
  f.setTime(600000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 0);
});

/** Preserves real command output even when it intentionally prints the submitted script. */
test('terminal projection does not strip script text from actual stdout', async () => {
  const command = 'printf "SCRIPT_OUTPUT"';
  const f = managedFixture({output:command});
  const result = await f.tools.terminal({command});
  assert.equal(Object.hasOwn(result, 'output'), false);
  assert.equal(f.intermediate.find(event => typeof event === 'string'), command);
  assert.equal(Object.hasOwn(result, 'command'), false);
});

/** A pending original command must not prevent another tool from sending the input it needs. */
test('input and screen remain independent from a pending command result wait', async () => {
  const f = managedFixture({timedOut:true});
  let completed = false;
  const running = f.tools.terminal({command:'read answer'}).then(value => { completed = true; return value; });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(completed, false);
  const {sessionId} = f.intermediate[0];
  const other = f.tools.terminal({command:'another command'});
  await new Promise(setImmediate);
  assert.equal(f.sessions.size, 2, 'A streaming command must release its startup family lease');
  await f.tools.get_screen({sessionId});
  await f.tools.input({sessionId,input:'answer',control:'enter'});
  for (const session of f.sessions.values()) session.finish();
  assert.equal((await running).exitCode, 0);
  await other;
});

/** Proves cleanup runs from the durable Host hook without another AI tool invocation. */
test('the plugin reclaims exited interactive sessions at ten idle minutes', async () => {
  const f = managedFixture();
  assert.equal(f.hooks.length, 1);
  assert.equal(f.hooks[0].trigger.intervalMs, 60000);
  const first = await exitedInteractive(f);
  f.setTime(599999);
  await f.hooks[0].function();
  assert.equal(f.sessions.size, 1);
  f.setTime(600000);
  await f.hooks[0].function();
  assert.equal(f.sessions.size, 0);
  assert.equal(f.calls.filter(call => call.operation === 'closeIfIdle').length, 1);
  assert.notEqual((await exitedInteractive(f)).sessionId, first.sessionId);
});

/** Restarts the inactivity deadline for commands, screen reads and interactive input. */
test('interactive session activity resets only the used session deadline', async () => {
  const f = managedFixture();
  const a = await exitedInteractive(f);
  const b = await exitedInteractive(f, 'ubuntu_b');
  f.setTime(500000);
  await f.tools.get_screen({sessionId:a.sessionId});
  f.setTime(600000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  assert.equal([...f.sessions.values()][0].sessionId, a.sessionId);
  assert.ok(f.calls.some(call => call.operation === 'closeIfIdle' && call.sessionId === b.sessionId));
  f.setTime(1000000);
  await f.tools.input({sessionId:a.sessionId,input:'pwd'});
  f.setTime(1500000);
  await exitedInteractive(f);
  f.setTime(2099999);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  f.setTime(2100000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 0);
});

/** Keeps a silent running command protected even after many inactivity intervals. */
test('a silent streaming command stays protected until completion and then closes immediately', async () => {
  const f = managedFixture({timedOut:true});
  const running = f.tools.terminal({command:'silent build'});
  await new Promise(setImmediate);
  f.setTime(3600000);
  await f.main.onClock();
  assert.equal(f.calls.filter(call => call.operation === 'closeIfIdle').length, 0);
  assert.equal(f.calls.filter(call => call.operation === 'close').length, 0);
  [...f.sessions.values()][0].finish();
  await running;
  assert.equal(f.sessions.size, 0);
  assert.equal(f.calls.filter(call => call.operation === 'close').length, 1);
  f.setTime(4200000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 0);
});

/** Ensures a live interactive shell does not retain another exited shell in the same chat. */
test('an exited interactive session is reclaimed while another shell is running', async () => {
  const f = managedFixture();
  const first = await exitedInteractive(f);
  const idle = [...f.sessions.values()][0];
  idle.commandRunning = true;
  const running = await exitedInteractive(f);
  const busy = [...f.sessions.values()].find(session => session.sessionId === running.sessionId);
  busy.commandRunning = true;
  idle.commandRunning = false;
  f.setTime(600000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  assert.notEqual([...f.sessions.values()][0].sessionId, first.sessionId);
  busy.commandRunning = false;
  await f.tools.get_screen({sessionId:busy.sessionId});
  f.setTime(1200000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  f.setTime(1800000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 0);
});

/** Protects an in-flight interaction and counts idleness from its completion. */
test('cleanup does not interrupt a pending screen read', async () => {
  const f = managedFixture();
  const result = await exitedInteractive(f);
  const original = f.context.Tools.System.terminal.screen;
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  f.context.Tools.System.terminal.screen = async function(sessionId) {
    await gate;
    return original.call(this,sessionId);
  };
  f.setTime(500000);
  const reading = f.tools.get_screen({sessionId:result.sessionId});
  await new Promise(resolve => setImmediate(resolve));
  f.setTime(1100000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  release();
  await reading;
  f.context.Tools.System.terminal.screen = original;
  f.setTime(1699999);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  f.setTime(1700000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 0);
});

/** Reproduces the diagnostic's pending cleanup screen and checks both profiles can still execute. */
test('a pending idle screen probe cannot block commands in either profile', async () => {
  const f = managedFixture();
  const first = await exitedInteractive(f);
  const screen = f.context.Tools.System.terminal.screen;
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  f.context.Tools.System.terminal.screen = async function(sessionId) {
    if (sessionId === first.sessionId) await gate;
    return screen.call(this, sessionId);
  };
  f.setTime(600000);
  const cleanup = f.main.onClock();
  await new Promise(setImmediate);
  const completed = [];
  const commands = ['ubuntu_a', 'ubuntu_b'].map(profileId =>
    f.tools.terminal({command:'echo alive', profileId}).then(result => {
      completed.push(profileId);
      return result;
    }));
  try {
    await new Promise(setImmediate);
    assert.deepEqual([...completed].sort(), ['ubuntu_a', 'ubuntu_b']);
  } finally {
    release();
    await Promise.all([cleanup, ...commands]);
  }
  assert.ok(![...f.sessions.values()].some(session => session.sessionId === first.sessionId),
    'New processes do not reuse the idle process observed by this probe');
});

/** Reproduces a suspended close without letting it hold a different profile's session lease. */
test('a pending idle close only delays acquisition of its own session family', async () => {
  const f = managedFixture();
  const first = await exitedInteractive(f);
  const close = f.context.Tools.System.terminal.closeIfIdle;
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  f.context.Tools.System.terminal.closeIfIdle = async function(...args) {
    await gate;
    return close.apply(this, args);
  };
  f.setTime(600000);
  const cleanup = f.main.onClock();
  await new Promise(setImmediate);
  const completed = [];
  const commands = ['ubuntu_a', 'ubuntu_b'].map(profileId =>
    f.tools.terminal({command:'echo alive', profileId}).then(result => {
      completed.push(profileId);
      return result;
    }));
  try {
    await new Promise(setImmediate);
    assert.deepEqual([...completed], ['ubuntu_b']);
  } finally {
    release();
    await Promise.all([cleanup, ...commands]);
  }
  assert.ok(![...f.sessions.values()].some(session => session.sessionId === first.sessionId));
});

/** Keeps a delayed observation single-flight while allowing another session's reclamation. */
test('overlapping idle sweeps do not duplicate a pending probe or delay another profile cleanup', async () => {
  const f = managedFixture();
  const a = await exitedInteractive(f);
  const b = await exitedInteractive(f, 'ubuntu_b');
  const screen = f.context.Tools.System.terminal.screen;
  const probes = [];
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  f.context.Tools.System.terminal.screen = async function(sessionId) {
    probes.push(sessionId);
    if (sessionId === a.sessionId) await gate;
    return screen.call(this, sessionId);
  };
  f.setTime(600000);
  const firstSweep = f.main.onClock();
  const secondSweep = f.main.onClock();
  try {
    await new Promise(setImmediate);
    assert.equal(probes.filter(id => id === a.sessionId).length, 1);
    assert.equal(probes.filter(id => id === b.sessionId).length, 1);
    assert.ok(![...f.sessions.values()].some(session => session.sessionId === b.sessionId));
  } finally {
    release();
    await Promise.all([firstSweep, secondSweep]);
  }
});

/** Invalidates old probes by activity revision even when the session becomes idle again. */
test('a delayed idle probe cannot close a session used and released since its snapshot', async () => {
  const f = managedFixture();
  const first = await exitedInteractive(f);
  const screen = f.context.Tools.System.terminal.screen;
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  f.context.Tools.System.terminal.screen = async function(sessionId) {
    await gate;
    return screen.call(this, sessionId);
  };
  f.setTime(600000);
  const cleanup = f.main.onClock();
  await new Promise(setImmediate);
  try {
    await f.tools.input({sessionId:first.sessionId,input:'c',control:'ctrl'});
    f.setTime(1200000);
  } finally {
    release();
    await cleanup;
  }
  assert.equal(f.sessions.size, 1, 'The stale screen must not authorize closing the reused session');
  f.context.Tools.System.terminal.screen = screen;
  await f.main.onClock();
  assert.equal(f.sessions.size, 0, 'A fresh probe can reclaim it after the new idle period');
});

/** Releases the close barrier even when the Host rejects closing the session. */
test('a failed idle close releases waiting acquisition and preserves the original error', async () => {
  const f = managedFixture();
  const first = await exitedInteractive(f);
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  f.context.Tools.System.terminal.closeIfIdle = async function() {
    await gate;
    throw new Error('Host refused close');
  };
  f.setTime(600000);
  const cleanup = f.main.onClock();
  await new Promise(setImmediate);
  const command = exitedInteractive(f);
  release();
  await cleanup;
  assert.notEqual((await command).sessionId, first.sessionId);
  assert.match(f.errors[0][0], /Host refused close/);
  f.context.Tools.System.terminal.closeIfIdle = async function() {
    throw new Error('Host refused close');
  };
  f.setTime(1200000);
  await f.main.onClock();
  assert.equal(f.errors.length, 2, 'Each of the two distinct sessions reports its own close failure once');
  f.setTime(1800000);
  await f.main.onClock();
  assert.equal(f.errors.length, 2, 'Repeated failures on the same sessions are not logged again');
});

/** Checks independent Host activity for a persistent interactive shell. */
test('a live interactive shell is not closed and restarts idleness when it exits', async () => {
  const f = managedFixture();
  await exitedInteractive(f);
  const session = [...f.sessions.values()][0];
  session.commandRunning = true;
  f.setTime(600000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  session.commandRunning = false;
  f.setTime(1200000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  f.setTime(1800000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 0);
});

/** Keeps conditional-close rejection visible without escalating to an unconditional close. */
test('a command starting between observation and close is preserved', async () => {
  const f = managedFixture();
  await exitedInteractive(f);
  f.context.Tools.System.terminal.closeIfIdle = async () => { throw new Error('Command in progress'); };
  f.setTime(600000);
  await f.main.onClock();
  assert.equal(f.sessions.size, 1);
  assert.equal(f.calls.some(call => call.operation === 'close'), false);
  assert.match(f.errors[0][0], /Command in progress/);
});

/** Ensures plugin ownership excludes terminals created directly in the workspace. */
test('manual terminals are excluded and explicit close removes the cleanup record', async () => {
  const f = managedFixture();
  const manual = await f.context.Tools.System.terminal.create('workspace-tab', 'bash');
  const owned = await exitedInteractive(f);
  await f.tools.close({sessionId:owned.sessionId});
  f.setTime(600000);
  await f.main.onClock();
  assert.deepEqual([...f.sessions.values()].map(session => session.sessionId), [manual.sessionId]);
  assert.equal(f.calls.some(call => call.operation === 'closeIfIdle'), false);
});

/** Keeps the new container discoverable while preserving all existing tool names. */
test('the ToolPkg manifest owns the existing super_admin tool namespace', () => {
  const manifest = JSON.parse(source('plugins/packages/buildin/super_admin/manifest.json'));
  assert.equal(manifest.main, 'dist/main.js');
  assert.deepEqual(manifest.subpackages, [{id:'super_admin',entry:'dist/tools.js'}]);
  assert.equal(manifest.enabled_by_default, true);
});
