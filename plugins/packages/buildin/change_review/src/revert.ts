import type { ReviewFile } from './model';

interface Row { kind: string; text: string }
interface Hunk { oldStart: number; oldCount: number; newStart: number; newCount: number; rows: Row[] }
export interface RevertFileIo {
  resolve(path: string): Promise<string>;
  read(path: string): Promise<string>;
  write(path: string, content: string): Promise<void>;
  remove(path: string): Promise<void>;
}
export interface RevertOutcome { path: string; action: 'restored' | 'deleted' | 'failed'; detail?: string }

/** Parses counted unified hunks without confusing file contents with headers or losing line endings. */
function parseHunks(diff: string): Hunk[] {
  const hunks: Hunk[] = []; let hunk: Hunk | undefined;
  for (const line of diff.split('\n')) {
    const header = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
    if (header !== null) {
      hunk = { oldStart: +header[1], oldCount: +(header[2] ?? 1), newStart: +header[3], newCount: +(header[4] ?? 1), rows: [] };
      hunks.push(hunk);
    } else if (line === '\\ No newline at end of file' && hunk?.rows.length) {
      const row = hunk.rows[hunk.rows.length - 1]; row.text = row.text.slice(0, -1);
    } else if (hunk !== undefined && /^[ +\-]/.test(line)) {
      hunk.rows.push({ kind: line[0], text: line.slice(1) + '\n' });
    } else if (hunk !== undefined && line !== '') throw new Error('Invalid diff row');
  }
  if (hunks.length === 0 || hunks.some(h => h.rows.filter(r => r.kind !== '+').length !== h.oldCount || h.rows.filter(r => r.kind !== '-').length !== h.newCount)) throw new Error('Incomplete diff');
  return hunks;
}

/** Reverses a diff only when every hunk has one unambiguous exact match. */
export function revertContent(current: string, diff: string): string {
  const lines = current.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  for (const hunk of parseHunks(diff).reverse()) {
    const after = hunk.rows.filter(r => r.kind !== '-').map(r => r.text);
    const before = hunk.rows.filter(r => r.kind !== '+').map(r => r.text);
    if (after.length === 0) throw new Error('Deletion has no context; cannot safely locate undo');
    const matches: number[] = [];
    for (let index = 0; index <= lines.length - after.length; index++) {
      if (after.every((text, offset) => lines[index + offset] === text)) matches.push(index);
    }
    if (matches.length !== 1) throw new Error('当前文件内容已变化或位置不唯一，无法撤销');
    lines.splice(matches[0], after.length, ...before);
  }
  return lines.join('');
}

/** Identifies an empty-before diff; deletion still requires an explicit create operation and exact current content. */
export function isCreationDiff(diff: string): boolean {
  const hunks = parseHunks(diff);
  return hunks.length === 1 && hunks[0].oldStart === 0 && hunks[0].oldCount === 0 && hunks[0].newStart === 1;
}

/** Checks actual host acknowledgements for both writes and deletions. */
export function toolsFileIo(resolve: (path: string) => Promise<string>): RevertFileIo {
  return { resolve,
    read: async path => (await Tools.Files.read(path)).content,
    write: async (path, content) => { const result = (await Tools.Files.write(path, content)).operation; if (!result.successful) throw new Error(result.details); },
    remove: async path => { const result = await Tools.Files.deleteFile(path); if (!result.successful) throw new Error(result.details); },
  };
}

/** Computes each file's complete reversal before mutation and preserves later edits or conflicting files. */
export async function revertFiles(files: ReviewFile[], io: RevertFileIo): Promise<RevertOutcome[]> {
  const outcomes: RevertOutcome[] = [];
  for (const file of files) {
    try {
      const target = await io.resolve(file.path), current = await io.read(target);
      let restored = current;
      const changes = file.undoChanges;
      if (changes === undefined || changes.length === 0) throw new Error('Missing recorded operations');
      for (const change of [...changes].reverse()) restored = revertContent(restored, change.diffContent);
      const created = changes[0].created;
      if (created && !isCreationDiff(changes[0].diffContent)) throw new Error('Invalid creation diff');
      if (created && restored !== '') throw new Error('Created file contains later edits; refusing deletion');
      if (await io.read(target) !== current) throw new Error('File changed during undo');
      if (created) await io.remove(target); else await io.write(target, restored);
      outcomes.push({ path: file.path, action: created ? 'deleted' : 'restored' });
    } catch (error) {
      outcomes.push({ path: file.path, action: 'failed', detail: String(error) });
    }
  }
  return outcomes;
}
