import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('../../apps/flutter/thirdparty/file_selector_ohos/ohos/src/main/ets/file_selector/OhosLocalDirectoryAccess.ets', import.meta.url), 'utf8')
  .replace(/^import fs .*;\s*/m, '')
  .replace('export class OhosLocalDirectoryAccess', 'class OhosLocalDirectoryAccess');
const script = new vm.Script(`${stripTypeScriptTypes(source)}\nglobalThis.DirectoryAccess = OhosLocalDirectoryAccess;`);

/// Executes the real ArkTS directory owner against an isolated filesystem model.
function createAccess() {
  const entries = new Map([
    ['/sandbox/files', 'dir'],
    ['/sandbox/files/Documents', 'dir'],
    ['/sandbox/files/Documents/notes.txt', 'file'],
    ['/sandbox/files/.hidden', 'dir'],
    ['/sandbox/files/linked', 'symlink'],
    ['/sandbox/files/read-only', 'readonly'],
  ]);
  const fs = {
    AccessModeType: { WRITE: 2 },
    async lstat(path) {
      const type = entries.get(path);
      if (!type) throw Error(`missing: ${path}`);
      return { isDirectory: () => type === 'dir' || type === 'readonly', isSymbolicLink: () => type === 'symlink' };
    },
    async listFile(path) {
      return [...entries.keys()].filter((entry) => entry.startsWith(`${path}/`) && !entry.slice(path.length + 1).includes('/'))
        .map((entry) => entry.slice(path.length + 1));
    },
    async access(path, mode) {
      assert.equal(mode, 2);
      return entries.get(path) !== 'readonly';
    },
    async mkdir(path) {
      if (entries.has(path)) throw Error('already exists');
      entries.set(path, 'dir');
    },
  };
  const context = { fs };
  script.runInNewContext(context);
  return new context.DirectoryAccess('/sandbox/files');
}

test('lists writable sandbox directories and excludes symlinks and files', async () => {
  const access = createAccess();
  const root = await access.list('/sandbox/files');
  assert.equal(root.writable, true);
  assert.deepEqual(Array.from(root.directories), ['Documents', 'read-only']);
  assert.equal((await access.list('/sandbox/files/read-only')).writable, false);
  const nested = await access.list('/sandbox/files/Documents');
  assert.equal(nested.path, '/sandbox/files/Documents');
});

test('rejects traversal, sibling roots and symbolic links before listing or creating', async () => {
  const access = createAccess();
  for (const path of ['/sandbox/files2', '/sandbox/files/..', '/sandbox/files//Documents', '/sandbox/files/linked/sub']) {
    await assert.rejects(access.list(path));
    await assert.rejects(access.create(path, 'new'));
  }
  for (const name of ['', '.', '..', '../other', 'with/slash', 'with\\slash', ' name ']) {
    await assert.rejects(access.create('/sandbox/files', name));
  }
});

test('creates and lists one direct child without overwriting an existing directory', async () => {
  const access = createAccess();
  const created = await access.create('/sandbox/files/Documents', 'New');
  assert.equal(created.path, '/sandbox/files/Documents/New');
  assert.equal(created.writable, true);
  assert.deepEqual(Array.from((await access.list('/sandbox/files/Documents')).directories), ['New']);
  await assert.rejects(access.create('/sandbox/files/Documents', 'New'));
});
