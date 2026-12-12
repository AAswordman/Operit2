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
  const diff = '@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new';
  assert.equal(revert.revertContent('new', diff + '\n\\ No newline at end of file'), 'old');
  assert.equal(revert.revertContent('new\n', diff), 'old');
});

test('revertContent rejects content that no longer matches the reviewed change', () => {
  const diff = '@@ -1 +1 @@\n-old\n+new';
  assert.throws(() => revert.revertContent('something else\n', diff), /文件内容已变化/);
});

test('isCreationDiff distinguishes new files from edits', () => {
  assert.equal(revert.isCreationDiff('@@ -0,0 +1,2 @@\n+x\n+y'), true);
  assert.equal(revert.isCreationDiff('@@ -1 +1 @@\n-a\n+b'), false);
  assert.equal(revert.isCreationDiff('@@ -1,2 +1,3 @@\n a\n+added\n b'), false);
  assert.equal(revert.isCreationDiff('@@ -10,0 +11,1 @@\n+added'), false);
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
  files.forEach((file, index) => { file.undoChanges = [{ diffContent: file.diffContent, created: index === 0 }]; });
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

test('exact matching preserves CRLF and header-like source text and rejects ambiguous or incomplete diffs', () => {
  assert.equal(revert.revertContent('new\r\n', '@@ -1 +1 @@\n-old\r\n+new\r'), 'old\r\n');
  assert.equal(revert.revertContent('++new\n', '@@ -1 +1 @@\n---old\n+++new'), '--old\n');
  for (const [content, diff] of [
    ['new\nnew\n', '@@ -1 +1 @@\n-old\n+new'],
    ['new\n', '@@ -1,2 +1 @@\n-old\n+new'],
    ['unrelated\n', '@@ -1 +0,0 @@\n-deleted'],
  ]) assert.throws(() => revert.revertContent(content, diff));
});

test('file reversal distinguishes append, empty-file writes and creation and commits only complete reversals', async () => {
  for (const { current, changes, expected, action } of [
    { current: 'original\nadded\n', changes: [['@@ -1,0 +2,1 @@\n+added', false]], expected: 'original\n', action: 'restored' },
    { current: 'new\n', changes: [['@@ -0,0 +1 @@\n+new', false]], expected: '', action: 'restored' },
    { current: 'new\nlater\n', changes: [['@@ -0,0 +1 @@\n+new', true]], expected: 'new\nlater\n', action: 'failed' },
    { current: 'latest\n', changes: [['@@ -0,0 +1 @@\n+first', true], ['@@ -1 +1 @@\n-first\n+latest', false]], expected: null, action: 'deleted' },
    { current: 'latest\n', changes: [['@@ -1 +1 @@\n-original\n+missing', false], ['@@ -1 +1 @@\n-first\n+latest', false]], expected: 'latest\n', action: 'failed' },
  ]) {
    let content = current, writes = 0;
    const io = { resolve: async p => p, read: async () => content,
      write: async (_, value) => { content = value; writes++; }, remove: async () => { content = null; writes++; } };
    const [outcome] = await revert.revertFiles([{ path: 'a', undoChanges: changes.map(([diffContent, created]) => ({ diffContent, created })) }], io);
    assert.equal(outcome.action, action); assert.equal(content, expected); assert.equal(writes, action === 'failed' ? 0 : 1);
  }
});

test('host write and delete failures propagate and changed rereads prevent mutations', async () => {
  context.Tools.Files = { write: async () => ({ operation: { successful: false, details: 'write denied' } }),
    deleteFile: async () => ({ successful: false, details: 'delete denied' }) };
  const io = revert.toolsFileIo(async p => p);
  await assert.rejects(io.write('a', 'text'), /write denied/); await assert.rejects(io.remove('a'), /delete denied/);
  let reads = 0, writes = 0;
  const [outcome] = await revert.revertFiles([{ path: 'a', undoChanges: [{ diffContent: '@@ -1 +1 @@\n-old\n+new', created: false }] }], {
    resolve: async p => p, read: async () => ++reads === 1 ? 'new\n' : 'concurrent\n', write: async () => { writes++; },
  });
  assert.equal(outcome.action, 'failed'); assert.equal(writes, 0);
});
