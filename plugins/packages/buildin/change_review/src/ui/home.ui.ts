import type { ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { text } from '../lang.js';

/** Offers a single, quiet entry to workspace changes. */
export default function Home(ctx: ComposeDslContext): ComposeNode {
  const { UI, Modifier: M } = ctx, c = ctx.MaterialTheme.colorScheme;
  async function open(): Promise<void> {
    await ctx.navigate('toolpkg:com.operit.change_review:ui:workspace');
  }
  return UI.InkWell({ onClick: open, shape: { cornerRadius: 8 } },
    UI.Row({ modifier: M.padding(12, 16), verticalAlignment: 'center' }, [
      UI.Icon({ name: 'difference_outlined', size: 18, tint: c.onSurfaceVariant }),
      UI.Spacer({ width: 10 }),
      UI.Column({ weight: 1, horizontalAlignment: 'start' }, [
        UI.Text({ text: text('codeChanges'), style: 'bodyMedium', fontWeight: '500', color: c.onSurface }),
        UI.Spacer({ height: 4 }),
        UI.Text({ text: text('reviewFileChanges'), style: 'bodySmall', color: c.onSurfaceVariant }),
      ]),
      UI.Spacer({ width: 12 }),
      UI.Icon({ name: 'chevron_right_rounded', size: 16, tint: c.onSurfaceVariant }),
    ]));
}
