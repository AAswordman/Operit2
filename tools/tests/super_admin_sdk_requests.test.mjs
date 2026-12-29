import assert from 'node:assert/strict';
import test from 'node:test';
import vm from 'node:vm';
import { loadSuperAdmin } from './fixtures/super_admin_runtime.mjs';
import { installScopedHostRuntime, installGeneratedToolsRuntime } from './fixtures/scoped_host_runtime.mjs';

/** Runs the production plugin through the generated SDK and strict structured transport. */
function fixture() {
  const calls = [], sessions = new Map(), streams = new Map(), intermediate = [];
  const context = vm.createContext({
    console: { log() {}, error() {} },
    /** Supplies the plugin's owning chat without device-specific state. */
    getChatId() { return 'sdk-regression'; },
    /** Captures live output independently of the final receipt. */
    sendIntermediateResult(value) { intermediate.push(structuredClone(value)); },
  });
  const registry = installScopedHostRuntime(context);
  /** Creates a host identity only after the request passes the real SDK snapshot. */
  function createSession(request) {
    const session = { sessionId: `session-${sessions.size}`, sessionName: request.sessionName };
    sessions.set(session.sessionId, session);
    return session;
  }
  context.__operitNativeCallToolStructured = registry.binding((requestId, type, name, parameters) => {
    assert.equal(type, 'default');
    calls.push({ name, parameters: structuredClone(parameters) });
    let data;
    switch (name) {
      case 'get_terminal_info':
        data = { defaultProfileId: 'default', profiles: [
          { id: 'default', available: true }, { id: 'selected', available: true },
        ] };
        break;
      case 'terminal_observe': {
        const observation = parameters.observation;
        switch (observation.op) {
          case 'session':
            data = { result: createSession(observation) };
            break;
          case 'runstream': {
            const session = createSession(observation.request);
            const handle = `stream-${streams.size}`;
            streams.set(handle, [
              { type: 'start', ...session },
              { type: 'chunk', ...session, chunk: 'ok\n' },
              { type: 'completed', result: { ...session, output: 'ok\n', exitCode: 0 } },
            ]);
            data = { handle };
            break;
          }
          case 'next':
            data = { event: streams.get(observation.handle).shift() };
            break;
          case 'close':
            assert.ok(streams.delete(observation.handle));
            data = {};
            break;
          default: throw new Error(`Unexpected observation: ${observation.op}`);
        }
        break;
      }
      case 'close_terminal_session':
        assert.ok(sessions.delete(parameters.session_id));
        data = { sessionId: parameters.session_id, success: true };
        break;
      case 'input_in_terminal_session':
        assert.ok(sessions.has(parameters.session_id));
        data = 'Input accepted';
        break;
      default: throw new Error(`Unexpected host tool: ${name}`);
    }
    registry.settle(requestId, { success: true, data }, false);
  });
  installGeneratedToolsRuntime(context, '2.0.1');
  return { ...loadSuperAdmin(context), context, calls, sessions, streams, intermediate };
}

/** Keeps omitted launch fields absent and preserves explicit directories and profiles. */
test('super_admin launches pass strict SDK transport with optional cwd and profileId', async () => {
  for (const method of ['terminal', 'terminal_open']) {
    for (const options of [{}, { cwd: undefined, profileId: undefined },
      { cwd: '.' }, { cwd: '../../../项目 A', profileId: 'selected' }]) {
      const f = fixture();
      const result = await f.tools[method]({ ...options, ...(method === 'terminal' ? { command: 'pwd' } : {}) });
      const observation = f.calls.find(call => call.name === 'terminal_observe').parameters.observation;
      const request = method === 'terminal' ? observation.request : observation;
      assert.equal(Object.hasOwn(request, 'cwd'), options.cwd !== undefined);
      assert.equal(request.cwd, options.cwd);
      assert.equal(request.profileId, options.profileId === 'selected' ? 'selected' : 'default');
      assert.equal(f.intermediate.some(value => typeof value === 'string' && value.includes('Using the default profile')), false);
      if (method === 'terminal') {
        assert.equal(request.command, 'pwd');
        assert.equal(result.exitCode, 0);
        assert.equal(result.sessionState, 'closed');
        assert.ok(f.intermediate.includes('ok\n'));
      } else {
        assert.equal(f.sessions.size, 1);
        await f.tools.close({ sessionId: result.sessionId });
      }
      await new Promise(setImmediate);
      assert.equal(f.sessions.size, 0);
      assert.equal(f.streams.size, 0);
      assert.equal(f.context.refs, 0);
    }
    const deleted = fixture();
    await assert.rejects(deleted.tools[method]({ command: 'pwd', profileId: 'deleted' }), /not registered: deleted/);
    assert.equal(deleted.calls.some(call => call.name === 'terminal_observe'), false);
    assert.equal(deleted.sessions.size, 0);
  }
});

/** Exercises text-only, key-only and combined input without serializing absent fields. */
test('super_admin input passes only supplied text and control through the SDK', async () => {
  for (const options of [{ input: 'pwd' }, { control: 'enter' }, { input: 'c', control: 'ctrl' }, { input: '' }]) {
    const f = fixture();
    const session = await f.tools.terminal_open({ cwd: '.' });
    const result = await f.tools.input({ sessionId: session.sessionId, ...options });
    assert.deepEqual(f.calls.find(call => call.name === 'input_in_terminal_session').parameters,
      { session_id: session.sessionId, ...options });
    assert.deepEqual(structuredClone(result), { sessionId: session.sessionId, ...options, result: 'Input accepted' });
    await assert.rejects(f.tools.input({ sessionId: session.sessionId }), /input和control/);
    assert.equal(f.calls.filter(call => call.name === 'input_in_terminal_session').length, 1);
    await f.tools.close({ sessionId: session.sessionId });
    await new Promise(setImmediate);
    assert.equal(f.context.refs, 0);
  }
});
