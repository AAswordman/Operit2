import { lineStats, type ReviewFile } from './model';

/** Captures the unmodified output of the host's argument-vector executor. */
export interface CommandOutput { exitCode: number | null; stdout: string; stderr: string; workingDirectory: string }
export type WorkspaceFolder = { name: string; path: string };
type GitTarget = WorkspaceFolder & { workspaceId: string; child?: string };
export type RunCommand = (workspace: GitTarget, program: string, args: string[]) => Promise<CommandOutput>;
export interface ResolvedPath { vfsPath: string; nativePath: string }
export interface GitFile extends ReviewFile { root: string; workspace: GitTarget; status: string; untracked: boolean; originalPath: string | null; base: string | null; unborn: boolean; loaded?: boolean }

/** Splits the shared node-qualified address syntax while preserving native drive paths. */
function address(value: string): { node: string | null; path: string } {
  const path = value.trim(), match = /^([^:/\\]{2,}):([\s\S]*)$/.exec(path);
  if (match === null) return { node: null, path };
  return { node: match[1], path: match[2].startsWith('//') ? match[2].slice(1) : match[2] };
}

/** Keeps resolved VFS resources attached to the device that owns their mounts. */
function ownedPath(node: string | null, path: string): string {
  return node === null ? path : `${node}://${path.replace(/^\/+/, '')}`;
}

/** Executes a Core command on its explicitly selected device through the SDK transport. */
async function command(node: string | null, args: string[]): Promise<string> {
  return (node === null ? Tools : Tools.device(node)).SoftwareSettings.exec(['--json', 'workspace', ...args]);
}

/** Runs through the workspace owner's authenticated core-command transport. */
export async function runCommand(workspace: GitTarget, program: string, args: string[]): Promise<CommandOutput> {
  const { node } = address(workspace.path);
  const directory = workspace.child === undefined ? [] : ['-C', workspace.child];
  return JSON.parse(await command(node, ['exec', workspace.workspaceId, '--folder', workspace.name, program, ...directory, ...args])) as CommandOutput;
}

/** Resolves locators through the owning runtime mapper, including Git's native roots. */
export async function resolvePath(path: string, native = false, workspace = ''): Promise<ResolvedPath> {
  const target = address(path), node = target.node ?? address(workspace).node;
  const result = JSON.parse(await command(node, ['resolve-path', ...(native ? ['--native'] : []), target.path])) as ResolvedPath;
  return { ...result, vfsPath: ownedPath(node, result.vfsPath) };
}

/** Resolves tool-result resource locators at the runtime boundary, including relative and native paths. */
export async function resolveResource(workspace: string, path: string): Promise<ResolvedPath> {
  const base = address(workspace), target = address(path), node = target.node ?? base.node;
  const directory = target.node !== null && target.node !== base.node ? '' : base.path;
  const result = JSON.parse(await command(node, ['resolve-path', '--from', directory, target.path])) as ResolvedPath;
  return { ...result, vfsPath: ownedPath(node, result.vfsPath) };
}

/** Delivers a platform-neutral external-open intent to the runtime's registered host. */
export async function openPath(path: string, action: 'reveal' | 'terminal' | 'program', programArgs: string[] = []): Promise<void> {
  const target = address(path);
  await command(target.node, ['open-path', target.path, action, ...programArgs]);
}

/** Rejects unsuccessful commands without swallowing diagnostics or trying another executable. */
export async function git(run: RunCommand, workspace: GitTarget, args: string[]): Promise<string> {
  const result = await run(workspace, 'git', ['--no-optional-locks', ...args]);
  if (result.exitCode !== 0) throw new Error(`git ${args[0]} (${result.exitCode}): ${result.stderr.trim()}`);
  return result.stdout;
}

/** Preserves NUL-delimited filenames and the destination-first porcelain rename format. */
export function parseStatus(text: string): { path: string; status: string; untracked: boolean; originalPath: string | null }[] {
  const records = text.split('\0');
  const result: { path: string; status: string; untracked: boolean; originalPath: string | null }[] = [];
  for (let index = 0; index < records.length; index++) {
    const record = records[index];
    if (record.length === 0) continue;
    if (record.length < 4 || record[2] !== ' ') throw new Error('Invalid git status record');
    const flags = record.slice(0, 2);
    const renamed = /[RC]/.test(flags);
    const originalPath = renamed ? records[++index] : null;
    if (renamed && !originalPath) throw new Error('Missing git rename source');
    const status = flags === '??' || flags === 'AA' || flags === 'DD' || /U/.test(flags) ? 'U'
      : /A/.test(flags) ? 'A' : /D/.test(flags) ? 'D' : renamed ? 'R' : 'M';
    result.push({ path: record.slice(3), status, untracked: flags === '??', originalPath });
  }
  return result;
}

/** Reads branch name-status output without interpreting tabs or newlines inside paths. */
export function parseNameStatus(text: string): { path: string; status: string; untracked: boolean; originalPath: string | null }[] {
  const records = text.split('\0');
  const result: { path: string; status: string; untracked: boolean; originalPath: string | null }[] = [];
  for (let index = 0; index < records.length; index++) {
    const flag = records[index];
    if (flag === '') continue;
    if (!/^[ACDMRTUXB]\d*$/.test(flag)) throw new Error('Invalid git name-status record');
    const originalPath = /^[RC]/.test(flag) ? records[++index] : null;
    const path = records[++index];
    if (!path || originalPath === '') throw new Error('Missing git name-status path');
    result.push({ path, status: flag[0] === 'C' ? 'R' : flag[0], untracked: false, originalPath });
  }
  return result;
}

/** Parses machine-readable numstat records, including both paths of a rename. */
export function parseNumstat(text: string): Map<string, { additions: number; deletions: number }> {
  const records = text.split('\0'), result = new Map<string, { additions: number; deletions: number }>();
  for (let index = 0; index < records.length; index++) {
    if (records[index] === '') continue;
    const match = /^(\d+|-)\t(\d+|-)\t([\s\S]*)$/.exec(records[index]);
    if (match === null) throw new Error('Invalid git numstat record');
    let path = match[3];
    if (path === '') { index++; path = records[++index]; }
    if (!path) throw new Error('Missing git numstat path');
    result.set(path, { additions: match[1] === '-' ? 0 : Number(match[1]), deletions: match[2] === '-' ? 0 : Number(match[2]) });
  }
  return result;
}

/** Selects the declared upstream or conventional base from one complete ref inventory, without command retries. */
export async function comparisonBase(workspace: GitTarget, run: RunCommand): Promise<string> {
  const inventory = await git(run, workspace, ['for-each-ref', '--format=%(refname)%00%(HEAD)%00%(upstream)']);
  const refs = new Set<string>();
  let upstream: string | null = null;
  for (const record of inventory.split('\n')) {
    if (record === '') continue;
    const [name, current, tracking] = record.replace(/\r$/, '').split('\0');
    refs.add(name);
    if (current === '*' && tracking !== '') upstream = tracking;
  }
  if (upstream !== null) {
    if (!refs.has(upstream)) throw new Error(`The configured upstream does not exist: ${upstream}`);
    return upstream;
  }
  const conventional = ['refs/remotes/origin/main', 'refs/heads/main', 'refs/remotes/origin/master', 'refs/heads/master'].find(ref => refs.has(ref));
  if (conventional !== undefined) return conventional;
  const history = (await git(run, workspace, ['rev-list', '--max-count=2', 'HEAD'])).trim().split('\n');
  if (history.length < 2) throw new Error('This repository has no branch comparison base');
  return history[1];
}

/** Loads one repository catalog with explicit handling of its initial, unborn HEAD state. */
export async function loadChanges(workspace: GitTarget, source: 'git' | 'branch', base: string | null, run: RunCommand = runCommand): Promise<GitFile[]> {
  const root = (await git(run, workspace, ['rev-parse', '--show-toplevel'])).replace(/\r?\n$/, '');
  const head = await run(workspace, 'git', ['--no-optional-locks', 'rev-parse', '--verify', '--quiet', 'HEAD']);
  if (head.exitCode !== 0 && head.exitCode !== 1) throw new Error(`Cannot inspect HEAD: ${head.stderr}`);
  const unborn = head.exitCode === 1;
  if (source === 'branch' && unborn) return [];
  const selectedBase = source === 'branch' ? base ?? await comparisonBase(workspace, run) : null;
  const revision = source === 'branch' ? `${selectedBase}...HEAD` : 'HEAD';
  const [status, numstat] = await Promise.all([
    git(run, workspace, ['-C', root, ...(source === 'branch' ? ['diff', '--name-status', '-z', revision, '--'] : ['status', '--porcelain=v1', '-uall', '-z'])]),
    unborn ? Promise.resolve('') : git(run, workspace, ['-C', root, 'diff', '--numstat', '-z', revision, '--']),
  ]);
  const stats = parseNumstat(numstat);
  const entries = source === 'branch' ? parseNameStatus(status) : parseStatus(status);
  return entries.map(entry => ({ ...entry, root, workspace, base: selectedBase, unborn, diffContent: '',
    additions: stats.get(entry.path)?.additions ?? 0, deletions: stats.get(entry.path)?.deletions ?? 0 }));
}

/** Identifies the exact repository within a mount for a catalog error. */
function targetLabel(target: GitTarget): string {
  return target.child === undefined ? target.name : `${target.name}/${target.child}`;
}

/** Discovers Git roots under one mount without discarding siblings after a failed marker probe. */
async function repositories(folder: GitTarget): Promise<{ targets: GitTarget[]; errors: string[] }> {
  const { entries } = await Tools.Files.list(folder.path);
  const targets = entries.some(entry => entry.name === '.git') ? [folder] : [];
  const children = entries.filter(entry => entry.isDirectory && !entry.name.startsWith('.'))
    .map(entry => ({ ...folder, child: entry.name }));
  const nested = await Promise.allSettled(children.map(async target => {
    const marker = `${folder.path.replace(/\/$/, '')}/${target.child}/.git`;
    return (await Tools.Files.exists(marker)).exists;
  }));
  const errors: string[] = [];
  nested.forEach((result, index) => {
    if (result.status === 'rejected') errors.push(`${targetLabel(children[index])}: ${result.reason}`);
    else if (result.value) targets.push(children[index]);
  });
  return { targets, errors };
}

/** Loads each mount and repository independently, retaining healthy catalogs and precise failures. */
export async function loadWorkspaceChanges(workspaceId: string, folders: WorkspaceFolder[], source: 'git' | 'branch', base: string | null) {
  const results = await Promise.allSettled(folders.map(async folder => {
    const { targets, errors } = await repositories({ ...folder, workspaceId });
    const changes = await Promise.allSettled(targets.map(target => loadChanges(target, source, base)));
    return { targets, errors, changes };
  }));
  const files: GitFile[] = [], errors: string[] = [];
  const seen = new Set<string>();
  results.forEach((result, index) => {
    if (result.status === 'rejected') {
      errors.push(`${folders[index].name}: ${result.reason}`);
      return;
    }
    const { targets, errors: discoveryErrors, changes } = result.value;
    errors.push(...discoveryErrors);
    changes.forEach((change, targetIndex) => {
      if (change.status === 'rejected') {
        errors.push(`${targetLabel(targets[targetIndex])}: ${change.reason}`);
        return;
      }
      if (!change.value.length) return;
      const root = JSON.stringify([address(change.value[0].workspace.path).node, change.value[0].root]);
      if (seen.has(root)) return;
      seen.add(root);
      files.push(...change.value);
    });
  });
  return { files, errors };
}

/** Loads the exact selected comparison and keeps untracked files independent of platform null devices. */
export async function loadFileDiff(file: GitFile, readUntracked: () => Promise<string>, run: RunCommand = runCommand): Promise<GitFile> {
  let diffContent: string;
  if (file.untracked || file.unborn) {
    const content = await readUntracked();
    const lines = content.length === 0 ? [] : content.replace(/\n$/, '').split('\n');
    diffContent = lines.length === 0 ? '' : `--- /dev/null\n+++ b/${file.path}\n@@ -0,0 +1,${lines.length} @@\n${lines.map(line => `+${line}`).join('\n')}`;
  } else {
    diffContent = await git(run, file.workspace, ['-C', file.root, 'diff', '--unified=3', '--no-ext-diff', '--no-textconv',
      file.base === null ? 'HEAD' : `${file.base}...HEAD`, '--', ...(file.originalPath === null ? [] : [file.originalPath]), file.path]);
  }
  return { ...file, diffContent, ...lineStats(diffContent), loaded: true };
}
