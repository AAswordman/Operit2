import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { Request, RequestOutput } from "./model";
import { format, text } from "./lang.js";
import { InputError, memoryHint } from "./ui-feedback";
import type { MemoryFailure } from "./memory-jobs/failures";
import { satinControls } from "./ui-satin";
import { readCharacterImport, readImportSource } from "./import-source";
import type { CharacterFormat, DomainInput } from "./api";

/** Calls the sole main-runtime service; UI runtimes never own persistence. */
export async function uiRequest<R extends Request>(input: R): Promise<RequestOutput<R>> {
  const result = await ToolPkg.ipc.call<R, RequestOutput<R> | MemoryFailure>("character-memory.request", input, { targetRuntime: "main" });
  if (result !== null && typeof result === "object" && "memoryIssue" in result) {
    throw new InputError(memoryHint(result.memoryIssue, "actionFailed"));
  }
  return result;
}

/** Keeps asynchronous callbacks on the current state instead of a captured render. */
export function uiState<T extends object>(ctx: ComposeDslContext, key: string, initial: T) {
  const [state, setState] = ctx.useState<T>(key, initial);
  const live = ctx.useRef(key + ":live", state); live.current = state;
  /** Publishes one immutable patch while preserving changes made by other callbacks. */
  function update(patch: Partial<T>): void { live.current = { ...live.current, ...patch }; setState(live.current); }
  return { state, live, update };
}

/** Reads one selected JSON document or character PNG through the same VFS import boundary. */
export async function readUiImport(ctx: ComposeDslContext, format?: CharacterFormat): Promise<DomainInput<"character.import"> | null> {
  const result = await ctx.openFilePicker({ picker: "document", allowMultiple: false, mimeTypes: format === undefined ? ["application/json"] : ["application/json", "image/png"] });
  if (result.cancelled) return null;
  if (result.files.length !== 1) throw new InputError(text("importFileFailed"));
  const source = { kind: "file" as const, path: result.files[0].path };
  return format === undefined ? { format: "operit", content: await readImportSource(source) } : readCharacterImport(source, format);
}

/** Validates numeric drafts only on submission so incomplete input remains editable. */
export function uiNumber(value: string, label: string, min: number, max = Infinity, integer = false): number {
  const number = Number(value);
  if (value.trim() === "" || !Number.isFinite(number) || number < min || number > max || integer && !Number.isInteger(number)) throw new InputError(format("invalidNumber", label));
  return number;
}

/** Converts a date-only draft into an inclusive local-day boundary. */
export function uiDate(value: string, end: boolean): number | null {
  if (value === "") return null;
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) throw new InputError(text("invalidDate"));
  const [year, month, day] = value.split("-").map(Number), date = new Date(year, month - 1, day);
  if (date.getFullYear() !== year || date.getMonth() !== month - 1 || date.getDate() !== day || date.getTime() < 0) throw new InputError(text("invalidDate"));
  if (end) { date.setDate(date.getDate() + 1); return date.getTime() - 1; }
  return date.getTime();
}

/** Builds shared Material controls with wrapping actions and bounded lazy bodies. */
export function nativeUi(ctx: ComposeDslContext, enabled = true) {
  const colors = ctx.MaterialTheme.colorScheme;
  const satin = satinControls(ctx, enabled);
  const { surface, divider, badge, outline } = satin;
  const [size, setSize] = ctx.useState("character-ui-size", { width: 0, height: 0 });
  const dialogWidth = Math.max(0, Math.min(560, size.width - 32));
  const measure = ctx.Modifier.onSizeChanged(value => { if (value.width !== size.width || value.height !== size.height) setSize(value); });
  /** Creates readable text in the current Material palette. */
  function bodyLabel(value: string, title = false, key?: string): ComposeNode { return ctx.UI.Text({ key, text: value, fontSize: title ? 13.5 : 12, fontWeight: title ? "600" : "400", color: title ? colors.onSurface : colors.onSurfaceVariant }); }
  /** Creates a stable keyed action with an explicit busy state. */
  function button(key: string, label: string, action: () => unknown, active = true): ComposeNode {
    return ctx.UI.TextButton({ key, height: 38, text: label, enabled: enabled && active, onClick: action as () => Promise<void> });
  }
  /** Matches the original filled submit control in modal footers. */
  function primary(key: string, label: string, action: () => unknown, active = true): ComposeNode {
    return ctx.UI.Button({ key, height: 38, text: label, enabled: enabled && active, onClick: action as () => Promise<void> });
  }
  /** Preserves the original compact icon-only entry and its accessible tooltip. */
  function iconButton(key: string, label: string, name: string, action: () => unknown, active = true): ComposeNode {
    return ctx.UI.IconButton({ key, tooltip: label, width: 32, height: 32, enabled: enabled && active, contentPadding: { horizontal: 6, vertical: 6 }, onClick: action as () => Promise<void> }, ctx.UI.Icon({ name, size: 18, tint: colors.onSurfaceVariant }));
  }
  /** Keeps the original section action labels, icons and compact typography. */
  function sectionAction(key: string, label: string, name: string, action: () => unknown, active = true): ComposeNode {
    return ctx.UI.TextButton({ key, height: 32, enabled: enabled && active, contentPadding: { horizontal: 8, vertical: 4 }, onClick: action as () => Promise<void> }, ctx.UI.Row({ spacing: 5, verticalAlignment: "center" }, [...(name === "" ? [] : [ctx.UI.Icon({ name, size: 16, tint: colors.primary })]), ctx.UI.Text({ text: label, fontSize: 12, fontWeight: "600", color: colors.primary })]));
  }
  /** Wraps action controls at narrow phone widths instead of shrinking labels. */
  function actions(children: ComposeNode[]): ComposeNode { return ctx.UI.FlowRow({ fillMaxWidth: true, spacing: 4, runSpacing: 4 }, children); }
  /** Gives every lazy row a stable identity and keeps outlined fields inside the clip. */
  function list(key: string, children: ComposeNode[]): ComposeNode {
    return ctx.UI.LazyColumn({ key, weight: 1, fillMaxWidth: true }, children.map((child, index) => ctx.UI.Box({ key: key + ":" + String(child.props?.key ?? index), fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 6 }, child)));
  }
  /** Groups a title, descriptive content and wrapping controls in one native surface. */
  function card(key: string, title: string, description: string, controls: ComposeNode[], onClick?: () => void, avatar?: string | null): ComposeNode {
    return ctx.UI.Surface({ key, fillMaxWidth: true, color: colors.surfaceContainer, shape: { cornerRadius: 16 } }, ctx.UI.Column({ fillMaxWidth: true, padding: 16, spacing: 8 }, [
      ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 12, ...(enabled && onClick ? { onClick } : {}) }, [
        ...(avatar ? [ctx.UI.Image({ uri: avatar, width: 44, height: 44, contentScale: "crop", modifier: ctx.Modifier.clip({ cornerRadius: 12 }) })] : []),
        ctx.UI.Column({ weight: 1, spacing: 4 }, [bodyLabel(title, true), ...(description === "" ? [] : [bodyLabel(description)])]),
      ]), actions(controls),
    ]));
  }
  /** Uses the existing native popup host for compact toolbar menus. */
  function menu(key: string, label: string, name: string, entries: readonly { key: string; label: string; name: string; action: () => unknown; enabled?: boolean }[], iconOnly = false): ComposeNode {
    return ctx.UI.MenuAnchor({ key, tooltip: label, itemHeight: 40, items: entries.map(entry => ({ enabled: enabled && entry.enabled !== false })), anchor: ctx.UI.Row({ height: 32, paddingHorizontal: iconOnly ? 6 : 8, spacing: 7, verticalAlignment: "center" }, [ctx.UI.Icon({ name, size: 16, tint: colors.primary }), ...(iconOnly ? [] : [ctx.UI.Text({ text: label, fontSize: 12, fontWeight: "600", color: colors.primary }), ctx.UI.Icon({ name: "ArrowDropDown", size: 16, tint: colors.primary })])]), onSelect: async index => { const entry = entries[index]; if (enabled && entry !== undefined && entry.enabled !== false) await entry.action(); } }, entries.map(entry => ctx.UI.Row({ key: entry.key, spacing: 10, verticalAlignment: "center" }, [ctx.UI.Icon({ name: entry.name, size: 20 }), ctx.UI.Text({ text: entry.label, fontSize: 13 })])));
  }
  /** Preserves select controls as dropdowns, including their original option order. */
  function choose(key: string, label: string, selected: string, options: readonly { id: string; label: string }[], change: (id: string) => void | Promise<void>, compact = false): ComposeNode {
    if (compact) return ctx.UI.MenuAnchor({ key, tooltip: label, items: options.map(() => ({ enabled })), anchor: ctx.UI.Row({ height: 32, paddingHorizontal: 10, spacing: 8, verticalAlignment: "center", modifier: ctx.Modifier.border(1, colors.outlineVariant, { cornerRadius: 8 }) }, [ctx.UI.Icon({ name: "FolderOutlined", size: 16 }), ctx.UI.Text({ text: options.find(option => option.id === selected)!.label, fontSize: 13 }), ctx.UI.Icon({ name: "KeyboardArrowDown", size: 16 })]), onSelect: index => { if (enabled && options[index] !== undefined) return change(options[index].id); } }, options.map(option => ctx.UI.Text({ text: option.label, fontSize: 13 })) );
    return ctx.UI.Box({ key: key + "-box", fillMaxWidth: true, paddingTop: 8, paddingBottom: 8 }, ctx.UI.DropdownMenu({ key, label, text: options.find(option => option.id === selected)?.label ?? selected, enabled, fillMaxWidth: true, onClick: index => { if (enabled && options[index] !== undefined) return change(options[index].id); } }, options.map(option => ctx.UI.Text({ text: option.label, paddingVertical: 8 }))));
  }
  /** Ports the bounded SatinModalShell and summary editor header/footer without changing the host. */
  function dialog(key: string, title: string, body: ComposeNode, footer: ComposeNode[], close: () => void,
      variant: "compact" | "normal" | "large", onLoad?: () => Promise<void>, height?: number, icon = "HubOutlined"): ComposeNode {
    const shape = { cornerRadius: 20 };
    const width = variant === "compact" ? Math.min(420, dialogWidth) : dialogWidth;
    const boundedHeight = Math.max(0, Math.min(height ?? (variant === "compact" ? 190 : 540), size.height - 40));
    return ctx.UI.Dialog({ key, onLoad, closeOnDismissRequest: false, onDismissRequest: () => { if (enabled) close(); },
      containerColor: colors.surface.copy({ alpha: 0 }), properties: { fullscreen: true, usePlatformDefaultWidth: false, dismissOnClickOutside: false } },
      ctx.UI.Surface({ width, height: boundedHeight, color: surface, shape,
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
  return { ...satin, primary, menu, size, measure, choose, dialog, dialogWidth, text: bodyLabel, button, iconButton,
    sectionAction, actions, list, card };
}
