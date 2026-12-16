import type { Storage } from '../../../../types/v200/storage';
import { newId } from './gallery';
import { inspectImage } from './selection';
import type { EditRequest, GenerationJob, GenerationOperation, GenerationTicket, ImageRequest, VideoRequest } from './model';

export interface QueuedGeneration {
  job: GenerationJob;
  input: ImageRequest | EditRequest | VideoRequest;
}
let local: Promise<Storage.ObjectDatabase> | undefined;
let shared: Promise<Storage.ObjectDatabase> | undefined;

/** Keeps execution claims node-local while publishing observable task state in the synchronized space. */
export function jobDatabase(nodeLocal: boolean): Promise<Storage.ObjectDatabase> {
  if (nodeLocal) return local ??= Tools.Storage.objects.open({ path: `${ToolPkg.getLocalDataDir()}/generation-queue.sqlite` });
  return shared ??= Tools.Storage.objects.open({ path: `${ToolPkg.getSpaceDataDir()}/generation-jobs.sqlite` });
}

/** Rejects arbitrary paths and unknown jobs at the public observation boundary. */
export async function readJob(id: string): Promise<GenerationJob> {
  if (typeof id !== 'string' || !/^\d+-[a-z0-9]+$/.test(id)) throw new Error('Invalid generation ID');
  const entry = await (await jobDatabase(false)).collection<GenerationJob>('jobs').get(id);
  if (!entry) throw new Error(`生成任务不存在或尚未同步：${id}`);
  return entry.value;
}

/** Publishes an atomic task snapshot without rewriting any generated media. */
export async function writeJob(job: GenerationJob): Promise<void> {
  await (await jobDatabase(false)).collection<GenerationJob>('jobs').put(job.id, job);
}

/** Returns the exact XML the assistant may emit without waiting for generation. */
export async function jobTicket(job: GenerationJob): Promise<GenerationTicket> {
  return { ...job, xml: `<image-workbench id="${job.id}"></image-workbench>` };
}

/** Resolves the requested frame before publication, preserving the source aspect for unsized edits. */
async function generationRatio(operation: GenerationOperation, input: QueuedGeneration['input']): Promise<number> {
  if ('image' in input && !input.size) {
    const source = await inspectImage(input.image);
    return source.width / source.height;
  }
  if ('size' in input && input.size) {
    const [width, height] = input.size.split('x').map(Number);
    return width / height;
  }
  if ('aspect_ratio' in input && input.aspect_ratio) {
    if (!/^\d+:\d+$/.test(input.aspect_ratio)) throw new Error('图片比例无效。');
    const [width, height] = input.aspect_ratio.split(':').map(Number);
    return width / height;
  }
  return operation === 'video' ? 16 / 9 : 1;
}

/** Commits a task before returning its ID; no network generation runs on the submitting call. */
export async function enqueueGeneration(operation: GenerationOperation, input: QueuedGeneration['input']): Promise<GenerationTicket> {
  const ratio = await generationRatio(operation, input);
  if (!Number.isFinite(ratio) || ratio < 0.1 || ratio > 10) throw new Error('图片比例无效。');
  const job: GenerationJob = { id: newId(), operation, status: 'queued', ratio, created_at: Date.now() };
  await writeJob(job);
  try {
    await (await jobDatabase(true)).collection<QueuedGeneration>('queue').put(job.id, { job, input }, { expectedVersion: null });
  } catch (cause) {
    await writeJob({ ...job, status: 'failed', finished_at: Date.now(), error: String(cause) });
    throw cause;
  }
  return jobTicket(job);
}

/** Waits asynchronously for an existing task without submitting it again or treating timeout as failure. */
export async function waitGeneration(id: string, timeoutMs = 30000): Promise<GenerationTicket> {
  if (!Number.isInteger(timeoutMs) || timeoutMs < 0 || timeoutMs > 120000) throw new Error('timeout_ms 应为 0–120000 的整数。');
  const deadline = Date.now() + timeoutMs;
  let job = await readJob(id);
  while ((job.status === 'queued' || job.status === 'running') && Date.now() < deadline) {
    await Tools.System.sleep(Math.min(500, deadline - Date.now()));
    job = await readJob(id);
  }
  return jobTicket(job);
}
