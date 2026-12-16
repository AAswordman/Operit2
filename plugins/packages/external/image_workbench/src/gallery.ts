import type { GenerationResult } from './model';

/** Gives concurrent chat and workbench writes separate immutable records. */
export function newId(): string {
  return `${Date.now()}-${Math.random().toString(36).slice(2, 12)}`;
}

/** Publishes a complete manifest only after all media files have been saved. */
export async function publish(item: GenerationResult): Promise<GenerationResult> {
  const directory = `${ToolPkg.getSpaceDataDir()}/gallery`;
  const created = await Tools.Files.mkdir(directory, true);
  if (!created.successful) throw new Error(created.details);
  const path = `${directory}/${item.id}`;
  const write = await Tools.Files.write(`${path}.tmp`, JSON.stringify(item));
  if (!write.operation.successful) throw new Error(write.operation.details);
  const moved = await Tools.Files.move(`${path}.tmp`, `${path}.json`);
  if (!moved.successful) throw new Error(moved.details);
  return item;
}

/** Lists persisted records newest first without loading any image bytes. */
export async function galleryIds(): Promise<string[]> {
  const directory = `${ToolPkg.getSpaceDataDir()}/gallery`;
  if (!(await Tools.Files.exists(directory)).exists) return [];
  return (await Tools.Files.list(directory)).entries
    .filter(entry => !entry.isDirectory && /^\d+-[a-z0-9]+\.json$/.test(entry.name))
    .map(entry => entry.name.slice(0, -5)).sort().reverse();
}

/** Resolves only space-owned records, never arbitrary paths supplied by chat XML. */
export async function loadRecord(id: string): Promise<GenerationResult> {
  if (!/^\d+-[a-z0-9]+$/.test(id)) throw new Error('Invalid gallery ID');
  const root = ToolPkg.getSpaceDataDir();
  const record: GenerationResult = JSON.parse((await Tools.Files.read(`${root}/gallery/${id}.json`)).content);
  if (record.id !== id || !Array.isArray(record.assets) || !record.assets.length || record.assets.some(asset =>
    !asset.uri.startsWith(`${root}/generations/`) || /(?:^|\/)\.\.?\/|[\\\r\n]/.test(asset.uri))) throw new Error('Invalid gallery record');
  return record;
}
