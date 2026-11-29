import type { ComposeDslContext, ComposeNode } from "../../../../types/compose-dsl";
import { defaultRule, type Rule } from "./model";
import type { Snapshot } from "./service";

declare function snapshot(includeChats: boolean): Promise<Snapshot>;
declare function saveRule(rule: Rule): Promise<Snapshot>;
declare function removeRule(chatId: string): Promise<void>;
declare function openOriginal(chatId: string): Promise<void>;
declare function cancelChat(chatId: string): Promise<void>;
declare function reconnectChat(chatId: string): Promise<Snapshot>;
interface View { data: Snapshot | null; draft: Rule | null; query: string; busy: boolean; error: string; confirmDelete: boolean }
const status = {
  queued: ["等待回复", "Queued"],
  running: ["正在回复", "Replying"],
  completed: ["已完成", "Completed"],
  failed: ["失败", "Failed"],
  interrupted: ["已停止", "Stopped"],
} as const;

/** Renders the independently loaded conversation presentation settings. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const UI = ctx.UI, colors = ctx.MaterialTheme.colorScheme;
  const [locale] = ctx.useState("locale", "zh");
  const en = locale.startsWith("en");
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
  function note(text: string): ComposeNode { return UI.Text({ text, style: "bodySmall", color: colors.onSurfaceVariant }); }
  function panel(children: ComposeNode[]): ComposeNode {
    return UI.Card({ fillMaxWidth: true, shape: { cornerRadius: 16 }, containerColor: colors.surfaceContainerLow }, UI.Column({ padding: 16, spacing: 12 }, children));
  }
  const nodes: ComposeNode[] = [];
  if (view.error) nodes.push(UI.Text({ text: view.error, color: colors.error }));
  if (!view.data) nodes.push(note(en ? "Loading conversation settings…" : "正在加载对话配置…"));
  else if (view.draft) {
    const draft = view.draft;
    function patch(changes: Partial<Rule>): void { if (live.current.draft) update({ draft: { ...live.current.draft, ...changes } }); }
    nodes.push(panel([
      UI.Text({ text: draft.title || (en ? "Untitled conversation" : "未命名对话"), style: "titleLarge" }),
      UI.Row({ verticalAlignment: "center" }, [UI.Text({ text: en ? "Enable segmented chat" : "启用分段对话", weight: 1 }), UI.Switch({ checked: draft.enabled, enabled: !view.busy, onCheckedChange: enabled => patch({ enabled }) })]),
      note(en ? "AI keeps running in the original sub-conversation and decides what to show in the main conversation, in how many segments. Enabling this copies the existing conversation once." : "AI 在原始子对话中正常运行，自主决定向主对话展示哪些内容、分成几段。首次启用会复制已有对话记录。"),
      note(en
        ? `Presentation chat ID: ${draft.chatId}\nInternal execution chat ID: ${draft.originalChatId ?? "Not connected yet"}`
        : `展示对话 ID：${draft.chatId}\n内部执行对话 ID：${draft.originalChatId ?? "尚未连接"}`),
      UI.OutlinedTextField({ label: en ? "Presentation prompt" : "展示提示词", value: draft.prompt, fillMaxWidth: true, minLines: 4, enabled: !view.busy, onValueChange: (prompt: string) => patch({ prompt }) }),
      UI.OutlinedTextField({ label: en ? "Delay per character (0-150 ms)" : "每字延迟（0～150 毫秒）", value: String(draft.charDelayMs), fillMaxWidth: true, singleLine: true, enabled: !view.busy,
        onValueChange: (value: string) => patch({ charDelayMs: value.trim() ? Number(value) : 0 }) }),
      note(en ? "AI can set a per-segment delay of up to 3 seconds. Without one the per-character delay applies; the first segment shows immediately." : "AI 可以为每段单独指定等待时间，最多 3 秒。未指定时使用每字延迟；首段立即展示。"),
      UI.Button({ text: en ? "Save settings" : "保存配置", enabled: !view.busy, onClick: () => run(async () => {
        const rule = live.current.draft!;
        await withContext("main", { rule }, () => saveRule(rule)); update({ draft: null }); await reload();
      }) }),
      ...(draft.originalChatId ? [UI.Button({ text: en ? "View original sub-conversation" : "查看原始子对话", enabled: !view.busy, onClick: () => run(async () => {
        const chatId = draft.chatId; await withContext("main", { chatId }, () => openOriginal(chatId));
      }) })] : []),
      ...(view.data.state.rules.some(rule => rule.chatId === draft.chatId) ? [UI.Button({ text: en ? "Reconnect internal conversation" : "重新连接内部对话", enabled: !view.busy, onClick: () => run(async () => {
        const chatId = draft.chatId;
        await withContext("main", { chatId }, () => reconnectChat(chatId));
        update({ draft: null }); await reload();
      }) }), note(en ? "Reconnecting keeps the old internal records and builds a new internal conversation from the current presentation history; content unique to the old internal conversation is not copied. Use this only when the connection is broken." : "重新连接会保留旧内部记录，并从当前展示历史建立新的内部对话；旧内部独有内容不会复制。仅在连接损坏时使用。") ] : []),
      UI.TextButton({ text: en ? "Back" : "返回", enabled: !view.busy, onClick: () => update({ draft: null, error: "", confirmDelete: false }) }),
      ...(view.data.state.rules.some(rule => rule.chatId === draft.chatId) ? [UI.TextButton({ text: en ? "Remove settings" : "移除配置", enabled: !view.busy, onClick: () => update({ confirmDelete: true }) })] : []),
    ]));
    if (view.confirmDelete) nodes.push(UI.AlertDialog({ title: en ? "Remove segmented chat settings?" : "移除分段对话配置？", text: en ? "The current reply stops. Both the main and the original sub-conversation are kept." : "当前回复会停止。主对话和原始子对话均保留。", confirmText: en ? "Remove" : "移除", dismissText: en ? "Cancel" : "取消",
      onDismiss: () => update({ confirmDelete: false }), onConfirm: () => run(async () => {
        const chatId = draft.chatId; await withContext("main", { chatId }, () => removeRule(chatId)); update({ draft: null, confirmDelete: false }); await reload();
      }) }));
  } else {
    nodes.push(panel([
      UI.Text({ text: en ? "Let AI decide how to reply" : "让 AI 决定如何回复", style: "headlineSmall" }),
      note(en ? "After you pick a conversation, AI organises the user-facing messages and shows them segment by segment. The full model reply, reasoning and tool log stay in the original sub-conversation." : "选择一个对话后，AI 自主组织面向用户的消息，并逐段展示。完整的模型回复、思考和工具记录保留在“原始对话”子对话中。"),
      UI.Button({ text: en ? "Refresh status" : "刷新状态", enabled: !view.busy, onClick: () => run(reload) }),
    ]));
    for (const rule of view.data.state.rules) nodes.push(panel([
      UI.Text({ text: rule.title || (en ? "Untitled conversation" : "未命名对话"), style: "titleMedium" }),
      note(rule.enabled ? (en ? "Segmented chat is on" : "分段对话已启用") : (en ? "Segmented chat is off" : "分段对话已关闭")),
      UI.TextButton({ text: en ? "Edit settings" : "编辑配置", enabled: !view.busy, onClick: () => update({ draft: { ...rule }, error: "" }) }),
      ...(rule.originalChatId ? [UI.TextButton({ text: en ? "View original sub-conversation" : "查看原始子对话", enabled: !view.busy, onClick: () => run(async () => { const chatId = rule.chatId; await withContext("main", { chatId }, () => openOriginal(chatId)); }) })] : []),
      ...(view.data.state.tasks.some(task => task.chatId === rule.chatId && ["queued", "running"].includes(task.status)) ? [UI.Button({ text: en ? "Stop reply" : "停止回复", enabled: !view.busy, onClick: () => run(async () => {
        const chatId = rule.chatId; await withContext("main", { chatId }, () => cancelChat(chatId)); await reload();
      }) })] : []),
    ]));
    nodes.push(UI.Text({ text: en ? "Add conversation" : "添加对话", style: "titleMedium" }));
    nodes.push(UI.OutlinedTextField({ label: en ? "Search conversations" : "搜索对话", value: view.query, fillMaxWidth: true, singleLine: true, onValueChange: (query: string) => update({ query }) }));
    const candidates = view.data.chats.filter(chat => !view.data!.state.rules.some(rule => rule.chatId === chat.id) && `${chat.title} ${chat.id}`.toLowerCase().includes(view.query.toLowerCase()));
    for (const chat of candidates.slice(0, 30)) nodes.push(UI.TextButton({ text: chat.title || (en ? "Untitled conversation" : "未命名对话"), key: chat.id, enabled: !view.busy, onClick: () => update({ draft: defaultRule(chat.id, chat.title) }) }));
    if (!candidates.length) nodes.push(note(en ? "No conversations can be added." : "没有可添加的对话。"));
    const tasks = view.data.state.tasks.slice(-12).reverse();
    if (tasks.length) {
      nodes.push(UI.Text({ text: en ? "Recent replies" : "最近回复", style: "titleMedium" }));
      for (const task of tasks) nodes.push(panel([
        UI.Text({ text: `${status[task.status][en ? 1 : 0]} · ${en ? "shown " + task.displayed + " segments" : "已展示 " + task.displayed + " 段"}` }),
        note(task.input.text.slice(0, 120) || (en ? "Attachment message" : "附件消息")),
        ...(task.error ? [UI.Text({ text: task.error, color: colors.error })] : []),
      ]));
    }
  }
  return UI.Box({ fillMaxSize: true, topBarTitle: UI.Text({ text: en ? "AI Segmented Chat" : "AI 分段对话" }), onLoad: () => run(reload) },
    UI.LazyColumn({ fillMaxSize: true, padding: 16, spacing: 12 }, nodes));
}