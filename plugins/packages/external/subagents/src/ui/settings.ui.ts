import type { ComposeDslContext, ComposeNode } from "../../../../../types/v200/compose-dsl.js";
import { Agents } from "../client.js";
import { MAX_ACTIVE_AGENTS, errorText, type AgentSettings, type Capacity } from "../model.js";
import { satinControls } from "./satin.js";
import { text } from "../lang.js";

/** Presents all space-wide subagent preferences on one themed settings page. */
export default function Settings(ctx: ComposeDslContext): ComposeNode {
  const { UI } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const [capacity, setCapacity] = ctx.useState<Capacity | null>("capacity", null);
  const [limitDraft, setLimitDraft] = ctx.useState("limitDraft", "");
  const [settings, setSettings] = ctx.useState<AgentSettings | null>("settings", null);
  const [busy, setBusy] = ctx.useState("busy", false);
  const [error, setError] = ctx.useState("error", "");
  const [waitDraft, setWaitDraft] = ctx.useState<number | null>("waitDraft", null);
  const satin = satinControls(ctx, !busy && settings !== null);

  /** Accepts only whole decimal slot counts supported by the owner. */
  function validLimit(value: string): boolean {
    return /^\d+$/.test(value) && Number(value) >= 1 && Number(value) <= MAX_ACTIVE_AGENTS;
  }
  /** Synchronizes both editors with the owner's confirmed capacity. */
  function showCapacity(current: Capacity): void {
    setCapacity(current);
    setLimitDraft(String(current.limit));
  }
  /** Loads both actual owner snapshots and surfaces host errors. */
  async function refresh(): Promise<void> {
    setBusy(true); setError("");
    try { const [current, preferences] = await Promise.all([Agents.capacity(), Agents.settings()]); showCapacity(current); setSettings(preferences); }
    catch (failure) { setError(errorText(failure)); ctx.reportError(failure); }
    finally { setBusy(false); }
  }
  /** Commits one explicit change before showing it as saved. */
  async function setLimit(value: string): Promise<void> {
    if (busy || capacity === null || !validLimit(value)) return;
    const limit = Number(value);
    if (limit === capacity.limit) { setLimitDraft(String(limit)); return; }
    setBusy(true); setError("");
    try { showCapacity(await Agents.setLimit(limit)); }
    catch (failure) { setError(errorText(failure)); ctx.reportError(failure); }
    finally { setBusy(false); }
  }
  /** Commits the complete behavior snapshot through the retained owner. */
  async function update(patch: Partial<AgentSettings>): Promise<void> {
    if (settings === null) return;
    setBusy(true); setError("");
    try { setSettings(await Agents.setSettings({ ...settings, ...patch })); }
    catch (failure) { setError(errorText(failure)); ctx.reportError(failure); }
    finally { setBusy(false); }
  }

  /** Renders supporting copy at the same scale as the settings tiles. */
  function note(message: string): ComposeNode {
    return UI.Text({ text: message, fontSize: 11.5, color: colors.onSurfaceVariant });
  }

  /** Converts a logarithmic drag position to the same whole-slot value used by the text field. */
  function limitAt(position: number): string {
    return String(Math.round(10 ** position));
  }

  /** Keeps precise input and the preview track bound to the same draft. */
  function limitEditor(current: Capacity): ComposeNode {
    const valid = validLimit(limitDraft);
    const input = {
      key: "subagents.limit", width: 56, singleLine: true, readOnly: busy, keyboardType: "number", imeAction: "done",
      value: limitDraft, onValueChange: setLimitDraft, onSubmitted: setLimit, style: { fontSize: 12 },
      decoration: { isDense: true, filled: true, fillColor: satin.badgeFill, cornerRadius: 6,
        contentPadding: { horizontal: 6, vertical: 4 }, borderColor: valid ? satin.badgeBorder : colors.error,
        focusedBorderColor: valid ? colors.primary : colors.error },
    };
    return satin.scrub("Tune", `${text("concurrencyLabel")}  (1–${MAX_ACTIVE_AGENTS})`, {
      key: "subagents.limit-slider", min: 0, max: Math.log10(MAX_ACTIVE_AGENTS),
      value: Math.log10(valid ? Number(limitDraft) : current.limit),
      onValueChange: position => setLimitDraft(limitAt(position)),
      onValueChangeFinished: position => { void setLimit(limitAt(position)); },
    }, [2, 5, 10, 20, 50, 100, 200, 500].map(Math.log10), UI.TextField(input));
  }

  /** Shows the pending save action in the same header slot as status refresh. */
  function limitAction(): ComposeNode {
    const editing = capacity !== null && limitDraft !== String(capacity.limit);
    const enabled = !busy && (!editing || validLimit(limitDraft));
    const tint = enabled ? colors.primary : colors.onSurfaceVariant.copy({ alpha: 0.46 });
    return UI.TextButton({ height: 30, enabled, contentPadding: { horizontal: 6, vertical: 3 },
      onClick: editing ? () => setLimit(limitDraft) : refresh },
      UI.Row({ spacing: 4, verticalAlignment: "center" }, [
        UI.Icon({ name: editing ? "Check" : "Refresh", size: 14, tint }),
        UI.Text({ text: text(editing ? "saveLimit" : "refreshStatus"), fontSize: 11.5, fontWeight: "600", color: tint }),
      ]));
  }

  /** Previews five-second steps and saves only when the gesture ends. */
  function waitEditor(current: AgentSettings): ComposeNode {
    const seconds = waitDraft ?? current.defaultWaitMs / 1000;
    const shape = { cornerRadius: 5 };
    const badge = UI.Box({ paddingHorizontal: 7, paddingVertical: 3, background: satin.badgeFill, backgroundShape: shape,
      modifier: ctx.Modifier.border(0.7, satin.badgeBorder, shape) },
      UI.Text({ text: `${seconds} ${text("seconds")}`, fontSize: 11, fontWeight: "500", color: colors.onSurface }));
    return satin.scrub("Schedule", text("defaultWait"), {
      key: "subagents.wait-slider", min: 5, max: 30, divisions: 5, value: Math.max(5, seconds),
      onValueChange: next => setWaitDraft(Math.round(next)),
      onValueChangeFinished: async next => {
        const defaultWaitMs = Math.round(next) * 1000;
        if (defaultWaitMs !== current.defaultWaitMs) await update({ defaultWaitMs });
        setWaitDraft(null);
      },
    }, [10, 15, 20, 25], badge);
  }

  ctx.useEffect("load", () => { void refresh(); return () => {}; }, []);
  return UI.ScrollArea({ fillMaxSize: true }, UI.Column({ fillMaxWidth: true, padding: 12, spacing: 10 }, [
    ...(error ? [UI.Text({ text: error, fontSize: 12, color: colors.error })] : []),
    satin.section("AccountTree", text("concurrency"), capacity === null ? [note(text("readStatus"))] : [
      limitEditor(capacity),
      UI.Row({ fillMaxWidth: true, spacing: 6, verticalAlignment: "center" }, [
        UI.Icon({ name: "PlayArrow", size: 14, tint: colors.primary }),
        UI.Text({ weight: 1, fontSize: 11.5, fontWeight: "500", color: colors.onSurface,
          text: `${text("runningSummary")} ${capacity.active}  ·  ${text("available")} ${capacity.available}` }),
      ]),
      note(text("concurrencyHint")),
    ], limitAction()),
    ...(settings === null ? [] : [
      satin.section("Tune", text("taskBehavior"), [
        satin.toggle("AccountTree", text("allowNested"), text("allowNestedHint"), settings.allowNested,
          value => { void update({ allowNested: value }); }),
        waitEditor(settings), note(text("defaultWaitHint")),
      ]),
      satin.section("ChatBubbleOutline", text("chatDisplay"), [
        satin.toggle("ViewList", text("expandPanel"), text("expandPanelHint"), settings.expandPanel,
          value => { void update({ expandPanel: value }); }),
      ]),
    ]),
    note(text("settingsScope")),
  ]));
}
