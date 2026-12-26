import type { ComposeDslContext, ComposeNode } from "../../../../../types/v200/compose-dsl.js";
import { Agents } from "../client.js";
import { MAX_ACTIVE_AGENTS, errorText, type AgentSettings, type Capacity } from "../model.js";
import { text } from "../lang.js";

/** Presents all space-wide subagent preferences on one themed settings page. */
export default function Settings(ctx: ComposeDslContext): ComposeNode {
  const colors = ctx.MaterialTheme.colorScheme;
  const [capacity, setCapacity] = ctx.useState<Capacity | null>("capacity", null);
  const [settings, setSettings] = ctx.useState<AgentSettings | null>("settings", null);
  const [busy, setBusy] = ctx.useState("busy", false);
  const [error, setError] = ctx.useState("error", "");
  /** Loads both actual owner snapshots and surfaces host errors. */
  async function refresh(): Promise<void> {
    setBusy(true); setError("");
    try { const [current, preferences] = await Promise.all([Agents.capacity(), Agents.settings()]); setCapacity(current); setSettings(preferences); }
    catch (failure) { setError(errorText(failure)); ctx.reportError(failure); }
    finally { setBusy(false); }
  }
  /** Commits one explicit change before showing it as saved. */
  async function setLimit(limit: number): Promise<void> {
    setBusy(true); setError("");
    try { setCapacity(await Agents.setLimit(limit)); }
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
  /** Renders a compact themed section matching other plugin settings. */
  function card(icon: string, title: string, children: ComposeNode[]): ComposeNode {
    return ctx.UI.Card({ fillMaxWidth: true, containerColor: colors.surfaceContainerLow, shape: { cornerRadius: 16 } },
      ctx.UI.Column({ fillMaxWidth: true, padding: 16, spacing: 12 }, [
        ctx.UI.Row({ spacing: 12, verticalAlignment: "center" }, [ctx.UI.Icon({ name: icon, size: 22, tint: colors.primary }), ctx.UI.Text({ text: title, style: "titleMedium" })]), ...children,
      ]));
  }
  /** Renders supporting text using the active theme. */
  function description(text: string): ComposeNode { return ctx.UI.Text({ text, style: "bodyMedium", color: colors.onSurfaceVariant }); }
  /** Renders a setting with its explanation and switch on the same row. */
  function toggle(title: string, text: string, checked: boolean, onChange: (value: boolean) => void): ComposeNode {
    return ctx.UI.Row({ fillMaxWidth: true, spacing: 16, verticalAlignment: "center" }, [
      ctx.UI.Column({ weight: 1, spacing: 4 }, [ctx.UI.Text({ text: title, style: "titleSmall" }), description(text)]),
      ctx.UI.Switch({ checked, enabled: !busy && settings !== null, onCheckedChange: onChange }),
    ]);
  }
  ctx.useEffect("load", () => { void refresh(); return () => {}; }, []);
  return ctx.UI.ScrollArea({ fillMaxSize: true }, ctx.UI.Column({ fillMaxWidth: true, padding: 20, spacing: 16 }, [
    ctx.UI.Text({ text: text("title"), style: "headlineSmall" }),
    description(text("settingsScope")),
    card("Settings", "代理协作", [
      toggle("代理通信", "同一任务树内可打断发送或等任务结束后自动发送，可能启动新的模型请求。", !!settings?.messages, messages => void update({ messages })),
      toggle("按需继承上下文", "派发时选取父会话消息或补充背景。", !!settings?.context, context => void update({ context })),
      toggle("互查聊天记录", "允许同一任务树内分页读取已保存的对话。", !!settings?.history, history => void update({ history })),
      toggle("团队共享记忆", "同一主会话及其所有子代理可增删改查团队笔记。", !!settings?.memory, memory => void update({ memory })),
      toggle("指定子代理模型", "开启后主代理可在派发每个任务时选择 Operit2 中已配置的模型；未指定时跟随主会话模型。关闭后子代理始终跟随主会话当前模型。", !!settings?.models, models => void update({ models })),
    ]),
    card("AccountTree", text("concurrency"), [
      ctx.UI.Text({ text: text("concurrencyLabel"), style: "titleSmall" }),
      description(text("concurrencyHint")),
      ctx.UI.Row({ fillMaxWidth: true, spacing: 12, verticalAlignment: "center" }, [
        ctx.UI.Button({ text: "−", enabled: !busy && capacity !== null && capacity.limit > 1, onClick: () => { if (capacity !== null) void setLimit(capacity.limit - 1); } }),
        ctx.UI.Text({ text: capacity === null ? "…" : `${capacity.limit} / ${MAX_ACTIVE_AGENTS}`, style: "titleMedium" }),
        ctx.UI.Button({ text: "+", enabled: !busy && capacity !== null && capacity.limit < MAX_ACTIVE_AGENTS, onClick: () => { if (capacity !== null) void setLimit(capacity.limit + 1); } }),
      ]),
      description(capacity === null ? text("readStatus") : `${text("runningSummary")} ${capacity.active} · ${text("available")} ${capacity.available}`),
      ctx.UI.TextButton({ text: text("refreshStatus"), enabled: !busy, onClick: refresh }),
    ]),
    card("Settings", text("taskBehavior"), [
      toggle(text("allowNested"), text("allowNestedHint"), settings?.allowNested ?? true, value => { void update({ allowNested: value }); }),
      ctx.UI.Text({ text: text("defaultWait"), style: "titleSmall" }),
      description(text("defaultWaitHint")),
      ctx.UI.Row({ spacing: 12, verticalAlignment: "center" }, [
        ctx.UI.Button({ text: "−", enabled: !busy && settings !== null && settings.defaultWaitMs > 5000, onClick: () => { if (settings !== null) void update({ defaultWaitMs: Math.max(5000, settings.defaultWaitMs - 5000) }); } }),
        ctx.UI.Text({ text: settings === null ? "…" : `${settings.defaultWaitMs / 1000} ${text("seconds")}`, style: "titleMedium" }),
        ctx.UI.Button({ text: "+", enabled: !busy && settings !== null && settings.defaultWaitMs < 30000, onClick: () => { if (settings !== null) void update({ defaultWaitMs: Math.min(30000, settings.defaultWaitMs + 5000) }); } }),
      ]),
    ]),
    card("ViewList", text("chatDisplay"), [
      toggle(text("expandPanel"), text("expandPanelHint"), settings?.expandPanel ?? false, value => { void update({ expandPanel: value }); }),
    ]),
    ...(error ? [ctx.UI.Text({ text: error, color: colors.error })] : []),
  ]));
}
