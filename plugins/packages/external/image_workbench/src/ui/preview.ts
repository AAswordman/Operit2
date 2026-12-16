import type { ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { text } from '../lang';
import type { GenerationJob, GenerationResult } from '../model';
import { nightSky, twinkles } from './night';

const corners = { cornerRadius: 8 };

/** Keeps both phases inside the same responsive bounds, even before the VFS image decodes. */
function frame(ctx: ComposeDslContext, ratio: number) {
  return ctx.Modifier.widthIn(0, 240).heightIn(0, 140).aspectRatio(ratio).clip(corners);
}

/** Positions the caption outside the artwork without changing the image's center. */
function thumbnail(ctx: ComposeDslContext, key: string, media: ComposeNode, caption: string): ComposeNode {
  return ctx.UI.Column({ key, fillMaxWidth: true, spacing: 4, horizontalAlignment: 'center' }, [media,
    ctx.UI.Text({ text: caption, style: 'bodySmall', textAlign: 'center', color: ctx.MaterialTheme.colorScheme.onSurface.copy({ alpha: 0.7 }) }),
  ]);
}

/** Starts only once the task has supplied its aspect and stops at the terminal snapshot. */
export function useProgress(ctx: ComposeDslContext, job: GenerationJob | null): ComposeNode[] {
  const { UI } = ctx;
  const sky = ctx.useMemo('night-sky', () => job ? nightSky(job.ratio) : '', [job?.ratio]);
  const [now, setNow] = ctx.useState('render-clock-time', Date.now());
  ctx.useEffect('render-clock', () => {
    if (!job) return () => {};
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 480);
    return () => clearInterval(timer);
  }, [job?.id]);
  if (!job) return [];
  const elapsed = Math.max(0, now - job.created_at);
  const percent = Math.min(96, Math.floor(4 + 93 * (1 - Math.exp(-elapsed / 42000))));
  const label = text(job.operation === 'edit' ? 'revising' : job.operation === 'video' ? 'generatingVideo' : 'rendering');
  const loading = UI.Box({ key: 'image-loading-thumbnail', modifier: frame(ctx, job.ratio), contentAlignment: 'center', backgroundColor: '#0E1931' }, [
    UI.Svg({ source: sky, fillMaxSize: true }),
    UI.Canvas({ commands: twinkles(elapsed), fillMaxSize: true }),
    UI.Tooltip({ message: `${text('estimated')} ${percent}%` },
      UI.Text({ text: `${percent}%`, fontSize: Math.min(23, 48 * job.ratio, 130 / job.ratio), fontWeight: '500',
        color: '#F7FAFF', lineHeight: 1, letterSpacing: -0.5, maxLines: 1, textAlign: 'center' })),
  ]);
  return [thumbnail(ctx, job.id, loading, label)];
}

/** Uses the job frame for live replacements and intrinsic thumbnails for independent gallery assets. */
export function previews(ctx: ComposeDslContext, record: GenerationResult, open: (uri: string) => void, ratio?: number): ComposeNode[] {
  return record.assets.map(asset => record.kind === 'video' ? ctx.UI.Markdown({ text: asset.markdown }) :
    thumbnail(ctx, asset.uri, ctx.UI.Image({ uri: asset.uri, contentScale: 'crop', contentDescription: record.prompt,
      modifier: (ratio === undefined ? ctx.Modifier.widthIn(0, 240).heightIn(0, 140).clip(corners) : frame(ctx, ratio)).clickable(() => open(asset.uri)),
    }), text('tapToEdit')));
}
