import type { ComposeDslContext } from '../../../../../types/v200/compose-dsl';
import { jobDatabase } from '../jobs';
import type { GenerationJob } from '../model';

/** Watches one native storage key; the view never runs generation or consumes a model turn. */
export function useJob(ctx: ComposeDslContext, id: string) {
  const [job, setJob] = ctx.useState<GenerationJob | null>('observed-job', null);
  const [error, setError] = ctx.useState('job-error', '');
  const [revision, setRevision] = ctx.useState('job-revision', 0);
  ctx.useEffect('observe-job', () => {
    const controller = new AbortController();
    setJob(null); setError('');
    if (id) {
      /** Receives atomic snapshots from the existing local/synchronized storage stream. */
      async function observe(): Promise<void> {
        const collection = (await jobDatabase(false)).collection<GenerationJob>('jobs');
        for await (const entry of collection.watch(id, { signal: controller.signal })) {
          if (controller.signal.aborted) return;
          if (!entry) { setError(`生成任务不存在或尚未同步：${id}`); continue; }
          const item = entry.value;
          setJob(item); setError('');
          if (item.status === 'failed') { setError(item.error!); return; }
          if (item.status === 'completed') return;
        }
      }
      void observe().catch(cause => { if (!controller.signal.aborted) setError(String(cause)); });
    }
    return () => controller.abort();
  }, [id, revision]);
  const current = job?.id === id;
  return { job: current ? job : null, result: current && job.status === 'completed' ? job.result : null, error, refresh: () => setRevision(revision + 1),
    pending: !!id && (!current || job.status === 'queued' || job.status === 'running') };
}
