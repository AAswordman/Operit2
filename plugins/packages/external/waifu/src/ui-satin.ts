import type { ComposeCanvasCommand, ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";

/** Draws the delay scale and keeps the numeric field outside the drag target. */
export function satinSlider(ctx: ComposeDslContext, key: string, label: string, value: number,
    scale: { min: number; max: number; step: number; tick: number }, invalid: string | undefined,
    enabled: boolean, change: (input: string) => void): ComposeNode {
  const { UI } = ctx, colors = ctx.MaterialTheme.colorScheme;
  const { min, max, step, tick } = scale;
  const dark = ctx.Theme.getCurrent().brightness === "dark";
  const height = 34, shape = { cornerRadius: 9 };
  const fraction = (value - min) / (max - min);
  const progress = { unit: "fraction" as const, value: fraction };
  const commands: ComposeCanvasCommand[] = [
    { type: "Rect", x: 0, y: 0, width: progress, height, color: colors.primary.copy({ alpha: 0.15 }) },
  ];
  for (let mark = (Math.floor(min / tick) + 1) * tick; mark < max; mark += tick) {
    const x = { unit: "fraction" as const, value: (mark - min) / (max - min) };
    commands.push({ type: "Line", x1: x, x2: x, y1: height - 3.5, y2: height,
      color: mark <= value ? colors.primary.copy({ alpha: 0.42 }) : colors.onSurface.copy({ alpha: 0.14 }) });
  }
  if (fraction > 0.015) {
    commands.push({ type: "Line", x1: progress, x2: progress, y1: (height - 13) / 2, y2: (height + 13) / 2,
      strokeWidth: 1.8, color: colors.primary.copy({ alpha: 0.48 }) });
  }
  const track = dark ? colors.surfaceContainerLowest : colors.surfaceContainerHighest.copy({ alpha: 0.52 });
  const outline = colors.outlineVariant.copy({ alpha: dark ? 0.34 : 0.52 });
  return UI.Row({ key: key + "-row", fillMaxWidth: true, verticalAlignment: "center", spacing: 6 }, [
    UI.Box({ weight: 1, height, background: track, backgroundShape: shape,
      modifier: ctx.Modifier.border(0.8, outline, shape).clip(shape) }, [
      UI.Canvas({ fillMaxWidth: true, height, commands }),
      UI.Row({ fillMaxWidth: true, height, paddingHorizontal: 9, verticalAlignment: "center", spacing: 5 }, [
        UI.Icon({ name: "Schedule", size: 13.5, tint: colors.onSurfaceVariant }),
        UI.Text({ text: label, weight: 1, maxLines: 1, overflow: "ellipsis", fontSize: 11.5, fontWeight: "500",
          color: colors.onSurface.copy({ alpha: 0.88 }) }),
      ]),
      UI.Slider({ key, enabled, fillMaxWidth: true, height, min, max, divisions: (max - min) / step, value,
        label: `${value} ms`, modifier: ctx.Modifier.alpha(0), onValueChange: next => change(String(Math.round(next))) }),
    ]),
    UI.TextField({ key: key + "-input", width: 72, singleLine: true, keyboardType: "number", imeAction: "done",
      readOnly: !enabled, value: invalid === undefined ? String(value) : invalid, onValueChange: change,
      style: { fontSize: 12, fontWeight: "500" }, isError: invalid !== undefined,
      suffix: UI.Text({ text: "ms", fontSize: 11, color: colors.onSurfaceVariant }),
      decoration: { isDense: true, filled: true, fillColor: track, cornerRadius: 9, contentPadding: { horizontal: 7, vertical: 8 },
        borderColor: invalid === undefined ? outline : colors.error, focusedBorderColor: invalid === undefined ? colors.primary : colors.error } }),
  ]);
}

/** Mirrors the character card settings within this standalone plugin. */
export function satinControls(ctx: ComposeDslContext, enabled: boolean) {
  const colors = ctx.MaterialTheme.colorScheme;
  const dark = ctx.Theme.getCurrent().brightness === "dark";
  const track = dark ? colors.surfaceContainerLowest : colors.surfaceContainerHighest.copy({ alpha: 0.52 });
  const outline = colors.outlineVariant.copy({ alpha: dark ? 0.34 : 0.52 });
  const selectedBorder = colors.primary.copy({ alpha: dark ? 0.48 : 0.38 });
  const selectedFill = colors.primary.copy({ alpha: dark ? 0.14 : 0.075 });
  const decoration = {
    filled: true, fillColor: track, isDense: true, cornerRadius: 11,
    borderColor: outline, focusedBorderColor: colors.primary.copy({ alpha: 0.72 }),
    contentPadding: { horizontal: 12, vertical: 10 },
  };
  /** Matches the primary-tinted icon plate on section and modal headers. */
  function badge(name: string, size = 22): ComposeNode {
    return ctx.UI.Box({ width: size, height: size, contentAlignment: "center",
      background: colors.primary.copy({ alpha: dark ? 0.14 : 0.11 }), backgroundShape: { cornerRadius: size * 0.29 } },
      ctx.UI.Icon({ name, size: size === 22 ? 13.5 : 15, tint: colors.primary }));
  }
  /** Uses the settings section's 14dp outline, icon, title and trailing action. */
  function section(key: string, title: string, icon: string, controls: ComposeNode[], children: ComposeNode[]): ComposeNode {
    const shape = { cornerRadius: 14 };
    return ctx.UI.Box({ key, fillMaxWidth: true, paddingBottom: 10 }, ctx.UI.Surface({ fillMaxWidth: true, shape,
      color: colors.surfaceContainerHigh.copy({ alpha: dark ? 0.26 : 0.56 }),
      modifier: ctx.Modifier.border(0.9, colors.onSurface.copy({ alpha: dark ? 0.065 : 0.08 }), shape) },
      ctx.UI.Column({ fillMaxWidth: true, paddingHorizontal: 13, paddingTop: 11, paddingBottom: 13 }, [
        ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [badge(icon),
          ctx.UI.Text({ text: title, weight: 1, fontSize: 13.5, fontWeight: "700", color: colors.onSurface }), ...controls]),
        ctx.UI.Spacer({ height: 10 }), ctx.UI.Column({ fillMaxWidth: true, spacing: 8 }, children),
      ])));
  }
  /** Keeps selection, shape and contrast consistent across lists and form rows. */
  function rowStyle(selected: boolean) {
    const shape = { cornerRadius: 10.5 };
    return {
      backgroundShape: shape, background: selected ? selectedFill : track,
      modifier: ctx.Modifier.border(0.85, selected ? selectedBorder : outline, shape),
    };
  }
  /** Shares the SatinActionTile alignment across switches and library rows. */
  function tile(key: string, leading: ComposeNode, label: string, subtitle: string | undefined,
      trailing: ComposeNode[], action?: () => void, selected = false): ComposeNode {
    return ctx.UI.Row({ key, fillMaxWidth: true, paddingHorizontal: 11, paddingVertical: subtitle ? 10 : 8,
      spacing: 8, verticalAlignment: "center", ...rowStyle(selected),
      ...(enabled && action ? { onClick: action } : {}) }, [leading,
      ctx.UI.Column({ weight: 1, spacing: 2 }, [
        ctx.UI.Text({ text: label, fontSize: 12.2, fontWeight: "500", color: selected && !dark ? colors.primary : colors.onSurface }),
        ...(subtitle ? [ctx.UI.Text({ text: subtitle, fontSize: 11, color: colors.onSurfaceVariant.copy({ alpha: 0.86 }) })] : []),
      ]), ...trailing,
    ]);
  }
  /** Places the compact native switch in the same trailing slot as SatinMiniSwitch. */
  function toggle(key: string, label: string, checked: boolean, change: (value: boolean) => void, hint?: string, icon = "Tune"): ComposeNode {
    return tile(key + "-row", ctx.UI.Icon({ name: icon, size: 14.5, tint: checked ? colors.primary : colors.onSurfaceVariant }),
      label, hint, [ctx.UI.Switch({ key, checked, enabled, width: 36, height: 24, onCheckedChange: change })], () => change(!checked), checked);
  }
  /** Uses the label and padding from satinFieldDecoration rather than an extra label row. */
  function field(key: string, label: string, value: string, change: (value: string) => void, lines = 1): ComposeNode {
    return ctx.UI.TextField({ key, label, value, readOnly: !enabled, decoration, fillMaxWidth: true, style: { fontSize: 13 },
      singleLine: lines === 1, minLines: lines, maxLines: lines === 1 ? 1 : 8,
      onValueChange: value => { if (enabled) change(value); } });
  }
  /** Renders supporting copy below settings and inside status groups. */
  function note(text: string): ComposeNode {
    return ctx.UI.Text({ text, fontSize: 11.5, color: colors.onSurfaceVariant });
  }
  /** Places secondary actions in compact, tinted pills. */
  function action(label: string, onClick: () => void, active = true): ComposeNode {
    return ctx.UI.TextButton({ text: label, compact: true, enabled: enabled && active, onClick,
      contentPadding: { horizontal: 10, vertical: 6 }, containerColor: track });
  }
  /** Renders equal-width Satin segments for the editor tabs and the reply mode. */
  function segmented<T extends string>(key: string, items: T[], current: T, label: (item: T) => string, select: (item: T) => void): ComposeNode {
    const pill = { cornerRadius: 7.8 };
    return ctx.UI.Row({ key, fillMaxWidth: true, padding: 3, spacing: 3, ...rowStyle(false) }, items.map(item => {
      const selected = current === item;
      return ctx.UI.Row({ key: `${key}-${item}`, weight: 1, paddingHorizontal: 3, paddingVertical: 8, horizontalArrangement: "center",
        ...(selected ? { background: selectedFill, backgroundShape: pill, modifier: ctx.Modifier.border(0.85, selectedBorder, pill) } : {}),
        ...(enabled ? { onClick: () => select(item) } : {}) }, ctx.UI.Text({ text: label(item), weight: 1, textAlign: "center",
          fontSize: 12, fontWeight: selected ? "600" : "500", color: selected ? colors.primary : colors.onSurfaceVariant }));
    }));
  }
  /** Separates the editor's fixed controls from the form. */
  function divider(): ComposeNode {
    return ctx.UI.Box({ fillMaxWidth: true, height: 0.85, background: colors.outlineVariant.copy({ alpha: 0.3 }) });
  }
  return { field, toggle, section, badge, tile, rowStyle, note, action, segmented, divider, outline,
    surface: dark ? colors.surfaceContainerLow : colors.surface };
}
