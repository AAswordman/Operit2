import { queuePanel } from "./queue.js";
import type { ComposeDslContext, ComposeNode } from "../../../../../types/v200/compose-dsl.js";
import { Agents } from "../client.js";
import { DEFAULT_WAIT_MS, errorText, isActive, requireText, type Agent } from "../model.js";
import { format, text } from "../lang.js";

/** Owns the selected child's presentation; closing this tab only releases its observers. */
export default function Conversation(ctx: ComposeDslContext): ComposeNode {
  const [input] = ctx.useState<{ parentChatId: string; agentId: string }>("input", { parentChatId: "", agentId: "" });
  const chatId = requireText(input.parentChatId, "parentChatId");
  const selectedId = requireText(input.agentId, "agentId");
  const [agent, setAgent] = ctx.useState<Agent | null>("subagents.detail", null);
  const [message, setMessage] = ctx.useState("subagents.message", "");
  const [expanded, setExpanded] = ctx.useState("subagents.input-expanded", false);
  const [busy, setBusy] = ctx.useState("subagents.busy", false);
  const [waiting, setWaiting] = ctx.useState("subagents.waiting", false);
  const [error, setError] = ctx.useState<string | null>("subagents.error", null);
  const [notice, setNotice] = ctx.useState<string | null>("subagents.notice", null);
  const selectedRef = ctx.useRef<string | null>("subagents.selected", selectedId);
  selectedRef.current = selectedId;

  /** Streams only the chosen task's current execution and cancels the old collector on selection changes. */
  ctx.useEffect("subagents.detail-watch", () => {
    setAgent(null);
    setError(null);
    setMessage("");
    setNotice(null);
    const controller = new AbortController();
    /** Observes only the selected chat's task metadata. */
    void (async () => {
      try {
        for await (const value of Agents.watchDetail(chatId, selectedId, controller.signal)) {
          if (controller.signal.aborted) return;
          setAgent(value);
        }
      } catch (failure) {
        if (!controller.signal.aborted) { setAgent(null); setError(errorText(failure)); ctx.reportError(failure); }
      }
    })();
    /** Releases the detail observer while preserving its task and native execution. */
    return () => { controller.abort(); };
  }, [chatId, selectedId]);

  /** Runs a concrete control action and keeps its actual error visible in the workspace conversation. */
  async function act(operation: () => Promise<void>): Promise<void> {
    setBusy(true);
    setError(null);
    try { await operation(); }
    catch (failure) { setError(errorText(failure)); ctx.reportError(failure); }
    finally { setBusy(false); }
  }

  /** Preserves the selected task's identity while closing its native execution and descendants. */
  async function close(agentId: string): Promise<void> {
    await act(async () => { await Agents.close(chatId, agentId); });
  }

  /** Sends a new instruction only through the owner's explicit interrupt policy. */
  async function send(interrupt: boolean): Promise<void> {
    const target = selectedId;
    await act(async () => {
      await Agents.send(chatId, target, "[用户] " + message, interrupt);
      if (selectedRef.current === target) setMessage("");
    });
  }

  /** Lets the user keep waiting in bounded intervals while other execution controls remain available. */
  async function wait(): Promise<void> {
    const target = selectedId;
    setWaiting(true);
    setNotice(null);
    setError(null);
    try {
      const result = await Agents.wait(chatId, [target], DEFAULT_WAIT_MS);
      if (selectedRef.current === target) setNotice(result.timed_out ? text("waitNotice") : text("waitEnded"));
    } catch (failure) {
      if (selectedRef.current === target) { setError(errorText(failure)); ctx.reportError(failure); }
    } finally { setWaiting(false); }
  }

  const editable = agent !== null && agent.status !== "closed" && agent.status !== "closing";
  const active = agent !== null && isActive(agent.status);
  const canSend = editable && !busy && message.trim() !== "";
  const sendLabel = busy ? text("processing") : !editable ? (agent === null ? text("reading") : text(agent.status)) : active ? text("interruptSend") : text("sendNew");
  return ctx.UI.Column({ key: "subagents.conversation", fillMaxWidth: true, fillMaxHeight: true, padding: 12, spacing: 8 }, [
    ctx.UI.Text({ text: agent === null ? text("conversationTitle") : agent.name, style: "titleMedium", maxLines: 1, overflow: "ellipsis" }),
    ...(agent === null ? [ctx.UI.Text({ text: text("readingDetail") })] : [
      ctx.UI.Text({ text: text(agent.status) + " · " + format("turn", agent.runNumber), style: "labelMedium" }),
      ctx.UI.AiChat({ key: "subagents.execution", chatId: agent.chatId, showInput: false, weight: 1, fillMaxWidth: true }),
      ...(agent.error === null ? [] : [ctx.UI.Text({ text: agent.error, color: ctx.MaterialTheme.colorScheme.error })]),
    ]),
    ...queuePanel(ctx,selectedId),
    ...(notice === null ? [] : [ctx.UI.Text({ key: "subagents.notice", text: notice, style: "bodySmall" })]),
    ...(error === null ? [] : [ctx.UI.Text({ text: error, style: "bodySmall", color: ctx.MaterialTheme.colorScheme.error })]),
    ctx.UI.Card({ key: "subagents.input-surface", fillMaxWidth: true, containerColor: "surfaceContainer", themeSurface: "card", shape: { cornerRadius: 22 }, elevation: 0 },
      ctx.UI.Column({ fillMaxWidth: true, padding: { start: 12, top: 14, end: 12, bottom: 8 }, spacing: 8 }, [
        ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "topStart" }, [
          ctx.UI.TextField({ key: "subagents.followup", weight: 1, placeholder: editable ? text("followup") : sendLabel,
            value: message, onValueChange: setMessage, minLines: expanded ? 5 : 1, maxLines: expanded ? 12 : 6,
            readOnly: busy || !editable, style: { fontSize: 14 },
            decoration: { borderless: true, filled: false, contentPadding: { start: 16, top: 10, end: 8, bottom: 8 }, hintStyle: { color: "onSurfaceVariant" } } }),
          ctx.UI.IconButton({ key: "subagents.input-expand", width: 32, height: 32,
            content: ctx.UI.Icon({ name: expanded ? "fullscreenExit" : "fullscreen", size: 18, tint: "onSurfaceVariant" }),
            tooltip: expanded ? text("collapseInput") : text("expandInput"),
            onClick: () => { setExpanded(!expanded); } }),
        ]),
        ctx.UI.Row({ key: "subagents.input-actions", fillMaxWidth: true, spacing: 4, verticalAlignment: "center" }, [
          ctx.UI.IconButton({ key: "subagents.wait", width: 32, height: 32,
            content: ctx.UI.Icon({ name: "hourglassEmpty", size: 18 }),
            tooltip: waiting ? text("waiting") : text("waitSeconds"), enabled: !waiting && active, onClick: wait }),
          ctx.UI.IconButton({ key: "subagents.close", width: 32, height: 32,
            content: ctx.UI.Icon({ name: "close", size: 18 }),
            tooltip: text("close"), enabled: editable && !busy,
            onClick: () => close(selectedId) }),
          ctx.UI.Text({ key: "subagents.send-label", text: sendLabel, style: "labelMedium", color: "onSurfaceVariant", weight: 1, maxLines: 1, overflow: "ellipsis" }),
          ctx.UI.Tooltip({ message: active ? text("interruptHint") : text("sendHint") },
            ctx.UI.FilledIconButton({ key: active ? "subagents.interrupt" : "subagents.send", width: 40, height: 40,
              content: ctx.UI.Icon({ name: "arrowUpward", size: 20 }), shape: { cornerRadius: 20 }, enabled: canSend,
              onClick: () => send(active) })),
        ]),
      ])),
  ]);
}
