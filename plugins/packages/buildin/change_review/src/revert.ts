import type { ReviewFile } from './model';

/** A single parsed diff row, keeping the marker needed to reverse it. */
interface RevertRow { kind: 'context' | 'add' | 'remove'; text: string }
/** A unified hunk reduced to the fields required for reversal. */
interface RevertHunk { oldStart: number; newStart: number; rows: RevertRow[] }

/** Minimum injectable file surface required to revert one turn. */
export interface RevertFileIo {
  resolve(path: string): Promise<string>;
  read(path: string): Promise<string>;
  write(path: string, content: string): Promise<void>;
  remove(path: string): Promise<void>;
  exists(path: string): Promise<boolean>;
}

/** One file's reversal result, always reported instead of aborting the whole turn. */
export interface RevertOutcome { path: string; action: 'restored' | 'deleted' | 'failed'; detail?: string }

/** Parses headerless and standard unified hunks, ignoring headers and no-newline markers. */
function parseHunks(diff: string): RevertHunk[] {
  const hunks: RevertHunk[] = [];
  let hunk: RevertHunk | null = null;
  for (const raw of diff.split('\n')) {
    const line = raw.endsWith('\r') ? raw.slice(0, -1) : raw;
    const header = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
    if (header !== null) {
      hunk = { oldStart: Number(header[1]), newStart: Number(header[3]), rows: [] };
      hunks.push(hunk);
      continue;
    }
    if (hunk === null || line.startsWith('\\') || line.startsWith('---') || line.startsWith('+++')) continue;
    if (line.startsWith('+')) hunk.rows.push({ kind: 'add', text: line.slice(1) });
    else if (line.startsWith('-')) hunk.rows.push({ kind: 'remove', text: line.slice(1) });
    else if (line.startsWith(' ')) hunk.rows.push({ kind: 'context', text: line.slice(1) });
  }
  return hunks;
}

/** Splits content into lines without the trailing empty element produced by a final newline. */
function splitLines(content: string): string[] {
  if (content === '') return [];
  const lines = content.split('\n');
  if (lines[lines.length - 1] === '') lines.pop();
  return lines;
}

/** Finds an exact contiguous block, scanning outward from a preferred index before falling back globally. */
function findBlock(lines: string[], block: string[], preferred: number): number {
  const last = lines.length - block.length;
  if (block.length === 0 || last < 0) return -1;
  const start = Math.min(Math.max(preferred, 0), last);
  for (let distance = 0; distance <= last + 1; distance++) {
    const before = start - distance, after = start + distance;
    if (before >= 0 && before <= last && block.every((text, i) => lines[before + i] === text)) return before;
    if (distance > 0 && after >= 0 && after <= last && block.every((text, i) => lines[after + i] === text)) return after;
  }
  return -1;
}

/** Reverses one file diff against current content and returns the pre-change content. */
export function revertContent(current: string, diff: string): string {
  const hunks = parseHunks(diff);
  if (hunks.length === 0) throw new Error('变更记录中没有可撤销的 diff');
  const trailingNewline = current.endsWith('\n');
  const lines = splitLines(current);
  /** Applies hunks from last to first so earlier line numbers stay stable. */
  for (const hunk of [...hunks].reverse()) {
    const newSide = hunk.rows.filter(row => row.kind !== 'remove').map(row => row.text);
    const oldSide = hunk.rows.filter(row => row.kind !== 'add').map(row => row.text);
    const index = findBlock(lines, newSide, hunk.newStart - 1);
    if (index < 0) throw new Error('当前文件内容已变化，无法按该变更记录定位撤销位置');
    lines.splice(index, newSide.length, ...oldSide);
  }
  const restored = lines.join('\n');
  return restored.length === 0 ? '' : trailingNewline ? restored + '\n' : restored;
}

/** True when a diff only added lines, meaning undo should delete the whole file. */
export function isCreationDiff(diff: string): boolean {
  const hunks = parseHunks(diff);
  if (hunks.length === 0) return false;
  return hunks.every(hunk => hunk.rows.length > 0 && hunk.rows.every(row => row.kind === 'add'));
}

/** Builds the injectable file IO from the plugin's global tool surface. */
export function toolsFileIo(resolve: (path: string) => Promise<string>): RevertFileIo {
  return {
    resolve,
    read: async path => (await Tools.Files.read(path)).content,
    write: async (path, content) => { await Tools.Files.write(path, content); },
    remove: async path => { await Tools.Files.deleteFile(path); },
    exists: async path => (await Tools.Files.exists(path)).exists,
  };
}

/** Reverts every reviewed file through the supplied IO, reporting each outcome independently. */
export async function revertFiles(files: ReviewFile[], io: RevertFileIo): Promise<RevertOutcome[]> {
  const outcomes: RevertOutcome[] = [];
  for (const file of files) {
    try {
      const target = await io.resolve(file.path);
      if (isCreationDiff(file.diffContent)) {
        if (await io.exists(target)) await io.remove(target);
        outcomes.push({ path: file.path, action: 'deleted' });
        continue;
      }
      const current = await io.read(target);
      const restored = revertContent(current, file.diffContent);
      await io.write(target, restored);
      outcomes.push({ path: file.path, action: 'restored' });
    } catch (error) {
      outcomes.push({ path: file.path, action: 'failed', detail: error instanceof Error ? error.message : String(error) });
    }
  }
  return outcomes;
}
