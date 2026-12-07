import type { ComposeDslContext, ComposeNode } from "../../../../types/v200/compose-dsl";
import { defaultRule, type Rule } from "./model";
import type { Snapshot } from "./service";
import { format, text, type Label } from "./lang.js";

declare function snapshot(includeChats: boolean): Promise<Snapshot>;
declare function saveRule(rule: Rule): Promise<Snapshot>;
declare function removeRule(chatId: string): Promise<void>;
declare function openOriginal(chatId: string): Promise<void>;
declare function cancelChat(chatId: string): Promise<void>;
declare function reconnectChat(chatId: string): Promise<Snapshot>;
interface View { data: Snapshot | null; draft: Rule | null; query: string; busy: boolean; error: string; confirmDelete: boolean }
const statusKey: Record<"queued" | "running" | "completed" | "failed" | "interrupted", Label> = {
  queued: "statusQueued",
  running: "statusRunning",
  completed: "statusCompleted",
  failed: "statusFailed",
  interrupted: "statusInterrupted",
};

/** Renders the independently loaded conversation presentation settings. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const UI = ctx.UI, colors = ctx.MaterialTheme.colorScheme;
  const [view, setView] = ctx.useState<View>("autonomous-reply-settings", { data: null, draft: null, query: "", busy: false, error: "", confirmDelete: false });
  const live = ctx.useRef("autonomous-reply-live", view); live.current = view;
  function update(patch: Partial<View>): void { live.current = { ...live.current, ...patch }; setView(live.current); }
  async function reload(): Promise<void> { const includeChats = true; update({ data: await withContext("main", { includeChats: true }, () => snapshot(includeChats)) }); }
  async function run(action: () => Promise<void>): Promise<void> {
    if (live.current.busy) return;
    update({ busy: true, error: "" });
    try { await action(); } catch (error) { update({ error: error instanceof Error ? error.message : String(error) }); }
    finally { update({ busy: false }); }
  }
  function note(body: string): ComposeNode { return UI.Text({ text: body, style: "bodySmall", color: colors.onSurfaceVariant }); }
  function panel(children: ComposeNode[]): ComposeNode {
    return UI.Card({ fillMaxWidth: true, shape: { cornerRadius: 16 }, containerColor: colors.surfaceContainerLow }, UI.Column({ padding: 16, spacing: 12 }, children));
  }
  const nodes: ComposeNode[] = [];
  if (view.error) nodes.push(UI.Text({ text: view.error, color: colors.error }));
  if (!view.data) nodes.push(note(text("loadingSettings")));
  else if (view.draft) {
    const draft = view.draft;
    function patch(changes: Partial<Rule>): void { if (live.current.draft) update({ draft: { ...live.current.draft, ...changes } }); }
    nodes.push(panel([
      UI.Text({ text: draft.title || text("untitledConversation"), style: "titleLarge" }),
      UI.Row({ verticalAlignment: "center" }, [UI.Text({ text: text("enableSegmentedChat"), weight: 1 }), UI.Switch({ checked: draft.enabled, enabled: !view.busy, onCheckedChange: enabled => patch({ enabled }) })]),
      note(text("segmentedChatHint")),
      note(format("presentationChatIdLine", draft.chatId, draft.originalChatId ?? text("notConnected"))),
      UI.OutlinedTextField({ label: text("presentationPrompt"), value: draft.prompt, fillMaxWidth: true, minLines: 4, enabled: !view.busy, onValueChange: (prompt: string) => patch({ prompt }) }),
      UI.OutlinedTextField({ label: text("charDelayLabel"), value: String(draft.charDelayMs), fillMaxWidth: true, singleLine: true, enabled: !view.busy,
        onValueChange: (value: string) => patch({ charDelayMs: value.trim() ? Number(value) : 0 }) }),
      note(text("segmentDelayHint")),
      UI.Button({ text: text("saveSettings"), enabled: !view.busy, onClick: () => run(async () => {
        const rule = live.current.draft!;
        await withContext("main", { rule }, () => saveRule(rule)); update({ draft: null }); await reload();
      }) }),
      ...(draft.originalChatId ? [UI.Button({ text: text("viewOriginal"), enabled: !view.busy, onClick: () => run(async () => {
        const chatId = draft.chatId; await withContext("main", { chatId }, () => openOriginal(chatId));
      }) })] : []),
      ...(view.data.state.rules.some(rule => rule.chatId === draft.chatId) ? [UI.Button({ text: text("reconnectInternal"), enabled: !view.busy, onClick: () => run(async () => {
        const chatId = draft.chatId;
        await withContext("main", { chatId }, () => reconnectChat(chatId));
        update({ draft: null }); await reload();
      }) }), note(text("reconnectHint")) ] : []),
      UI.TextButton({ text: text("back"), enabled: !view.busy, onClick: () => update({ draft: null, error: "", confirmDelete: false }) }),
      ...(view.data.state.rules.some(rule => rule.chatId === draft.chatId) ? [UI.TextButton({ text: text("removeSettings"), enabled: !view.busy, onClick: () => update({ confirmDelete: true }) })] : []),
    ]));
    if (view.confirmDelete) nodes.push(UI.AlertDialog({ title: text("removeConfirmTitle"), text: text("removeConfirmBody"), confirmText: text("remove"), dismissText: text("cancel"),
      onDismiss: () => update({ confirmDelete: false }), onConfirm: () => run(async () => {
        const chatId = draft.chatId; await withContext("main", { chatId }, () => removeRule(chatId)); update({ draft: null, confirmDelete: false }); await reload();
      }) }));
  } else {
    nodes.push(panel([
      UI.Text({ text: text("introTitle"), style: "headlineSmall" }),
      note(text("introBody")),
      UI.Button({ text: text("refreshStatus"), enabled: !view.busy, onClick: () => run(reload) }),
    ]));
    for (const rule of view.data.state.rules) nodes.push(panel([
      UI.Text({ text: rule.title || text("untitledConversation"), style: "titleMedium" }),
      note(rule.enabled ? text("segmentedOn") : text("segmentedOff")),
      UI.TextButton({ text: text("editSettings"), enabled: !view.busy, onClick: () => update({ draft: { ...rule }, error: "" }) }),
      ...(rule.originalChatId ? [UI.TextButton({ text: text("viewOriginal"), enabled: !view.busy, onClick: () => run(async () => { const chatId = rule.chatId; await withContext("main", { chatId }, () => openOriginal(chatId)); }) })] : []),
      ...(view.data.state.tasks.some(task => task.chatId === rule.chatId && ["queued", "running"].includes(task.status)) ? [UI.Button({ text: text("stopReply"), enabled: !view.busy, onClick: () => run(async () => {
        const chatId = rule.chatId; await withContext("main", { chatId }, () => cancelChat(chatId)); await reload();
      }) })] : []),
    ]));
    nodes.push(UI.Text({ text: text("addConversation"), style: "titleMedium" }));
    nodes.push(UI.OutlinedTextField({ label: text("searchConversations"), value: view.query, fillMaxWidth: true, singleLine: true, onValueChange: (query: string) => update({ query }) }));
    const candidates = view.data.chats.filter(chat => !view.data!.state.rules.some(rule => rule.chatId === chat.id) && `${chat.title} ${chat.id}`.toLowerCase().includes(view.query.toLowerCase()));
    for (const chat of candidates.slice(0, 30)) nodes.push(UI.TextButton({ text: chat.title || text("untitledConversation"), key: chat.id, enabled: !view.busy, onClick: () => update({ draft: defaultRule(chat.id, chat.title) }) }));
    if (!candidates.length) nodes.push(note(text("noCandidates")));
    const tasks = view.data.state.tasks.slice(-12).reverse();
    if (tasks.length) {
      nodes.push(UI.Text({ text: text("recentReplies"), style: "titleMedium" }));
      for (const task of tasks) nodes.push(panel([
        UI.Text({ text: format("taskSummary", text(statusKey[task.status]), task.displayed) }),
        note(task.input.text.slice(0, 120) || text("attachmentMessage")),
        ...(task.error ? [UI.Text({ text: task.error, color: colors.error })] : []),
      ]));
    }
  }
  return UI.Box({ fillMaxSize: true, topBarTitle: UI.Text({ text: text("title") }), onLoad: () => run(reload) },
    UI.LazyColumn({ fillMaxSize: true, padding: 16, spacing: 12 }, nodes));
}
