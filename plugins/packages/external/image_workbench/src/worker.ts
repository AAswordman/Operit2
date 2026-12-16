import type { Storage } from '../../../../types/v200/storage';
import { jobDatabase, readJob, writeJob, type QueuedGeneration } from './jobs';
import type { EditRequest, ImageRequest, VideoRequest } from './model';
import { editImage, generateImage, generateVideo } from './service';

/** Marks an interrupted claim as failed without ever repeating a possibly charged request. */
export async function recoverGeneration(): Promise<void> {
  const database = await jobDatabase(true), worker = database.collection<QueuedGeneration>('worker');
  const active = await worker.get('active');
  if (!active) return;
  const job = await readJob(active.value.job.id);
  if (job.status !== 'completed' && job.status !== 'failed') {
    await writeJob({ ...job, status: 'failed', finished_at: Date.now(), error: '生成任务已中断，未自动重试。请检查服务端任务或重新发起。' });
  }
  await worker.remove('active', { expectedVersion: active.version });
}

/** Claims one node-local request atomically across overlapping native host callbacks. */
export async function runGenerationQueue(): Promise<void> {
  const database = await jobDatabase(true), active = await database.collection<QueuedGeneration>('worker').get('active');
  if (active) {
    if (Date.now() - active.value.job.started_at! > 3600000) await recoverGeneration();
    return;
  }
  const next = (await database.collection<QueuedGeneration>('queue').list(null, 1))[0];
  if (!next) return;
  const job = { ...next.value.job, status: 'running' as const, started_at: Date.now() };
  const claim = await database.commit([
    { op: 'put', collection: 'worker', key: 'active', value: { ...next.value, job } as unknown as Storage.Value, expectedVersion: null },
    { op: 'delete', collection: 'queue', key: next.key, expectedVersion: next.version },
  ]);
  await writeJob(job);
  try {
    const result = job.operation === 'image' ? await generateImage(next.value.input as ImageRequest) :
      job.operation === 'edit' ? await editImage(next.value.input as EditRequest) : await generateVideo(next.value.input as VideoRequest);
    await writeJob({ ...job, status: 'completed', finished_at: Date.now(), result });
  } catch (cause) {
    await writeJob({ ...job, status: 'failed', finished_at: Date.now(), error: cause instanceof Error ? cause.message : String(cause) });
  }
  await database.collection<QueuedGeneration>('worker').remove('active', { expectedVersion: claim.version });
}
