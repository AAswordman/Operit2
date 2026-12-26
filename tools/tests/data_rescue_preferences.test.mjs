import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

/** Reads the production identity selector and secret projection without starting Core. */
function fixture() {
  const worker = readFileSync(new URL('../../apps/flutter/app/web/runtime/src/operit_data_rescue_worker.ts', import.meta.url), 'utf8');
  const identity = worker.slice(worker.indexOf('function identityCatalog('), worker.indexOf('async function identityDirectory('));
  const capture = worker.slice(worker.indexOf('function captureSecrets('), worker.indexOf('async function createSnapshot('));
  const code = stripTypeScriptTypes(identity + capture, { mode: 'transform' });
  return new Function('startupLocal', 'identityPattern', 'bootstrapKey', 'contract', 'codec', `${code}; return { selectedIdentity, captureSecrets };`)(
    { catalog: JSON.stringify({ activeIdentityId: 'identity-a', identities: [{id:'identity-a',name:'A'}, {id:'identity-b',name:'B'}] }),
      'operit2.identities.identity-a.secrets.fixture': 'YQ==', 'operit2.identities.identity-b.secrets.fixture': 'Yg==' },
    /^identity-[a-z0-9-]+$/, 'catalog', { secretKeys: ['fixture'] }, op => assert.equal(op, 'validateSnapshotSecrets'));
}

/** Exports the selected owner's registered values even when another identity is active. */
test('browser snapshot reads only selected identity secrets', () => {
  const {selectedIdentity, captureSecrets} = fixture();
  assert.deepEqual(captureSecrets(selectedIdentity('identity-b')), {fixture: 'Yg=='});
});

/** Rejects missing and unregistered targets without substituting the active identity. */
test('browser snapshot requires a registered identity', () => {
  const {selectedIdentity} = fixture();
  assert.throws(() => selectedIdentity(undefined), /Select/);
  assert.throws(() => selectedIdentity('identity-c'), /Unknown/);
});

/** Runs the actual browser maintenance dispatcher with controllable worker completion. */
function maintenanceDispatcher(executeWorker, workerOpen = true) {
  const source = readFileSync(new URL('../../apps/flutter/app/web/runtime/src/operit_data_rescue.ts', import.meta.url), 'utf8');
  const start = source.indexOf('async function execute(encoded: string)');
  assert.ok(start >= 0);
  const code = stripTypeScriptTypes(source.slice(start), { mode: 'transform' });
  return new Function('executeWorker', 'workerOpen', 
    'const globals = {}; let nextJob = 0; let job = null; const maintenanceWorker = workerOpen ? {} : null; const isDataRescuePage = () => true; ' + code + '; return globals.__operitDataRescue;'
  )(executeWorker, workerOpen);
}

/** Closes the session only after an accepted browser maintenance task has completed. */
test('browser maintenance close waits for active work before releasing its worker', async () => {
  let finish;
  const running = new Promise(resolve => { finish = resolve; });
  const operations = [];
  const execute = maintenanceDispatcher(async request => {
    operations.push(request.operation);
    if (request.operation === 'configureAutomatic') return await running;
    assert.equal(request.operation, 'close');
    return { ok: true, value: null };
  });
  const started = JSON.parse(await execute(JSON.stringify({ operation: 'start', request: { operation: 'configureAutomatic' } })));
  assert.equal(started.ok, true);
  const closing = execute(JSON.stringify({ operation: 'close' }));
  await Promise.resolve();
  assert.deepEqual(operations, ['configureAutomatic']);
  finish({ ok: true, value: {} });
  assert.deepEqual(JSON.parse(await closing), { ok: true, value: null });
  assert.deepEqual(operations, ['configureAutomatic', 'close']);
});

/** Disposing an unopened or already released session does not create a new worker or acquire a lock. */
test('browser maintenance close is idle when its worker is absent', async () => {
  const execute = maintenanceDispatcher(() => { throw new Error('must not create maintenance work'); }, false);
  assert.deepEqual(JSON.parse(await execute(JSON.stringify({ operation: 'close' }))), { ok: true, value: null });
});
