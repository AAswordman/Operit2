import assert from 'node:assert/strict';
import test from 'node:test';
import { message, screen } from './runtime.mjs';

const binding = {
  workspaceId: 'w-1', workspacePath: '/workspace',
  workspaceFolders: [{ name: 'project-a', path: '/workspace/a' }, { name: 'project-b', path: '/workspace/b' }],
};
const review = { path: 'src/a.ts', diffContent: '@@ -3 +3 @@\n-old\n+new', additions: 1, deletions: 1 };

/** Invokes any callback through its real compiled action address. */
async function dispatch(page, node, property, payload) {
  assert.ok(node?.props[property]?.__actionId, `Missing ${property} on ${node?.type}`);
  await page.context.__operit_dispatch_compose_dsl_action({ actionId: node.props[property].__actionId, payload });
  await page.settle();
}

/** Reads the clickable native child of an exact tooltip. */
function control(page, message) {
  return page.nodes().find(node => node.type === 'Tooltip' && node.props.message === message)?.children[0];
}

/** Reads a splitter's serialized gesture callbacks without depending on modifier placement. */
function splitter(page, key) {
  const node = page.nodes().find(node => node.props.key === key);
  assert.equal(node?.props.width, 12, 'Resize handles retain a forgiving hit target');
  return node.props.modifier.__modifierOps.find(part => part.name === 'dragGestures').args[0];
}

/** Sends pointer deltas through the plugin's actual compiled callback. */
async function drag(page, key, deltaX, start = true) {
  if (start) {
    await page.context.__operit_dispatch_compose_dsl_action({ actionId: splitter(page, key).onDragStart.__actionId, payload: { x: 6, y: 100 } });
  }
  await page.context.__operit_dispatch_compose_dsl_action({ actionId: splitter(page, key).onDrag.__actionId, payload: { deltaX, deltaY: 0, x: 6 + deltaX, y: 100 } });
  await page.settle();
}

/** Models two mounted Git repositories and the generic host capabilities, without a native review model. */
function host({ deferredDiff, read } = {}) {
  const calls = [], clipboard = [];
  return { calls, clipboard, tools: {
    Files: {
      list: async path => ({ entries: path === '/workspace' ? [{ name: 'a', isDirectory: true }, { name: 'b', isDirectory: true }] : [{ name: '.git', isDirectory: true }] }),
      read: read ?? (async () => ({ content: 'first\nsecond\nnew\nlast\n' })),
    },
    System: { setClipboardText: async value => { clipboard.push(value); } },
    SoftwareSettings: { exec: async args => {
      calls.push(Array.from(args));
      const command = args[2];
      if (command === 'resolve-path') {
        const value = args[3] === '--from' ? `${args[4]}/${args[5]}` : args.at(-1);
        return JSON.stringify({ vfsPath: value, nativePath: value });
      }
      if (command === 'open-path') return JSON.stringify({ opened: true });
      assert.equal(command, 'exec');
      assert.equal(args[3], binding.workspaceId);
      assert.equal(args[4], '--folder');
      assert.equal(args[6], 'git');
      assert.equal(args[7], '--no-optional-locks');
      const workspace = binding.workspaceFolders.find(folder => folder.name === args[5]).path, git = args.slice(8);
      let stdout = '';
      if (git[0] === 'rev-parse') stdout = git.includes('--show-toplevel') ? workspace + '\n' : 'head\n';
      else if (git[0] === 'for-each-ref') stdout = 'refs/heads/main\0 \0\nrefs/heads/feature\0*\0\n';
      else if (git.includes('status')) stdout = ' M same.ts\0';
      else if (git.includes('--name-status')) stdout = 'M\0same.ts\0';
      else if (git.includes('--numstat')) stdout = '1\t1\tsame.ts\0';
      else if (git.includes('--unified=3')) {
        if (deferredDiff) return deferredDiff(workspace, args);
        stdout = `@@ -1 +1 @@\n-old\n+${workspace.endsWith('/a') ? 'repo-a' : 'repo-b'}`;
      } else throw new Error(`Unexpected Git invocation: ${git}`);
      return JSON.stringify({ exitCode: 0, stdout, stderr: '', workingDirectory: workspace });
    } },
  } };
}

test('workspace mounts the original review controls with plugin-owned diff and source menus', async () => {
  const page = await screen('../src/ui/workspace.ui.ts', { locale: 'zh', input: { files: [
    { path: 'src/a.ts', diffContent: '@@ -1 +1 @@\n-old\n+new', additions: 1, deletions: 1 },
  ] } });
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'new'));
  assert.ok(page.nodes().some(node => node.type === 'MenuAnchor'));
  assert.ok(page.nodes().some(node => node.type === 'Tooltip' && node.props.message === '分栏视图 (Split)'));
});

test('equal filenames from different mounts retain distinct selections and branch bases', async () => {
  const native = host();
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: { files: [] } }, { tools: native.tools });
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'repo-a'));
  const second = page.nodes().find(node => node.type === 'InkWell' && node.props.key === JSON.stringify(['/workspace/b', 'same.ts']));
  await page.click(second); await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'repo-b'));
  assert.ok(!page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'repo-a'));
  const sourceMenu = page.nodes().find(node => node.type === 'MenuAnchor' && node.props.tooltip === '切换变更对比源');
  await dispatch(page, sourceMenu, 'onSelect', 1);
  const diffs = native.calls.filter(args => args.includes('--unified=3'));
  assert.ok(diffs.at(-1).includes('refs/heads/main...HEAD'));
});

test('a node-qualified Linux workspace loads Git, untracked content and external opens on its owner', async () => {
  const workspace = 'core-linux://virtual/linux/home/harmoon/projects/Operit2', calls = [], reads = [];
  const native = host();
  const tools = {
    Files: {
      list: async path => {
        assert.equal(path, workspace);
        return { entries: [{ name: '.git', isDirectory: true }] };
      },
      read: async path => {
        reads.push(path);
        assert.equal(path, `${workspace}/new.ts`);
        return { content: 'owner-content\n' };
      },
    },
    SoftwareSettings: { exec: async () => { throw new Error('Unexpected local execution'); } },
    device(node) {
      assert.equal(node, 'core-linux');
      return { SoftwareSettings: { exec: async args => {
        calls.push(Array.from(args));
        if (args[2] === 'resolve-path') {
          assert.equal(args.at(-1), args.includes('--native')
            ? '/home/harmoon/projects/Operit2/new.ts' : '/virtual/linux/home/harmoon/projects/Operit2/new.ts');
          return JSON.stringify({ vfsPath: '/virtual/linux/home/harmoon/projects/Operit2/new.ts' });
        }
        if (args[2] === 'open-path') return JSON.stringify({ opened: true });
        assert.deepEqual(Array.from(args.slice(2, 7)), ['exec', 'w-1', '--folder', 'linux', 'git']);
        if (args.includes('--show-toplevel')) return JSON.stringify({ exitCode: 0, stdout: '/home/harmoon/projects/Operit2\n', stderr: '' });
        if (args.includes('status')) return JSON.stringify({ exitCode: 0, stdout: '?? new.ts\0', stderr: '' });
        assert.ok(args.includes('--verify') || args.includes('--numstat'));
        return JSON.stringify({ exitCode: 0, stdout: '', stderr: '' });
      } } };
    },
  };
  const page = await screen('../src/ui/workspace.ui.ts', { workspaceId: 'w-1', workspaceFolders: [{ name: 'linux', path: workspace }], workspacePath: workspace, input: { files: [] } }, { tools });
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'owner-content'));
  assert.equal(reads.length, 1);
  assert.ok(!page.nodes().some(node => node.props.text === '无法加载文件变更'));
  await dispatch(page, page.nodes().find(node => node.type === 'MenuAnchor' && node.props.tooltip === '选择打开方式'), 'onSelect', 2);
  assert.deepEqual(calls.at(-1), ['--json', 'workspace', 'open-path', '/virtual/linux/home/harmoon/projects/Operit2/new.ts', 'program', 'code', '-g']);
  assert.deepEqual(page.errors, []);
});

test('a shared primary directory and an offline mount do not hide changes on another owner', async () => {
  const native = host();
  const primary = '/operitapp/workspaces/Operit2';
  const repo = 'core-pc://virtual/local/folders/repo';
  const folders = [{ name: 'shared', path: primary }, { name: 'old', path: 'core-old://virtual/local/data' },
    { name: 'project-b', path: repo }];
  const tools = {
    Files: { list: async path => {
      if (path === primary) return { entries: [{ name: '.operit', isDirectory: true }] };
      if (path === folders[1].path) throw new Error('unreachable');
      assert.equal(path, repo);
      return { entries: [{ name: '.git', isDirectory: true }] };
    } },
    device(node) { assert.equal(node, 'core-pc'); return native.tools; },
  };
  const page = await screen('../src/ui/workspace.ui.ts', { workspacePath: primary, input: { files: [] } }, { tools });
  await page.settle();
  assert.equal(native.calls.length, 0);
  await page.update({ workspaceId: binding.workspaceId, workspaceFolders: folders });
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'repo-b'));
  assert.ok(page.nodes().some(node => node.props.text === 'old: Error: unreachable'));
  assert.ok(native.calls.every(args => args[3] === 'w-1' && args[5] === 'project-b'));
});

test('a catalog failure is shown as a load failure instead of an empty Git catalog', async () => {
  const native = host();
  native.tools.SoftwareSettings.exec = async () => { throw new Error('Device is currently unreachable'); };
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: { files: [] } }, { tools: native.tools });
  await page.settle();
  assert.ok(page.nodes().some(node => node.props.text === '无法加载文件变更'));
  assert.ok(page.nodes().some(node => node.type === 'Text' && node.props.text.includes('Device is currently unreachable')));
  assert.ok(!page.nodes().some(node => node.props.text === '尚无文件变更'));
});

test('late selected-file replies cannot replace a newer selection', async () => {
  let release;
  const native = host({ deferredDiff: async workspace => {
    if (workspace.endsWith('/a')) await new Promise(resolve => { release = resolve; });
    return JSON.stringify({ exitCode: 0, stdout: `@@ -1 +1 @@\n-old\n+${workspace}`, stderr: '' });
  } });
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: { files: [] } }, { tools: native.tools });
  await page.settle();
  await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === JSON.stringify(['/workspace/b', 'same.ts'])));
  await page.settle();
  release(); await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === '/workspace/b'));
  assert.ok(!page.nodes().some(node => node.type === 'CodeText' && node.props.text === '/workspace/a'));
});

test('a selected-file failure remains visible but cannot poison another file', async () => {
  const native = host({ deferredDiff: async workspace => JSON.stringify({ exitCode: workspace.endsWith('/a') ? 128 : 0,
    stdout: workspace.endsWith('/a') ? '' : '@@ -1 +1 @@\n-old\n+healthy-file', stderr: 'read failed' }) });
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: { files: [] } }, { tools: native.tools });
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'Text' && node.props.text.includes('read failed')));
  await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === JSON.stringify(['/workspace/b', 'same.ts'])));
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'healthy-file'));
  assert.ok(!page.nodes().some(node => node.type === 'Text' && node.props.text.includes('read failed')));
});

test('full-file display reads lazily, compact gaps are inert and toggling off discards full text', async () => {
  let reads = 0;
  const native = host({ read: async () => { reads++; return { content: 'first\nsecond\nnew\nlast' }; } });
  const page = await screen('../src/ui/workspace.ui.ts', { workspacePath: '/workspace', input: { files: [review] } }, { tools: native.tools });
  await page.settle();
  assert.equal(reads, 0);
  assert.ok(page.nodes().some(node => node.type === 'Icon' && node.props.name === 'unfold_less'));
  await page.click(control(page, '完整展示整个文件 (展开未更改区域)')); await page.settle();
  assert.equal(reads, 1);
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'first'));
  await page.click(control(page, '仅显示改动附近的行 (收起未更改区域)')); await page.settle();
  assert.ok(!page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'first'));
});

test('late chat history leaves the open Git view intact', async () => {
  const native = host();
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: {}, messages: [] }, { tools: native.tools });
  await page.settle();
  await page.update({ input: {}, messages: [message()] }); await page.settle();
  assert.ok(page.nodes().some(node => node.props.key === 'diff-viewport:git:same.ts'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'repo-a'));
});

test('chat updates preserve the Git source and file chosen in the workspace', async () => {
  const native = host();
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: {}, messages: [message()] }, { tools: native.tools });
  await page.settle();
  assert.ok(page.nodes().some(node => node.props.key === 'diff-viewport:lastTurn:src/a.ts'));
  const sourceMenu = page.nodes().find(node => node.type === 'MenuAnchor' && node.props.tooltip === '切换变更对比源');
  await dispatch(page, sourceMenu, 'onSelect', 0);
  await page.click(page.nodes().find(node => node.props.key === JSON.stringify(['/workspace/b', 'same.ts'])));
  await page.settle();
  await page.update({ input: {}, messages: [message(), { ...message(), timestamp: 124 }] }); await page.settle();
  assert.ok(page.nodes().some(node => node.props.key === 'diff-viewport:git:same.ts'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'repo-b'));
});

test('new review input switches the source without resetting layout choices', async () => {
  const native = host();
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: { files: [] } }, { tools: native.tools });
  await page.settle();
  await page.click(control(page, '分栏视图 (Split)')); await page.settle();
  await page.update({ input: { files: [review] } }); await page.settle();
  assert.ok(page.nodes().some(node => node.props.text === '上一轮变更'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'new'));
  assert.ok(!page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'repo-a'));
  assert.equal(page.nodes().find(node => node.type === 'LazyColumn' && node.props.viewport)?.props.viewport.variableExtent, true);
});

test('ten thousand diff lines materialize only a bounded variable-height JS window', async () => {
  const file = { ...review, diffContent: '@@ -0,0 +1,10000 @@\n' + Array.from({ length: 10000 }, (_, index) => `+line-${index}`).join('\n') };
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files: [file] } });
  await page.settle();
  assert.ok(page.nodes().filter(node => node.type === 'CodeText' && node.props.filePath !== '').length < 50);
  const list = page.nodes().find(node => node.type === 'LazyColumn' && node.props.viewport);
  const viewport = list.props.viewport;
  assert.equal(viewport.variableExtent, true);
  await page.context.__operit_dispatch_compose_dsl_action({ actionId: viewport.onRangeChanged.__actionId, payload: { firstIndex: 5000, lastIndex: 5040 } });
  assert.equal(page.nodes().filter(node => node.type === 'CodeText' && node.props.filePath !== '').length, 40);
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'line-4999'));
});

test('all external opener choices dispatch generic host intents and copy actual native paths', async () => {
  const native = host();
  const page = await screen('../src/ui/workspace.ui.ts', { workspacePath: '/workspace', input: { files: [review] } }, { tools: native.tools });
  await page.settle();
  for (const index of [1, 2, 3, 5]) {
    await dispatch(page, page.nodes().find(node => node.type === 'MenuAnchor' && node.props.tooltip === '选择打开方式'), 'onSelect', index);
  }
  const opened = native.calls.filter(args => args[2] === 'open-path');
  assert.deepEqual(opened.map(args => args.slice(4)), [['reveal'], ['program', 'code', '-g'], ['terminal']]);
  assert.deepEqual(native.clipboard, ['/workspace/src/a.ts']);
  assert.deepEqual(page.errors, []);
  assert.match(page.toasts[0], /已复制路径/);
});

test('absolute message resources remain usable without a bound workspace', async () => {
  const native = host();
  native.tools.SoftwareSettings.exec = async args => {
    native.calls.push(Array.from(args));
    assert.equal(args[2], 'resolve-path');
    if (args[3] === '--from') {
      assert.equal(args[4], '');
      assert.equal(args[5], 'D:\\repo\\a.ts');
    }
    return JSON.stringify({ vfsPath: '/virtual/windows/d/repo/a.ts', nativePath: 'D:\\repo\\a.ts' });
  };
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files: [{ ...review, path: 'D:\\repo\\a.ts' }] } }, { tools: native.tools });
  await page.settle();
  await dispatch(page, page.nodes().find(node => node.type === 'MenuAnchor' && node.props.tooltip === '选择打开方式'), 'onSelect', 5);
  assert.deepEqual(native.clipboard, ['D:\\repo\\a.ts']);
  assert.deepEqual(page.errors, []);
});

test('filter, file navigation, sidebar restoration and width drag retain plugin state', async () => {
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files: [review, { ...review, path: 'src/b.ts', diffContent: '@@ -1 +1 @@\n-old\n+second-file' }] } });
  await page.settle();
  await page.click(page.nodes().find(node => node.type === 'IconButton' && node.props.tooltip === '下一个改动 (N)'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'second-file'));
  await page.click(page.nodes().find(node => node.type === 'IconButton' && node.props.tooltip === '上一个改动 (P)'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'new'));
  await dispatch(page, page.nodes().find(node => node.type === 'TextField'), 'onValueChange', 'b.ts');
  assert.ok(!page.nodes().some(node => node.type === 'InkWell' && node.props.key === 'src/a.ts'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'second-file'));
  await drag(page, 'sidebar-splitter', 70);
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 290));
  assert.ok(!page.nodes().some(node => node.props.message === '关闭文件区'));
  const collapse = page.nodes().filter(node => node.type === 'IconButton' && node.props.tooltip === '收起文件区');
  assert.equal(collapse.length, 1, 'Only the preview toolbar owns the sidebar toggle');
  await page.click(collapse[0]);
  assert.ok(!page.nodes().some(node => node.type === 'TextField'));
  await page.click(page.nodes().find(node => node.type === 'IconButton' && node.props.tooltip === '展开文件区'));
  assert.equal(page.nodes().find(node => node.type === 'TextField').props.value, 'b.ts');
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 290));
  assert.deepEqual(page.errors, []);
});

test('changed files form shared collapsible directories and filtering reveals matching descendants', async () => {
  const files = ['src/features/chat/a.ts', 'src/features/chat/b.ts', 'src/model/a.ts', 'readme.md'].map(path => ({ ...review, path }));
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files } });
  assert.equal(page.nodes().filter(node => node.type === 'Text' && node.props.text === 'src').length, 1);
  assert.equal(page.nodes().filter(node => node.type === 'Text' && node.props.text === 'a.ts').length, 2);
  assert.ok(!page.nodes().some(node => node.type === 'Text' && node.props.text === 'src/features/chat'));
  assert.ok(page.nodes().some(node => node.props.text === 'features/chat'));
  const folderKey = 'change-dir:' + JSON.stringify(['', 'src/features']);
  await page.click(page.nodes().find(node => node.props.key === folderKey)); await page.settle();
  assert.ok(!page.nodes().some(node => node.props.key === files[0].path));
  assert.ok(page.nodes().some(node => node.props.key === files[2].path));
  await dispatch(page, page.nodes().find(node => node.type === 'TextField'), 'onValueChange', 'features/chat/b.ts');
  assert.ok(page.nodes().some(node => node.props.key === files[1].path));
  assert.ok(!page.nodes().some(node => node.props.key === files[0].path));
  await dispatch(page, page.nodes().find(node => node.type === 'TextField'), 'onValueChange', '');
  assert.ok(!page.nodes().some(node => node.props.key === files[0].path), 'Filtering preserves the previous collapse state');
  await page.click(page.nodes().find(node => node.type === 'IconButton' && node.props.tooltip === '下一个改动 (N)')); await page.settle();
  assert.ok(page.nodes().some(node => node.props.key === files[1].path), 'Next-file navigation reveals the selected ancestor chain');
  assert.deepEqual(page.errors, []);
});

test('sidebar can shrink, clamps to the viewport and starts the next drag at its rendered width', async () => {
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files: [review] } });
  await page.update({ size: { width: 900, height: 600 } }); await page.settle();
  await drag(page, 'sidebar-splitter', -1000);
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 120));
  await drag(page, 'sidebar-splitter', 1000);
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 500));
  await page.update({ size: { width: 640, height: 600 } }); await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 339));
  await drag(page, 'sidebar-splitter', -20);
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 319));
  await drag(page, 'sidebar-splitter', -20, false);
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 299));
  assert.deepEqual(page.errors, []);
});

test('sidebar header constraints stay valid through zero-width layout and recovery', async () => {
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files: [review] } });
  for (const width of [0, 160, 161, 170, 176, 177, 400, 800]) {
    await page.update({ size: { width, height: 600 } }); await page.settle();
    const constraints = page.nodes().flatMap(node => node.props.modifier?.__modifierOps ?? [])
      .filter(op => op.name === 'widthIn');
    if (width < 600) {
      assert.equal(constraints.length, 0);
      continue;
    }
    assert.equal(constraints.length, 1);
    const sidebarWidth = 220;
    assert.equal(constraints[0].args[0], Math.max(0, sidebarWidth - 16), `Header at viewport width ${width}`);
  }
  await drag(page, 'sidebar-splitter', -20);
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 200));
  assert.deepEqual(page.errors, []);
});

test('narrow review overlays the file pane and keeps selection when docked again', async () => {
  const files = [review, { ...review, path: 'src/b.ts' }];
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files } });
  await page.update({ size: { width: 400, height: 600 } }); await page.settle();
  const byKey = key => page.nodes().find(node => node.props.key === key);
  const open = () => page.click(page.nodes().find(node => node.props.tooltip === '展开文件区'));
  assert.equal(byKey('sidebar-splitter'), undefined);
  assert.equal(byKey('src/b.ts'), undefined);
  assert.ok(page.nodes().some(node => node.type === 'CodeEditor' && node.props.wrapToViewport));
  await open();
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 340));
  await page.click(byKey('drawer-scrim'));
  assert.equal(byKey('src/b.ts'), undefined);
  await open();
  await page.click(byKey('src/b.ts')); await page.settle();
  assert.equal(byKey('drawer-scrim'), undefined);
  assert.ok(byKey('diff-viewport:lastTurn:src/b.ts'));
  await page.update({ size: { width: 800, height: 600 } }); await page.settle();
  assert.ok(byKey('sidebar-splitter'));
  assert.ok(byKey('diff-viewport:lastTurn:src/b.ts'));
  assert.deepEqual(page.errors, []);
});

test('rapid sidebar pointer updates accumulate before the next host render', async () => {
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files: [review] } });
  const gesture = splitter(page, 'sidebar-splitter');
  await page.context.__operit_dispatch_compose_dsl_action({ actionId: gesture.onDragStart.__actionId, payload: { x: 6, y: 100 } });
  await Promise.all([30, 40, 30].map(deltaX => page.context.__operit_dispatch_compose_dsl_action({
    actionId: gesture.onDrag.__actionId, payload: { deltaX, deltaY: 0, x: 6, y: 100 },
  })));
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'Column' && node.props.width === 320));
  assert.deepEqual(page.errors, []);
});

test('split comparison uses proportional columns and the measured editor width for dragging', async () => {
  const page = await screen('../src/ui/workspace.ui.ts', { input: { files: [review] }, split: true, wrap: true });
  function fractions() {
    return page.nodes().find(node => node.type === 'CodeEditor').props.contentColumns.map(column => column.fraction);
  }
  assert.deepEqual(fractions(), [0.5, 0.5]);
  const body = page.nodes().find(node => node.props.key === 'diff-body');
  const sizeAction = body.props.modifier.__modifierOps.find(op => op.name === 'onSizeChanged').args[0];
  await page.context.__operit_dispatch_compose_dsl_action({ actionId: sizeAction.__actionId, payload: { width: 401, height: 600 } });
  await drag(page, 'diff-splitter', 80);
  assert.deepEqual(fractions(), [0.7, 0.30000000000000004]);
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'old'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'new'));
  await page.update({ size: { width: 1100, height: 600 } }); await page.settle();
  assert.deepEqual(fractions(), [0.7, 0.30000000000000004]);
  await drag(page, 'diff-splitter', -10000);
  assert.deepEqual(fractions(), [0.15, 0.85]);
  assert.deepEqual(page.errors, []);
});

test('tree directories are cached and ordinary previews stay plugin-owned', async () => {
  const native = host(), listings = [];
  native.tools.Files.list = async path => {
    listings.push(path);
    return { entries: path === '/workspace' ? [{ name: 'src', isDirectory: true }, { name: '.hidden', isDirectory: false }] : [{ name: 'a.ts', isDirectory: false }] };
  };
  const page = await screen('../src/ui/workspace.ui.ts', { workspacePath: '/workspace', input: { files: [review] } }, { tools: native.tools });
  await page.settle();
  await page.click(control(page, '切换至项目工作树')); await page.settle();
  assert.ok(!page.nodes().some(node => node.props.text === '.hidden'));
  for (let index = 0; index < 3; index++) {
    await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === '/workspace/src')); await page.settle();
  }
  assert.equal(listings.filter(path => path === '/workspace/src').length, 1);
  await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === '/workspace/src/a.ts')); await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeEditor' && node.props.filePath === '/workspace/src/a.ts' && node.props.text === 'first\nsecond\nnew\nlast\n'));
  assert.deepEqual(page.errors, []);
});

test('tree previews use selectable syntax text with the selected file grammar', async () => {
  const html = '<!-- header\ncomment -->\n<html lang="zh-CN">\n</html>\n';
  const script = '// note\nconst answer = 42;\n';
  const native = host({ read: async path => ({ content: path.endsWith('.html') ? html : script }) });
  native.tools.Files.list = async () => ({ entries: [
    { name: 'index.html', isDirectory: false }, { name: 'main.ts', isDirectory: false },
  ] });
  const page = await screen('../src/ui/workspace.ui.ts', { workspacePath: '/workspace', input: { files: [review] } }, { tools: native.tools });
  await page.settle();
  await page.click(control(page, '切换至项目工作树')); await page.settle();
  for (const [name, content] of [['index.html', html], ['main.ts', script]]) {
    await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === `/workspace/${name}`));
    await page.settle();
    const selection = page.nodes().find(node => node.type === 'CodeEditor');
    assert.ok(selection, 'Source preview uses the shared native editor');
    assert.equal(selection.props.filePath, `/workspace/${name}`);
    assert.equal(selection.props.text, content);
  }
  await page.click(control(page, '切换至变更文件列表')); await page.settle();
  await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === review.path));
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'new'));
  assert.deepEqual(page.errors, []);
});

test('late previews cannot reopen over a newly selected diff, and read errors remain visible', async () => {
  let release;
  const native = host({ read: async path => {
    if (path.endsWith('slow.ts')) { await new Promise(resolve => { release = resolve; }); return { content: 'obsolete-preview' }; }
    throw new Error('preview read denied');
  } });
  native.tools.Files.list = async () => ({ entries: [{ name: 'slow.ts', isDirectory: false }, { name: 'denied.ts', isDirectory: false }] });
  const page = await screen('../src/ui/workspace.ui.ts', { workspacePath: '/workspace', input: { files: [review] } }, { tools: native.tools });
  await page.settle();
  await page.click(control(page, '切换至项目工作树')); await page.settle();
  const pending = page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === '/workspace/slow.ts'));
  await new Promise(resolve => setImmediate(resolve));
  await page.click(control(page, '切换至变更文件列表')); await page.settle();
  await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === review.path));
  release(); await pending; await page.settle();
  assert.ok(!page.nodes().some(node => node.props.text === 'obsolete-preview'));
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'new'));
  await page.click(control(page, '切换至项目工作树')); await page.settle();
  await page.click(page.nodes().find(node => node.type === 'InkWell' && node.props.key === '/workspace/denied.ts')); await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'Text' && node.props.text.includes('preview read denied')));
  assert.deepEqual(page.errors, []);
});

test('every diff layout uses one zoomable viewport around its bounded lazy list', async () => {
  for (const split of [false, true]) {
    for (const wrap of [false, true]) {
      const page = await screen('../src/ui/workspace.ui.ts', {
        split, wrap, input: { files: [{ ...review, diffContent: '@@ -1 +1 @@\n-old\n+' + 'long source '.repeat(80) }] },
      });
      const viewport = page.nodes().find(node => node.type === 'CodeEditor');
      assert.ok(viewport, `Missing code viewport for split=${split}, wrap=${wrap}`);
      assert.equal(viewport.props.wrapToViewport, wrap);
      assert.equal(viewport.props.contentWidth, undefined);
      assert.equal(viewport.props.contentColumns.length, split ? 2 : 1);
      assert.ok(viewport.props.contentColumns.some(column => column.text.includes('long source')));
      for (const node of page.nodes().filter(node => node.type === 'CodeText')) {
        assert.equal(node.props.softWrap, node.props.filePath === '' ? false : wrap);
      }
      assert.equal(viewport.props.fillMaxSize, true);
      const list = page.nodes().find(node => node.type === 'LazyColumn' && node.props.viewport);
      assert.equal(list.props.fillMaxSize, true);
      assert.equal(list.props.height, undefined, 'Zoom owns the logical viewport height');
      assert.equal(list.props.viewport.variableExtent, true);
    }
  }
});

test('review workspace reverses the reviewed turn by diff without workspace backup', async () => {
  const fileStore = { '/workspace/src/a.ts': 'new\n' };
  const native = host();
  native.tools.Files.exists = async path => ({ exists: Object.hasOwn(fileStore, path) });
  native.tools.Files.read = async path => ({ content: fileStore[path] ?? '' });
  native.tools.Files.write = async (path, content) => { fileStore[path] = content; return { operation: { successful: true } }; };
  native.tools.Files.deleteFile = async path => { delete fileStore[path]; return { successful: true }; };
  const turn = { path: 'src/a.ts', diffContent: '@@ -1 +1 @@\n-old\n+new', additions: 1, deletions: 1 };
  turn.undoChanges = [{ diffContent: turn.diffContent, created: false }];
  const page = await screen('../src/ui/workspace.ui.ts', { workspacePath: '/workspace', input: { files: [turn] } }, { tools: native.tools });
  await page.settle();
  const undo = page.nodes().find(node => node.type === 'IconButton' && node.props.tooltip === '按变更记录撤销本轮改动');
  assert.ok(undo, 'lastTurn source exposes the diff-based undo action');
  await dispatch(page, undo, 'onClick');
  const dialog = page.nodes().find(node => node.type === 'AlertDialog');
  assert.ok(dialog);
  assert.equal(dialog.props.title, '撤销这些变更？');
  await dispatch(page, dialog, 'onConfirm');
  assert.equal(fileStore['/workspace/src/a.ts'], 'old\n');
  assert.deepEqual(JSON.parse(JSON.stringify(page.toasts)), ['已撤销 1 个文件的变更']);
});

test('review workspace keeps undo disabled for git and branch sources', async () => {
  const native = host();
  const page = await screen('../src/ui/workspace.ui.ts', { ...binding, input: { files: [] } }, { tools: native.tools });
  await page.settle();
  const undo = page.nodes().find(node => node.type === 'IconButton' && node.props.tooltip === '切换到“上一轮变更”后可撤销');
  assert.ok(undo, 'undo stays visible but disabled without a reviewed turn');
  assert.equal(undo.props.enabled, false);
});

test('a broken Git child retains a sibling diff and a child-specific catalog error', async () => {
  const mount = '/workspace/mono', healthy = mount + '/healthy';
  const tools = {
    Files: {
      list: async () => ({ entries: [{ name: 'broken', isDirectory: true }, { name: 'healthy', isDirectory: true }] }),
      exists: async () => ({ exists: true }),
    },
    SoftwareSettings: { exec: async args => {
      assert.equal(args[2], 'exec');
      assert.equal(args[5], 'mono');
      assert.deepEqual(Array.from(args.slice(6, 8)), ['git', '-C']);
      const child = args[8], git = args.slice(10);
      if (child === 'broken') return JSON.stringify({ exitCode: 128, stdout: '', stderr: 'bad git marker', workingDirectory: mount + '/broken' });
      assert.equal(child, 'healthy');
      let stdout;
      if (git[0] === 'rev-parse') stdout = git.includes('--show-toplevel') ? healthy + '\n' : 'head\n';
      else if (git.includes('status')) stdout = ' M a.ts\0';
      else if (git.includes('--numstat')) stdout = '1\t1\ta.ts\0';
      else if (git.includes('--unified=3')) stdout = '@@ -1 +1 @@\n-old\n+healthy change';
      else throw new Error('Unexpected Git command');
      return JSON.stringify({ exitCode: 0, stdout, stderr: '', workingDirectory: healthy });
    } },
  };
  const page = await screen('../src/ui/workspace.ui.ts', { workspaceId: 'w-1', workspacePath: mount, workspaceFolders: [{ name: 'mono', path: mount }], input: { files: [] } }, { tools });
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'CodeText' && node.props.text === 'healthy change'));
  assert.ok(page.nodes().some(node => node.type === 'Text' && node.props.text?.includes('mono/broken:') && node.props.text?.includes('bad git marker')));
  assert.ok(!page.nodes().some(node => node.props.text === '无法加载文件变更'));
});
