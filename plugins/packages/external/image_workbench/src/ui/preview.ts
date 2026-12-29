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
export function useProgress(ctx: ComposeDslContext, job: GenerationJob | null, workbench = false): ComposeNode[] {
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
  const loading = UI.Box({ key: 'image-loading-thumbnail', modifier: workbench ? ctx.Modifier.widthIn(0, 620).heightIn(0, 420).aspectRatio(job.ratio).clip(corners) : frame(ctx, job.ratio), contentAlignment: 'center', backgroundColor: '#0E1931' }, [
    UI.Svg({ source: sky, fillMaxSize: true }),
    UI.Canvas({ commands: twinkles(elapsed), fillMaxSize: true }),
    UI.Tooltip({ message: `${text('estimated')} ${percent}%` },
      UI.Text({ text: `${percent}%`, fontSize: Math.min(23, 48 * job.ratio, 130 / job.ratio), fontWeight: '500',
        color: '#F7FAFF', lineHeight: 1, letterSpacing: -0.5, maxLines: 1, textAlign: 'center' })),
  ]);
  return [thumbnail(ctx, job.id, loading, label)];
}

/** Keeps inline previews compact and fits the entire artwork inside the workbench. */
export function previews(ctx: ComposeDslContext, record: GenerationResult, open: (uri: string) => void, target: number | 'workbench' | 'gallery'): ComposeNode[] {
  const { UI, Modifier: modifiers } = ctx;
  return record.assets.map(asset => {
    if (record.kind === 'video') return UI.Markdown({ text: asset.markdown });
    const props = { uri: asset.uri, contentDescription: record.prompt };
    if (typeof target === 'number') {
      return thumbnail(ctx, asset.uri, UI.Image({ ...props, contentScale: 'crop',
        modifier: frame(ctx, target).clickable(() => open(asset.uri)),
      }), text('tapToEdit'));
    }
    return UI.Box({ key: asset.uri, fillMaxWidth: true, contentAlignment: 'center',
      modifier: modifiers.aspectRatio(target === 'gallery' ? 1.5 : 1.2).clip(corners)
        .background(ctx.MaterialTheme.colorScheme.surfaceContainerLow).clickable(() => open(asset.uri)),
    }, UI.Image({ ...props, fillMaxSize: true, contentScale: 'fit' }));
  });
}
