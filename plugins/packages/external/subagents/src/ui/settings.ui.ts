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

  /** Keeps precise input and the preview track bound to the same draft. */
  function limitEditor(current: Capacity): ComposeNode {
    const valid = validLimit(limitDraft);
    const input = {
      key: "subagents.limit", width: 48, singleLine: true, readOnly: busy, keyboardType: "number", imeAction: "done",
      value: limitDraft, onValueChange: setLimitDraft, onSubmitted: setLimit, style: { fontSize: 12 },
      decoration: { isDense: true, filled: true, fillColor: satin.badgeFill, cornerRadius: 6,
        contentPadding: { horizontal: 8, vertical: 4 }, borderColor: valid ? satin.badgeBorder : colors.error,
        focusedBorderColor: valid ? colors.primary : colors.error },
    };
    return satin.scrub("subagents.limit-slider", "Tune", `${text("concurrencyLabel")}  (1–${MAX_ACTIVE_AGENTS})`,
      valid ? Number(limitDraft) : current.limit, 1, MAX_ACTIVE_AGENTS, 1,
      next => setLimitDraft(String(next)), next => { void setLimit(String(next)); }, UI.TextField(input));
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
    return satin.scrub("subagents.wait-slider", "Schedule", text("defaultWait"), Math.max(5, seconds), 5, 30, 5,
      setWaitDraft, async next => {
        if (next * 1000 !== current.defaultWaitMs) await update({ defaultWaitMs: next * 1000 });
        setWaitDraft(null);
      }, badge);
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
      satin.section("Settings", "代理协作", [
        satin.toggle("Settings", "代理通信", "同一任务树内可打断发送或等任务结束后自动发送，可能启动新的模型请求。", settings.messages ?? false, messages => void update({ messages })),
        satin.toggle("Settings", "按需继承上下文", "派发时选取父会话消息或补充背景。", settings.context ?? false, context => void update({ context })),
        satin.toggle("Settings", "互查聊天记录", "允许同一任务树内分页读取已保存的对话。", settings.history ?? false, history => void update({ history })),
        satin.toggle("Settings", "团队共享记忆", "同一主会话及其所有子代理可增删改查团队笔记。", settings.memory ?? false, memory => void update({ memory })),
        satin.toggle("Settings", "指定子代理模型", "开启后主代理可在派发每个任务时选择 Operit2 中已配置的模型；未指定时跟随主会话模型。关闭后子代理始终跟随主会话当前模型。", settings.models ?? false, models => void update({ models })),
      ]),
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
