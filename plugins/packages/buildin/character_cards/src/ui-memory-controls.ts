import type { ComposeCanvasCommand, ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import { nativeUi } from "./ui-controls";
import { text } from "./lang.js";

/** Paints the SatinScrubCapsule track while retaining native slider input and step rounding. */
export function memorySlider(ctx: ComposeDslContext, key: string, label: string, icon: string, value: string,
    change: (value: string) => void, options: {
      min: number; max: number; decimals?: number; enabled: boolean; precise?: boolean;
      finish?: (value: number) => void;
    }): ComposeNode {
  const colors = ctx.MaterialTheme.colorScheme;
  const { min, max, enabled, decimals = 0, precise = false, finish } = options;
  const dark = ctx.Theme.getCurrent().brightness === "dark";
  const number = Number(value);
  const valid = value.trim() !== "" && Number.isFinite(number) && number >= min && (decimals > 0 || Number.isInteger(number));
  const height = 34, shape = { cornerRadius: 9 };
  const fraction = valid ? Math.min(1, (number - min) / (max - min)) : 0;
  const progress = { unit: "fraction" as const, value: fraction };
  const commands: ComposeCanvasCommand[] = [
    { type: "Rect", x: 0, y: 0, width: progress, height, color: colors.primary.copy({ alpha: 0.15 }) },
  ];
  for (let i = 1; i < 10; i++) {
    const x = { unit: "fraction" as const, value: i / 10 };
    commands.push({ type: "Line", x1: x, x2: x, y1: height - 3.5, y2: height,
      color: x.value <= fraction ? colors.primary.copy({ alpha: 0.42 }) : colors.onSurface.copy({ alpha: 0.14 }) });
  }
  if (fraction > 0.015) {
    commands.push({ type: "Line", x1: progress, x2: progress, y1: (height - 13) / 2, y2: (height + 13) / 2,
      strokeWidth: 1.8, color: colors.primary.copy({ alpha: 0.48 }) });
  }
  const badgeShape = { cornerRadius: 5 };
  const badgeFill = (dark ? colors.surfaceContainerHigh : colors.surface).copy({ alpha: 0.72 });
  const badgeBorder = dark ? colors.onSurface.copy({ alpha: 0.08 }) : colors.outlineVariant.copy({ alpha: 0.44 });
  const badge = precise
    ? ctx.UI.TextField({ key: key + "-input", value, readOnly: !enabled, singleLine: true, modifier: ctx.Modifier.width(48),
        style: { fontSize: 10.5 }, decoration: { isDense: true, filled: true, fillColor: badgeFill, ...badgeShape,
          borderColor: valid ? badgeBorder : colors.error, contentPadding: { horizontal: 6, vertical: 2 } },
        onValueChange: change })
    : ctx.UI.Box({ paddingHorizontal: 6, paddingVertical: 2, background: badgeFill, backgroundShape: badgeShape,
        modifier: ctx.Modifier.border(0.7, badgeBorder, badgeShape) },
        ctx.UI.Text({ text: value, fontSize: 10.5, fontWeight: "500", color: colors.onSurface }));
  return ctx.UI.Box({ key: key + "-row", fillMaxWidth: true, height, contentAlignment: "end",
    background: dark ? colors.surfaceContainerLowest : colors.surfaceContainerHighest.copy({ alpha: 0.52 }),
    backgroundShape: shape, modifier: ctx.Modifier.alpha(enabled ? 1 : 0.46)
      .border(0.8, colors.outlineVariant.copy({ alpha: dark ? 0.34 : 0.52 }), shape).clip(shape) }, [
    ctx.UI.Canvas({ fillMaxWidth: true, height, commands }),
    ctx.UI.Row({ fillMaxWidth: true, paddingHorizontal: 9, verticalAlignment: "center", spacing: 5 }, [
      ctx.UI.Icon({ name: icon, size: 13.5, tint: colors.onSurfaceVariant }),
      ctx.UI.Text({ text: label, weight: 1, maxLines: 1, overflow: "ellipsis", fontSize: 11.5, fontWeight: "500",
        color: colors.onSurface.copy({ alpha: 0.88 }) }),
      precise ? ctx.UI.Spacer({ width: 48 }) : badge,
    ]),
    // Only the native control's paint is transparent. The field above it keeps its own hit area.
    ...(valid ? [ctx.UI.Slider({ key, enabled, fillMaxWidth: true, height, min, max, modifier: ctx.Modifier.alpha(0),
      value: Math.min(number, max), divisions: (max - min) * 10 ** decimals,
      onValueChange: next => change(next.toFixed(decimals)),
      ...(finish ? { onValueChangeFinished: (next: number) => finish(Math.round(next)) } : {}),
    })] : []),
    ...(precise ? [ctx.UI.Box({ paddingEnd: 9 }, badge)] : []),
  ]);
}

/** Mirrors SettingsSatinControls.dart inside the memory plugin's Compose renderer. */
export function memoryUi(ctx: ComposeDslContext, enabled: boolean) {
  const base = nativeUi(ctx, enabled), colors = ctx.MaterialTheme.colorScheme;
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
  /** Shares the SatinActionTile alignment across switches and library rows. */
  function tile(key: string, leading: ComposeNode, label: string, subtitle: string | undefined,
      trailing: ComposeNode[], action?: () => void, selected = false): ComposeNode {
    const shape = { cornerRadius: 10.5 };
    return ctx.UI.Row({ key, fillMaxWidth: true, paddingHorizontal: 11, paddingVertical: subtitle ? 10 : 8,
      spacing: 8, verticalAlignment: "center", backgroundShape: shape, background: selected ? selectedFill : track,
      modifier: ctx.Modifier.border(0.85, selected ? selectedBorder : outline, shape),
      ...(enabled && action ? { onClick: action } : {}) }, [leading,
      ctx.UI.Column({ weight: 1, spacing: 2 }, [
        ctx.UI.Text({ text: label, fontSize: 12.2, fontWeight: "500", color: selected && !dark ? colors.primary : colors.onSurface,
          maxLines: 2, overflow: "ellipsis" }),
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
      singleLine: lines === 1, minLines: lines, maxLines: lines === 1 ? 1 : Math.max(lines, 12),
      onValueChange: value => { if (enabled) change(value); } });
  }
  /** Edits normalized relationship and memory scores to hundredths. */
  function score(key: string, label: string, value: string, change: (value: string) => void): ComposeNode {
    return memorySlider(ctx, key, label, "Tune", value, change, { min: 0, max: 1, decimals: 2, enabled });
  }
  /** Gives each settings tab an equal slot and a selected pill like SatinSegmentedControl. */
  function tabs(key: string, items: { id: string; label: string }[], current: string, select: (id: string) => void): ComposeNode {
    const shape = { cornerRadius: 10.5 };
    return ctx.UI.Box({ fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 10 },
      ctx.UI.Row({ key, fillMaxWidth: true, padding: 3, spacing: 3, background: track, backgroundShape: shape,
        modifier: ctx.Modifier.border(0.8, outline, shape) }, items.map(({ id, label }) => {
        const selected = current === id, pill = { cornerRadius: 7.8 };
        return ctx.UI.Box({ key: key + ":" + id, weight: 1, paddingHorizontal: 3, paddingVertical: 8, contentAlignment: "center",
          ...(selected ? { background: selectedFill, backgroundShape: pill, modifier: ctx.Modifier.border(0.85, selectedBorder, pill) } : {}),
          ...(enabled ? { onClick: () => select(id) } : {}) }, ctx.UI.Text({ text: label, fontSize: 12, textAlign: "center",
          fontWeight: selected ? "600" : "500", color: selected ? colors.primary : colors.onSurfaceVariant }));
      })));
  }
  /** Matches the SummaryPromptControl modal dividers. */
  function divider(): ComposeNode {
    return ctx.UI.Box({ fillMaxWidth: true, height: 0.85, background: colors.outlineVariant.copy({ alpha: 0.3 }) });
  }
  /** Ports the bounded SatinModalShell and summary editor header/footer without changing the host. */
  function dialog(key: string, title: string, body: ComposeNode, footer: ComposeNode[], close: () => void,
      variant: "compact" | "normal" | "large", onLoad?: () => Promise<void>, height?: number, icon = "HubOutlined"): ComposeNode {
    const shape = { cornerRadius: 20 };
    const width = Math.max(0, Math.min(variant === "compact" ? 420 : 560, base.size.width - 32));
    const boundedHeight = Math.max(0, Math.min(height ?? (variant === "compact" ? 190 : 540), base.size.height - 40));
    return ctx.UI.Dialog({ key, onLoad, closeOnDismissRequest: false, onDismissRequest: () => { if (enabled) close(); },
      containerColor: colors.surface.copy({ alpha: 0 }), properties: { fullscreen: true, usePlatformDefaultWidth: false, dismissOnClickOutside: false } },
      ctx.UI.Surface({ width, height: boundedHeight, color: dark ? colors.surfaceContainerLow : colors.surface, shape,
        modifier: ctx.Modifier.border(1, outline, shape) }, ctx.UI.Column({ fillMaxSize: true }, [
        ctx.UI.Row({ fillMaxWidth: true, paddingStart: 18, paddingEnd: 14, paddingTop: 13, paddingBottom: 11,
          verticalAlignment: "center", spacing: 10 }, [badge(icon, 28),
          ctx.UI.Text({ text: title, weight: 1, fontSize: 15, fontWeight: "700", maxLines: 2, overflow: "ellipsis" }),
          ctx.UI.IconButton({ key: key + "-close", tooltip: text("close"), width: 30, height: 30, enabled,
            contentPadding: { horizontal: 7, vertical: 7 }, onClick: close }, ctx.UI.Icon({ name: "Close", size: 16, tint: colors.onSurfaceVariant })),
        ]), divider(),
        ...(!enabled ? [ctx.UI.LinearProgressIndicator({ fillMaxWidth: true })] : []),
        ctx.UI.Box({ weight: 1, fillMaxWidth: true, paddingVertical: 6 }, body), divider(),
        ctx.UI.FlowRow({ fillMaxWidth: true, paddingHorizontal: 16, paddingTop: 10, paddingBottom: 12,
          horizontalArrangement: "end", spacing: 8, runSpacing: 8 }, footer),
      ])));
  }
  return { ...base, field, decoration, toggle, dialog, section, badge, actionTile: tile, tabs, score };
}
