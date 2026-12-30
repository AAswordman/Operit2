import type { ComposeCanvasCommand, ComposeDslContext, ComposeNode } from "../../../../../types/v200/compose-dsl.js";

/** Matches the settings palette and compact controls inside the standalone plugin. */
export function satinControls(ctx: ComposeDslContext, enabled: boolean) {
  const { UI, Modifier } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const dark = ctx.Theme.getCurrent().brightness === "dark";
  const track = dark ? colors.surfaceContainerLowest : colors.surfaceContainerHighest.copy({ alpha: 0.52 });
  const outline = colors.outlineVariant.copy({ alpha: dark ? 0.34 : 0.52 });
  const badgeFill = (dark ? colors.surfaceContainerHigh : colors.surface).copy({ alpha: 0.82 });
  const badgeBorder = dark ? colors.onSurface.copy({ alpha: 0.08 }) : colors.outlineVariant.copy({ alpha: 0.44 });

  /** Groups related controls under a tinted icon and a compact heading. */
  function section(icon: string, title: string, children: ComposeNode[], action?: ComposeNode): ComposeNode {
    const shape = { cornerRadius: 14 };
    return UI.Surface({ fillMaxWidth: true, shape, color: colors.surfaceContainerHigh.copy({ alpha: dark ? 0.26 : 0.56 }),
      modifier: Modifier.border(0.9, colors.onSurface.copy({ alpha: dark ? 0.065 : 0.08 }), shape) },
      UI.Column({ fillMaxWidth: true, paddingHorizontal: 13, paddingTop: 11, paddingBottom: 13, spacing: 10 }, [
        UI.Row({ fillMaxWidth: true, spacing: 8, verticalAlignment: "center" }, [
          UI.Box({ width: 22, height: 22, contentAlignment: "center", backgroundShape: { cornerRadius: 6.5 },
            background: colors.primary.copy({ alpha: dark ? 0.14 : 0.11 }) }, UI.Icon({ name: icon, size: 13.5, tint: colors.primary })),
          UI.Text({ text: title, weight: 1, fontSize: 13.5, fontWeight: "700", color: colors.onSurface }),
          ...(action ? [action] : []),
        ]),
        UI.Column({ fillMaxWidth: true, spacing: 8 }, children),
      ]));
  }

  /** Uses the whole tile as the switch target and highlights the active state. */
  function toggle(icon: string, label: string, hint: string, checked: boolean, change: (value: boolean) => void): ComposeNode {
    const shape = { cornerRadius: 10.5 };
    const border = checked ? colors.primary.copy({ alpha: dark ? 0.48 : 0.38 }) : outline;
    return UI.Row({ fillMaxWidth: true, spacing: 8, paddingHorizontal: 11, paddingVertical: 10, verticalAlignment: "center",
      backgroundShape: shape, background: checked ? colors.primary.copy({ alpha: dark ? 0.14 : 0.075 }) : track,
      modifier: Modifier.border(0.85, border, shape), ...(enabled ? { onClick: () => change(!checked) } : {}) }, [
      UI.Icon({ name: icon, size: 14.5, tint: checked ? colors.primary : colors.onSurfaceVariant }),
      UI.Column({ weight: 1, spacing: 2 }, [
        UI.Text({ text: label, fontSize: 12.2, fontWeight: "500", color: checked && !dark ? colors.primary : colors.onSurface }),
        UI.Text({ text: hint, fontSize: 11, color: colors.onSurfaceVariant.copy({ alpha: 0.86 }) }),
      ]),
      UI.Switch({ checked, enabled, width: 36, height: 24, onCheckedChange: change }),
    ]);
  }

  /** Keeps native slider gestures under the Satin track and the editable badge above it. */
  function scrub(key: string, icon: string, label: string, value: number, min: number, max: number, step: number,
      change: (next: number) => void, finish: (next: number) => void, badge: ComposeNode): ComposeNode {
    const height = 36, shape = { cornerRadius: 9 };
    const fraction = (value - min) / (max - min);
    const progress = { unit: "fraction" as const, value: fraction };
    const commands: ComposeCanvasCommand[] = [
      { type: "Rect", x: 0, y: 0, width: progress, height, color: colors.primary.copy({ alpha: 0.15 }) },
    ];
    const divisions = (max - min) / step;
    const ticks = Math.min(10, divisions);
    for (let i = 1; i < ticks; i++) {
      const x = { unit: "fraction" as const, value: i / ticks };
      commands.push({ type: "Line", x1: x, x2: x, y1: height - 4, y2: height,
        color: x.value <= fraction ? colors.primary.copy({ alpha: 0.42 }) : colors.onSurface.copy({ alpha: 0.14 }) });
    }
    if (fraction > 0.015) commands.push({ type: "Line", x1: progress, x2: progress, y1: 11.5, y2: 24.5,
      strokeWidth: 1.8, color: colors.primary.copy({ alpha: 0.48 }) });
    return UI.Box({ fillMaxWidth: true, height, contentAlignment: "end", background: track, backgroundShape: shape,
      modifier: Modifier.border(0.8, outline, shape).clip(shape) }, [
      UI.Canvas({ fillMaxWidth: true, height, commands }),
      UI.Row({ fillMaxWidth: true, verticalAlignment: "center", paddingHorizontal: 9, spacing: 5 }, [
        UI.Icon({ name: icon, size: 13.5, tint: colors.onSurfaceVariant }),
        UI.Text({ text: label, weight: 1, fontSize: 11.5, fontWeight: "500", maxLines: 1, overflow: "ellipsis",
          color: colors.onSurface.copy({ alpha: 0.88 }) }),
        UI.Spacer({ width: 48 }),
      ]),
      UI.Slider({ key, enabled, fillMaxWidth: true, height, min, max, divisions, value, modifier: Modifier.alpha(0),
        onValueChange: next => change(Math.round(next)), onValueChangeFinished: next => finish(Math.round(next)) }),
      UI.Box({ paddingEnd: 9 }, badge),
    ]);
  }

  return { section, toggle, scrub, badgeFill, badgeBorder };
}
