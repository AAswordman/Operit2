import assert from 'node:assert/strict';
import test from 'node:test';
import vm from 'node:vm';
import { mkdtemp, mkdir, readdir, stat, writeFile, rename, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { bundle, screen } from './runtime.mjs';

const context = vm.createContext({ module: { exports: {} } });
vm.runInContext(await bundle('../src/git.ts'), context);
const api = context.module.exports;
const execute = promisify(execFile);

/** Runs real Git as argument vectors using the same structured contract as production. */
async function run({ path: workspace }, program, args) {
  try {
    const result = await execute(program, args, { cwd: workspace, encoding: 'utf8' });
    return { ...result, exitCode: 0, workingDirectory: workspace };
  } catch (error) {
    if (typeof error.code !== 'number') throw error;
    return { exitCode: error.code, stdout: error.stdout, stderr: error.stderr, workingDirectory: workspace };
  }
}

test('porcelain rename keeps the destination and consumes the original filename', () => {
  const rows = api.parseStatus('R  new\tname.ts\0old name.ts\0?? untracked.txt\0UU conflict.txt\0');
  assert.equal(rows[0].path, 'new\tname.ts');
  assert.equal(rows[0].originalPath, 'old name.ts');
  assert.equal(rows[1].untracked, true);
  assert.equal(rows[2].untracked, false);
  assert.equal(rows[2].status, 'U');
});

test('machine numstat retains tabs and rename destinations without trimming filenames', () => {
  const stats = api.parseNumstat('2\t1\t space\tname \0-\t-\timage.bin\0' + '3\t0\t\0old.ts\0new.ts\0');
  assert.equal(stats.get(' space\tname ').additions, 2);
  assert.equal(stats.get('image.bin').deletions, 0);
  assert.equal(stats.get('new.ts').additions, 3);
});

test('qualified workspaces execute and resolve native roots on their owning device', async () => {
  const calls = [];
  context.Tools = {
    SoftwareSettings: { exec: async () => { throw new Error('Unexpected local execution'); } },
    device(node) {
      assert.equal(node, 'core-linux');
      return { SoftwareSettings: { exec: async args => {
        calls.push(Array.from(args));
        if (args[2] === 'resolve-path') return JSON.stringify({ vfsPath: '/virtual/linux/home/repo/new.ts' });
        return JSON.stringify({ exitCode: 0, stdout: '', stderr: '', workingDirectory: '/virtual/linux/home/repo' });
      } } };
    },
  };
  for (const workspace of ['core-linux://virtual/linux/home/repo', 'core-linux:/virtual/linux/home/repo']) {
    await api.runCommand({ workspaceId: 'w-1', name: 'repo', path: workspace }, 'git', ['status', '--porcelain=v1', '-z']);
    assert.deepEqual(calls.at(-1), ['--json', 'workspace', 'exec', 'w-1', '--folder', 'repo', 'git', 'status', '--porcelain=v1', '-z']);
  }
  const resolved = await api.resolvePath('/home/repo/new.ts', true, 'core-linux://virtual/linux/home/repo');
  assert.equal(resolved.vfsPath, 'core-linux://virtual/linux/home/repo/new.ts');
  assert.deepEqual(calls.at(-1), ['--json', 'workspace', 'resolve-path', '--native', '/home/repo/new.ts']);
  await api.openPath(resolved.vfsPath, 'program', ['code', '-g']);
  assert.deepEqual(calls.at(-1), ['--json', 'workspace', 'open-path', '/virtual/linux/home/repo/new.ts', 'program', 'code', '-g']);
  await api.resolveResource('core-linux://virtual/linux/home/repo', 'src/a.ts');
  assert.deepEqual(calls.at(-1), ['--json', 'workspace', 'resolve-path', '--from', '/virtual/linux/home/repo', 'src/a.ts']);
  await api.resolveResource('core-other://virtual/windows/d/repo', resolved.vfsPath);
  assert.deepEqual(calls.at(-1), ['--json', 'workspace', 'resolve-path', '--from', '', '/virtual/linux/home/repo/new.ts']);
});

test('native Windows drive paths and colons inside VFS filenames remain local', async () => {
  const calls = [];
  context.Tools = {
    device() { throw new Error('Unexpected device dispatch'); },
    SoftwareSettings: { exec: async args => {
      calls.push(Array.from(args));
      return JSON.stringify({ vfsPath: '/virtual/windows/d/repo/a.ts' });
    } },
  };
  await api.resolvePath('D:\\repo\\a.ts', true);
  assert.deepEqual(calls.at(-1), ['--json', 'workspace', 'resolve-path', '--native', 'D:\\repo\\a.ts']);
  await api.resolvePath('/virtual/linux/home/repo/name:part.ts');
  assert.equal(calls.at(-1).at(-1), '/virtual/linux/home/repo/name:part.ts');
});

test('an unavailable workspace owner propagates its error without local execution', async () => {
  let localCalls = 0;
  context.Tools = {
    SoftwareSettings: { exec: async () => { localCalls++; } },
    device: () => ({ SoftwareSettings: { exec: async () => { throw new Error('Device is currently unreachable'); } } }),
  };
  await assert.rejects(api.runCommand({ workspaceId: 'w-1', name: 'repo', path: 'core-linux://virtual/linux/home/repo' }, 'git', ['status']), /currently unreachable/);
  assert.equal(localCalls, 0);
});

test('real repository preserves branch comparison when lazily selecting a diff', async () => {
  const root = await mkdtemp(path.join(tmpdir(), 'operit-review-'));
  try {
    const mount = { workspaceId: 'w-1', name: 'repo', path: root };
    /** Executes setup commands and fails immediately on any unexpected exit code. */
    async function command(...args) {
      const result = await run(mount, 'git', args);
      assert.equal(result.exitCode, 0, result.stderr);
    }
    await command('init', '-b', 'main');
    await command('config', 'user.email', 'test@example.invalid');
    await command('config', 'user.name', 'Review test');
    await writeFile(path.join(root, 'a file.ts'), 'one\ntwo\n');
    await command('add', '.');
    const unborn = await api.loadChanges(mount, 'git', null, run);
    assert.equal(unborn[0].unborn, true);
    const initial = await api.loadFileDiff(unborn[0], async () => 'one\ntwo\n', run);
    assert.equal(initial.additions, 2);
    assert.deepEqual(Array.from(await api.loadChanges(mount, 'branch', null, run)), []);
    await command('commit', '-m', 'base');
    await command('switch', '-c', 'feature');
    await writeFile(path.join(root, 'a file.ts'), 'one\nbranch\n');
    await command('add', '.'); await command('commit', '-m', 'branch change');
    await writeFile(path.join(root, 'a file.ts'), 'one\nworktree\n');
    await writeFile(path.join(root, 'new.txt'), 'untracked\n');
    const branch = await api.loadChanges(mount, 'branch', 'main', run);
    const automatic = await api.loadChanges(mount, 'branch', null, run);
    assert.equal(automatic[0].base, 'refs/heads/main');
    assert.equal(branch.length, 1);
    const selected = await api.loadFileDiff(branch[0], () => { throw new Error('Unexpected untracked read'); }, run);
    assert.match(selected.diffContent, /\+branch/);
    assert.doesNotMatch(selected.diffContent, /worktree/);
    const working = await api.loadChanges(mount, 'git', 'main', run);
    assert.equal(working.length, 2);
    const tracked = working.find(file => file.path === 'a file.ts');
    const worktree = await api.loadFileDiff(tracked, () => { throw new Error('Unexpected untracked read'); }, run);
    assert.match(worktree.diffContent, /\+worktree/);
    const untracked = await api.loadFileDiff(working.find(file => file.untracked), async () => 'untracked\n', run);
    assert.equal(untracked.additions, 1);
    assert.match(untracked.diffContent, /@@ -0,0 \+1,1 @@/);
    await command('restore', 'a file.ts');
    await rename(path.join(root, 'a file.ts'), path.join(root, 'renamed.ts'));
    await command('add', '-A');
    const renamed = (await api.loadChanges(mount, 'git', 'main', run)).find(file => file.status === 'R');
    assert.equal(renamed.path, 'renamed.ts');
    assert.equal(renamed.originalPath, 'a file.ts');
  } finally {
    assert.equal(path.dirname(path.resolve(root)), path.resolve(tmpdir()));
    assert.ok(path.basename(root).startsWith('operit-review-'));
    await rm(root, { recursive: true, force: true });
  }
});

test('command failure remains a visible error and does not try another executable or ref', async () => {
  let calls = 0;
  await assert.rejects(api.loadChanges({ workspaceId: 'w-1', name: 'repo', path: '/workspace' }, 'git', 'main', async () => {
    calls++;
    return { exitCode: 128, stdout: '', stderr: 'not a git repository' };
  }), /not a git repository/);
  assert.equal(calls, 1);
});

/** Runs actual nested Git repositories through the workspace command host contract. */
async function nestedWorkspace(t) {
  const root = await mkdtemp(path.join(tmpdir(), 'operit-review-nested-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const workspace = { workspaceId: 'w-nested', name: 'mono', path: root };
  const runGit = async (cwd, ...args) => {
    const result = await run({ path: cwd }, 'git', args);
    assert.equal(result.exitCode, 0, result.stderr);
  };
  const healthy = path.join(root, 'healthy');
  await mkdir(healthy);
  await runGit(healthy, 'init', '-b', 'main');
  await runGit(healthy, 'config', 'user.name', 'Review test');
  await runGit(healthy, 'config', 'user.email', 'test@example.invalid');
  await writeFile(path.join(healthy, 'changed.txt'), 'main\n');
  await runGit(healthy, 'add', '.');
  await runGit(healthy, 'commit', '-m', 'base');
  await runGit(healthy, 'switch', '-c', 'feature');
  await writeFile(path.join(healthy, 'changed.txt'), 'branch\n');
  await runGit(healthy, 'commit', '-am', 'branch');
  await writeFile(path.join(healthy, 'changed.txt'), 'working copy\n');
  context.Tools = {
    Files: {
      list: async folder => ({ entries: (await readdir(folder, { withFileTypes: true }))
        .map(entry => ({ name: entry.name, isDirectory: entry.isDirectory() })) }),
      exists: async marker => {
        try { await stat(marker); return { exists: true }; }
        catch (error) { if (error.code === 'ENOENT') return { exists: false }; throw error; }
      },
    },
    SoftwareSettings: { exec: async args => {
      assert.deepEqual(Array.from(args.slice(0, 7)), ['--json', 'workspace', 'exec', workspace.workspaceId, '--folder', workspace.name, 'git']);
      return JSON.stringify(await run({ path: root }, 'git', args.slice(7)));
    } },
  };
  return { root, workspace, healthy, runGit };
}

test('a new sibling without a branch comparison base cannot hide another real repository', async t => {
  const { root, workspace, healthy, runGit } = await nestedWorkspace(t);
  const fresh = path.join(root, 'fresh');
  await mkdir(fresh);
  await runGit(fresh, 'init', '-b', 'initial');
  await runGit(fresh, 'config', 'user.name', 'Review test');
  await runGit(fresh, 'config', 'user.email', 'test@example.invalid');
  await writeFile(path.join(fresh, 'fresh.txt'), 'initial\n');
  await runGit(fresh, 'add', '.');
  await runGit(fresh, 'commit', '-m', 'initial');
  const result = await api.loadWorkspaceChanges(workspace.workspaceId, [workspace], 'branch', null);
  assert.equal(result.files.length, 1);
  assert.equal(result.files[0].root, healthy);
  assert.equal(result.files[0].path, 'changed.txt');
  assert.equal(result.files[0].base, 'refs/heads/main');
  assert.equal(result.errors.length, 1);
  assert.match(result.errors[0], /^mono\/fresh: .*no branch comparison base/);
  const diff = await api.loadFileDiff(result.files[0], () => { throw new Error('Unexpected untracked file'); });
  assert.match(diff.diffContent, /\+branch/);
  assert.doesNotMatch(diff.diffContent, /working copy/);
});

test('an invalid nested Git marker and an inaccessible marker preserve a healthy sibling and each diagnostic', async t => {
  const { root, workspace, healthy } = await nestedWorkspace(t);
  const broken = path.join(root, 'broken'), inaccessible = path.join(root, 'inaccessible');
  await mkdir(broken);
  await mkdir(inaccessible);
  await writeFile(path.join(broken, '.git'), 'gitdir: missing\n');
  const exists = context.Tools.Files.exists;
  context.Tools.Files.exists = async marker => {
    if (marker === path.join(inaccessible, '.git')) throw new Error('cannot inspect marker');
    return exists(marker);
  };
  const result = await api.loadWorkspaceChanges(workspace.workspaceId, [workspace], 'git', null);
  assert.equal(result.files.length, 1);
  assert.equal(result.files[0].root, healthy);
  assert.equal(result.files[0].path, 'changed.txt');
  assert.equal(result.errors.length, 2);
  assert.ok(result.errors.some(error => /^mono\/broken: .*git rev-parse/.test(error)));
  assert.ok(result.errors.some(error => /^mono\/inaccessible: .*cannot inspect marker/.test(error)));
  const diff = await api.loadFileDiff(result.files[0], () => { throw new Error('Unexpected untracked file'); });
  assert.match(diff.diffContent, /\+working copy/);
});

test('real nested Git status and diff remain visible through the Compose review after a sibling fails', { timeout: 5000 }, async t => {
  const { root, workspace } = await nestedWorkspace(t);
  const broken = path.join(root, 'broken');
  await mkdir(broken);
  await writeFile(path.join(broken, '.git'), 'gitdir: missing\n');
  const page = await screen('../src/ui/workspace.ui.ts', {
    workspaceId: workspace.workspaceId, workspacePath: root, workspaceFolders: [workspace], input: { files: [] },
  }, { tools: context.Tools });
  // Actual Git processes complete asynchronously, unlike the controlled-output UI fixture.
  for (let attempt = 0; attempt < 40; attempt++) {
    await page.settle();
    if (page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'working copy')) break;
    await new Promise(resolve => setTimeout(resolve, 25));
  }
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'working copy'));
  assert.ok(page.nodes().some(node => node.type === 'Text' && node.props.text?.includes('mono/broken:') && node.props.text?.includes('git rev-parse')));
  assert.deepEqual(page.errors, []);
});
