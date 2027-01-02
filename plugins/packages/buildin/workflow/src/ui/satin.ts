import type { ComposeColor, ComposeDslContext, ComposeNode } from "../../../../../types/v201/compose-dsl";
import type { NodeKind, NodeStatus, RunStatus, WorkflowNode } from "../model";
import { text, type Label } from "../lang";

export const kinds: Record<NodeKind, { icon: string; hint: Label }> = {
  trigger: { icon: "Bolt", hint: "triggerHint" },
  execute: { icon: "Build", hint: "executeHint" },
  condition: { icon: "CallSplit", hint: "conditionHint" },
  logic: { icon: "Layers", hint: "logicHint" },
  extract: { icon: "Functions", hint: "extractHint" },
};

/** Summarizes the configured operation without exposing parameter values. */
export function operation(node: WorkflowNode): string {
  switch (node.type) {
    case "trigger": return text(({ manual: "manual", schedule: "schedule", app_open: "appColdStart", event: "hostEvent" } as const)[node.triggerType]);
    case "execute": return node.jsCode !== null ? "JavaScript" : node.actionType || text("toolRun");
    case "condition": return { EQ: "=", NE: "≠", GT: ">", GTE: "≥", LT: "<", LTE: "≤", CONTAINS: text("contains"),
      NOT_CONTAINS: text("doesNotContain"), IN: text("isOne"), NOT_IN: text("isNotOne") }[node.operator];
    case "logic": return node.operator;
    case "extract": return text(({ JSON: "jsonExtract", REGEX: "regexExtract", SUB: "substring", CONCAT: "concatenate", RANDOM_INT: "randomInteger", RANDOM_STRING: "randomString" } as const)[node.mode]);
  }
}

/** Shares localized status symbols across the graph, history and library. */
export function status(value: RunStatus | NodeStatus) {
  switch (value) {
    case "SUCCESS": case "success": return { label: text("succeeded"), icon: "CheckCircle", color: "tertiary" };
    case "FAILED": case "failed": return { label: text("failed"), icon: "Error", color: "error" };
    case "RUNNING": case "running": return { label: text("running"), icon: "PlayCircle", color: "primary" };
    case "pending": return { label: text("pending"), icon: "Schedule", color: "onSurfaceVariant" };
    case "skipped": return { label: text("skipped"), icon: "SkipNext", color: "onSurfaceVariant" };
    case "CANCELLED": return { label: text("cancelled"), icon: "Close", color: "onSurfaceVariant" };
  }
}

/** Uses the same section, track, selection and field metrics as SettingsSatinControls. */
export function satin(ctx: ComposeDslContext) {
  const { UI, Modifier } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const dark = ctx.Theme.getCurrent().brightness === "dark";
  const surface = dark ? colors.surfaceContainerLow : colors.surface;
  const track = dark ? colors.surfaceContainerLowest : colors.surfaceContainerHighest.copy({ alpha: 0.52 });
  const outline = colors.outlineVariant.copy({ alpha: dark ? 0.34 : 0.52 });
  const selectedFill = colors.primary.copy({ alpha: dark ? 0.14 : 0.075 });
  const selectedBorder = colors.primary.copy({ alpha: dark ? 0.48 : 0.38 });
  const panelFill = colors.surfaceContainerHigh.copy({ alpha: dark ? 0.26 : 0.56 });
  const panelBorder = colors.onSurface.copy({ alpha: dark ? 0.065 : 0.08 });
  const panelShape = { cornerRadius: 14 };
  const panel = { background: panelFill, backgroundShape: panelShape, modifier: Modifier.border(0.9, panelBorder, panelShape) };
  const decoration = { filled: true, fillColor: track, isDense: true, cornerRadius: 11, borderColor: outline,
    focusedBorderColor: colors.primary.copy({ alpha: 0.72 }), contentPadding: { horizontal: 12, vertical: 10 } };

  /** Applies the thin outline and muted track used by Satin action rows. */
  function row(selected = false) {
    const shape = { cornerRadius: 10.5 };
    return { backgroundShape: shape, background: selected ? selectedFill : track,
      modifier: Modifier.border(0.85, selected ? selectedBorder : outline, shape) };
  }

  /** Sizes the icon plate proportionally for headings and list entries. */
  function badge(icon: string, size = 22, color = colors.primary): ComposeNode {
    return UI.Box({ width: size, height: size, contentAlignment: "center", backgroundShape: { cornerRadius: size * 0.29 },
      background: color.copy({ alpha: dark ? 0.16 : 0.11 }) }, UI.Icon({ name: icon, size: size * 0.59, tint: color }));
  }

  /** Aligns a compact heading with optional trailing controls. */
  function heading(icon: string, title: string, actions: ComposeNode[] = []): ComposeNode {
    return UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [badge(icon),
      UI.Text({ text: title, fontSize: 13.5, fontWeight: "700", color: colors.onSurface, weight: 1 }), ...actions]);
  }

  /** Keeps captions legible in both palettes. */
  function hint(value: string, color: ComposeColor = colors.onSurfaceVariant): ComposeNode {
    return UI.Text({ text: value, fontSize: 11.5, color });
  }

  /** Places the entire clickable row behind its optional secondary actions. */
  function tile(key: string, icon: string, title: string, detail: string, click?: () => void, selected = false,
      trailing: ComposeNode[] = []): ComposeNode {
    return UI.Row({ key, fillMaxWidth: true, paddingHorizontal: 10, paddingVertical: 9, spacing: 9,
      verticalAlignment: "center", ...row(selected), ...(click ? { onClick: click } : {}) }, [badge(icon, 27),
      UI.Column({ weight: 1, spacing: 2 }, [
        UI.Text({ text: title, fontSize: 12.5, fontWeight: "600", color: selected ? colors.primary : colors.onSurface,
          maxLines: 2, overflow: "ellipsis" }),
        ...(detail ? [UI.Text({ text: detail, fontSize: 11, maxLines: 3, overflow: "ellipsis", color: colors.onSurfaceVariant })] : []),
      ]), ...trailing,
    ]);
  }

  /** Shares the row hit area between the label and the native mini switch. */
  function toggle(key: string, icon: string, label: string, checked: boolean, change: (next: boolean) => void): ComposeNode {
    return tile(key + ":tile", icon, label, "", () => change(!checked), checked, [
      UI.Switch({ key, checked, width: 36, height: 24, onCheckedChange: change }),
    ]);
  }

  /** Builds a compact native input with a persistent label. */
  function field(key: string, label: string, value: string, change: (value: string) => void, multiline = false, readOnly = false): ComposeNode {
    return UI.TextField({ key, label, value, onValueChange: change, singleLine: !multiline, readOnly,
      minLines: multiline ? 3 : 1, maxLines: multiline ? 9 : 1, fillMaxWidth: true, decoration, style: { fontSize: 13 } });
  }
  return { colors, surface, track, outline, selectedFill, selectedBorder, panel, row, badge, heading, hint, tile, toggle, field };
}
