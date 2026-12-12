import assert from 'node:assert/strict';
import test from 'node:test';
import vm from 'node:vm';
import { bundle } from './runtime.mjs';

const context = vm.createContext({ module: { exports: {} }, Tools: {} });
vm.runInContext(await bundle('../src/revert.ts'), context);
const revert = context.module.exports;

test('revertContent applies a unified hunk backwards to restore original text', () => {
  const diff = '@@ -1,3 +1,3 @@\n a\n-b\n+B\n c';
  assert.equal(revert.revertContent('a\nB\nc\n', diff), 'a\nb\nc\n');
});

test('revertContent removes inserted lines and restores deleted lines', () => {
  const inserted = '@@ -1,2 +1,3 @@\n a\n+added\n b';
  assert.equal(revert.revertContent('a\nadded\nb\n', inserted), 'a\nb\n');
  const deleted = '@@ -1,3 +1,2 @@\n a\n-removed\n b';
  assert.equal(revert.revertContent('a\nb\n', deleted), 'a\nremoved\nb\n');
});

test('revertContent locates a hunk by content when line numbers have shifted', () => {
  const diff = '@@ -9 +9 @@\n-old\n+new';
  assert.equal(revert.revertContent('x\ny\nnew\nz\n', diff), 'x\ny\nold\nz\n');
});

test('revertContent applies multiple hunks from last to first', () => {
  const diff = '@@ -1 +1 @@\n-a\n+A\n@@ -3 +3 @@\n-c\n+C';
  assert.equal(revert.revertContent('A\nb\nC\n', diff), 'a\nb\nc\n');
});

test('revertContent preserves the absent trailing newline of the current file', () => {
  const diff = '@@ -1 +1 @@\n-old\n+new';
  assert.equal(revert.revertContent('new', diff), 'old');
  assert.equal(revert.revertContent('new\n', diff), 'old\n');
});

test('revertContent rejects content that no longer matches the reviewed change', () => {
  const diff = '@@ -1 +1 @@\n-old\n+new';
  assert.throws(() => revert.revertContent('something else\n', diff), /文件内容已变化/);
});

test('isCreationDiff distinguishes new files from edits', () => {
  assert.equal(revert.isCreationDiff('@@ -0,0 +1,2 @@\n+x\n+y'), true);
  assert.equal(revert.isCreationDiff('@@ -1 +1 @@\n-a\n+b'), false);
  assert.equal(revert.isCreationDiff('@@ -1,2 +1,3 @@\n a\n+added\n b'), false);
});

test('revertFiles deletes creations, restores edits and reports failures independently', async () => {
  const store = new Map([['/w/new.ts', 'line1\nline2\n'], ['/w/edit.ts', 'a\nB\nc\n'], ['/w/changed.ts', 'unrelated\ncontent\n']]);
  const io = {
    resolve: async path => path,
    read: async path => store.get(path),
    write: async (path, content) => { store.set(path, content); },
    remove: async path => { store.delete(path); },
    exists: async path => store.has(path),
  };
  const files = [
    { path: '/w/new.ts', diffContent: '@@ -0,0 +1,2 @@\n+line1\n+line2', additions: 2, deletions: 0 },
    { path: '/w/edit.ts', diffContent: '@@ -1,3 +1,3 @@\n a\n-b\n+B\n c', additions: 1, deletions: 1 },
    { path: '/w/changed.ts', diffContent: '@@ -1 +1 @@\n-old\n+new', additions: 1, deletions: 1 },
  ];
  const outcomes = await revert.revertFiles(files, io);
  assert.deepEqual(JSON.parse(JSON.stringify(outcomes.map(({ path, action }) => ({ path, action })))), [
    { path: '/w/new.ts', action: 'deleted' },
    { path: '/w/edit.ts', action: 'restored' },
    { path: '/w/changed.ts', action: 'failed' },
  ]);
  assert.equal(store.has('/w/new.ts'), false);
  assert.equal(store.get('/w/edit.ts'), 'a\nb\nc\n');
  assert.match(outcomes[2].detail, /文件内容已变化/);
});
