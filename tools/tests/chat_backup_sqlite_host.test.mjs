import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { DatabaseSync } from 'node:sqlite';
import vm from 'node:vm';
import test from 'node:test';

const source = readFileSync(new URL('../../apps/flutter/app/web/runtime/src/operit_runtime_bridge.ts', import.meta.url), 'utf8');

/** Executes the actual export and connection lifecycle functions without launching a browser. */
function fixture() {
  let foreignKeys = '1';
  let closed = false;
  const image = new TextEncoder().encode('SQLite format 3\0native-pages');
  const writes = new Map();
  const connections = new Map([['source', { path: 'runtime/live.sqlite', db: {
    export() { foreignKeys = '0'; return image; },
    run(sql) { foreignKeys = sql.split(' = ')[1]; },
    close() { closed = true; },
  } }]]);
  const helperStart = source.indexOf('  function exportSqliteDatabase(');
  const helperEnd = source.indexOf('  function sqliteTransaction(', helperStart);
  const methodsStart = source.indexOf('      close(id: string): void {', source.indexOf('    sqlite: registerWorkerHostModule({'));
  const methodsEnd = source.indexOf('      open(path: string,', methodsStart);
  assert.ok(helperStart >= 0 && helperEnd > helperStart && methodsEnd > methodsStart);
  const code = `${source.slice(helperStart, helperEnd)}\nconst host = {${source.slice(methodsStart, methodsEnd)}}; ({ ...host, saveSqliteDatabase });`;
  const host = vm.runInNewContext(stripTypeScriptTypes(code), {
    runtimePrefix: 'runtime',
    sqliteConnections: connections,
    querySqlite: () => [{ values: [{ kind: 'integer', value: foreignKeys }] }],
    storageHasFile: (_, path) => writes.has(path),
    storageWrite: (_, path, bytes) => writes.set(path, bytes),
  });
  return { host, image, writes, connections, foreignKeys: () => foreignKeys, closed: () => closed };
}

test('database persistence preserves foreign keys before file copying', () => {
  const f = fixture();
  f.host.saveSqliteDatabase(f.connections.get('source'));
  assert.equal(f.writes.get('runtime/live.sqlite'), f.image);
  assert.equal(f.foreignKeys(), '1');
});

test('closing the database before file copying releases memory and its registry entry', () => {
  const f = fixture();
  f.host.close('source');
  assert.equal(f.closed(), true);
  assert.equal(f.connections.size, 0);
});

test('a journal reader pins one image, refreshes on publication, and never writes it back', () => {
  const path = 'runtime/journal.sqlite';
  const images = new Map([[path, Uint8Array.of(0)]]);
  const select = 'SELECT version FROM journal';
  const update = 'UPDATE journal SET version = 1';
  let reads = 0;
  let writes = 0;

  // One byte stands in for a persisted image. SQLite enforces the actual transaction and PRAGMA behavior.
  const SQLite = { Database: class {
    constructor(bytes) {
      this.db = new DatabaseSync(':memory:');
      this.db.exec('CREATE TABLE journal (version INTEGER)');
      this.db.prepare('INSERT INTO journal VALUES (?)').run(bytes[0]);
    }
    run(sql, params = []) { this.changes = this.db.prepare(sql).run(...params).changes; }
    getRowsModified() { return this.changes; }
    export() { return Uint8Array.of(this.db.prepare(select).get().version); }
    close() { this.db.close(); }
  } };
  const helperStart = source.indexOf('  function sqliteImageVersion(');
  const helperEnd = source.indexOf('  function sqliteParam(', helperStart);
  const methodsStart = source.indexOf('    sqlite: registerWorkerHostModule({');
  const methodsEnd = source.indexOf('    terminalFilesystem:', methodsStart);
  assert.ok(helperStart >= 0 && helperEnd > helperStart && methodsStart >= 0 && methodsEnd > methodsStart);
  const code = `${source.slice(helperStart, helperEnd)}
    let sqliteConnectionIndex = 0, sqliteTransactionIndex = 0;
    const sqliteConnections = new Map(), sqliteTransactions = new Map();
    ({${source.slice(methodsStart, methodsEnd)}}).sqlite;`;
  const host = vm.runInNewContext(stripTypeScriptTypes(code), {
    SQLite,
    registerWorkerHostModule: module => module,
    runtimePrefix: 'runtime',
    isRuntimeWorker: () => true,
    workerStorageAddress: (prefix, path) => ({ prefix, path }),
    runtimeGlobal: { __operitRuntimeWorkerStorage: { contentVersion: (_, path) => images.get(path) } },
    storageRead: (_, path) => { reads++; return images.get(path); },
    storageWrite: (_, path, image) => { writes++; images.set(path, image); },
    sqliteParams: params => params,
    querySqlite: (db, sql, params) => db.db.prepare(sql).all(...params).map(row => ({
      values: Object.values(row).map(value => ({ kind: 'integer', value: String(value) })),
    })),
  });
  const writer = host.open(path);
  const reader = host.open(path, true);
  const write = host.beginTransaction(writer);
  host.transactionExecute(write, update, []);
  const first = host.beginTransaction(reader, true);
  const version = tx => host.transactionQuery(tx, select, [])[0].values[0].value;
  assert.equal(version(first), '0');
  host.commitTransaction(write);
  assert.equal(version(first), '0');
  assert.throws(() => host.transactionExecute(first, update, []), /read-only/);
  assert.throws(() => host.transactionQuery(first, update, []), /readonly/);
  host.commitTransaction(first);
  assert.equal(writes, 1);
  assert.equal(reads, 2);

  const next = host.beginTransaction(reader, true);
  assert.equal(version(next), '1');
  host.rollbackTransaction(next);
  assert.equal(host.query(reader, select, [])[0].values[0].value, '1');
  assert.equal(reads, 3);
  assert.equal(writes, 1);
  host.close(reader);
  host.close(writer);
});
