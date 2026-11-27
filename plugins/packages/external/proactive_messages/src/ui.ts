import type { ComposeDslContext, ComposeNode } from "../../../../types/compose-dsl";
import { defaultRule, pending, type Rule } from "./model";
import type { Snapshot } from "./service";

declare function snapshot(includeChats: boolean): Promise<Snapshot>;
declare function saveRule(rule: Rule): Promise<Snapshot>;
declare function removeRule(chatId: string): Promise<void>;
declare function prepare(): Promise<void>;
declare function setForeground(value: boolean): Promise<void>;

type Page = "home" | "picker" | "rules" | "editor" | "activity";
type NumericField = "intervalMinutes" | "randomMinutes" | "probability" | "prepareCount";
interface View {
  page: Page;
  snapshot: Snapshot | null;
  query: string;
  offset: number;
  draft: Rule | null;
  numeric: Partial<Record<NumericField, string>>;
  busy: boolean;
  error: string;
  confirmDelete: boolean;
  advanced: boolean;
}
/** Selects user-facing text using the host locale; the Chinese entry keeps the original wording. */
function t(zh: string, en: string): string { return getLang().startsWith("zh") ? zh : en; }
function titles(): Record<Page, string> {
  return {
    home: t("AI 主动消息", "AI Proactive Messages"),
    picker: t("选择对话", "Choose a chat"),
    rules: t("对话规则", "Chat rules"),
    editor: t("编辑规则", "Edit rule"),
    activity: t("发送计划与记录", "Schedule and history"),
  };
}
function labels(): Record<string, string> {
  return {
    preparing: t("正在准备", "Preparing"),
    ready: t("待准备", "Ready to prepare"),
    scheduling: t("正在准备并预约", "Preparing and scheduling"),
    scheduled: t("系统已预约", "Scheduled by the system"),
    delivering: t("正在发送", "Sending"),
    delivered: t("已写入对话", "Written to chat"),
    skipped: t("已跳过", "Skipped"),
    failed: t("失败", "Failed"),
    cancelled: t("已撤销", "Cancelled"),
    invalidated: t("上下文已变化", "Context changed"),
  };
}
const pageSize = 6;

function planTime(timestamp: number): string {
  const date = new Date(timestamp);
  const today = new Date();
  const day = date.toDateString() === today.toDateString()
    ? t("今天", "Today")
    : t(`${date.getMonth() + 1}月${date.getDate()}日`, `${date.getMonth() + 1}/${date.getDate()}`);
  return `${day} ${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

export default function screen(ctx: ComposeDslContext): ComposeNode {
  const UI = ctx.UI;
  const colors = ctx.MaterialTheme.colorScheme;
  const [view, setView] = ctx.useState<View>("proactive-workspace", {
    page: "home", snapshot: null, query: "", offset: 0, draft: null, numeric: {}, busy: false, error: "", confirmDelete: false, advanced: false,
  });
  const live = ctx.useRef("proactive-live", view);
  live.current = view;
  function update(patch: Partial<View>): void {
    live.current = { ...live.current, ...patch };
    setView(live.current);
  }
  async function run(action: () => Promise<void>): Promise<void> {
    if (live.current.busy) return;
    update({ busy: true, error: "" });
    try { await action(); }
    catch (error) { update({ error: String(error) }); }
    finally { update({ busy: false }); }
  }
  async function reload(includeChats = false): Promise<void> {
    update({ snapshot: await withContext("main", { includeChats }, () => snapshot(includeChats)) });
  }
  function go(page: Page): void { update({ page, error: "", confirmDelete: false }); }
  function edit(rule: Rule): void { update({ page: "editor", draft: { ...rule }, numeric: {}, error: "", advanced: false }); }
  function patchDraft(changes: Partial<Rule>): void {
    if (live.current.draft) update({ draft: { ...live.current.draft, ...changes } });
  }
  function note(text: string): ComposeNode {
    return UI.Text({ text, style: "bodySmall", color: colors.onSurfaceVariant });
  }
  function panel(children: ComposeNode[], highlight = false): ComposeNode {
    return UI.Card({ fillMaxWidth: true, shape: { cornerRadius: 20 }, elevation: 0,
      containerColor: highlight ? colors.primaryContainer : colors.surfaceContainerLow },
    UI.Column({ fillMaxWidth: true, padding: highlight ? 22 : 16, spacing: 12 }, children));
  }
  function entry(key: string, icon: string, title: string, detail: string, open: () => void): ComposeNode {
    return UI.Surface({ key, fillMaxWidth: true, shape: { cornerRadius: 14 }, containerColor: colors.surfaceContainerLow,
      onClick: () => { if (!live.current.busy) open(); } },
    UI.Row({ padding: 16, spacing: 14, verticalAlignment: "center" }, [
      UI.Icon({ name: icon, size: 22, tint: colors.primary }),
      UI.Column({ weight: 1, spacing: 3 }, [UI.Text({ text: title, style: "titleMedium", maxLines: 2, overflow: "ellipsis" }), ...(detail ? [note(detail)] : [])]),
      UI.Icon({ name: "chevronRight", size: 18, tint: colors.onSurfaceVariant }),
    ]));
  }
  function field(label: string, value: string, onValueChange: (value: string) => void, lines = 1): ComposeNode {
    return UI.OutlinedTextField({ key: label, label, value, fillMaxWidth: true, enabled: !view.busy,
      singleLine: lines === 1, minLines: lines, onValueChange });
  }
  function numericField(title: string, key: NumericField): ComposeNode {
    return field(title, view.numeric[key] ?? String(view.draft![key]), value => {
      update({ numeric: { ...live.current.numeric, [key]: value } });
      patchDraft({ [key]: value.trim() ? Number(value) : NaN });
    });
  }

  const headings = titles();
  const statusLabels = labels();
  const data = view.snapshot;
  const rules = data?.state.rules ?? [];
  const jobs = data?.state.jobs ?? [];
  const draft = view.draft;
  const existing = rules.some(rule => rule.chatId === draft?.chatId);
  const nodes: ComposeNode[] = [];
  if (view.page !== "home") {
    const back = view.page === "editor" ? (existing ? "rules" : "picker") : "home";
    nodes.push(UI.Row({ verticalAlignment: "center", spacing: 8 }, [
      UI.Text({ weight: 1, text: view.page === "editor" && !existing ? t("新建规则", "New rule") : headings[view.page], style: "titleLarge" }),
      UI.TextButton({ text: view.page === "editor" ? t("取消", "Cancel") : t("返回概览", "Back to overview"), enabled: !view.busy, onClick: () => go(back) }),
    ]));
  }
  if (view.error) nodes.push(UI.Text({ text: view.error, color: colors.error }));
  if (!data) {
    if (view.error) nodes.push(UI.Button({ text: t("重试", "Retry"), enabled: !view.busy, onClick: () => run(loadHome) }));
    else nodes.push(note(t("正在读取主动消息设置…", "Reading proactive message settings…")));
  } else if (view.page === "home") {
    const enabled = rules.filter(rule => rule.enabled).length;
    const upcoming = jobs.filter(job => job.status === "scheduled" && job.dueAt > Date.now()).sort((first, second) => first.dueAt - second.dueAt)[0];
    const waiting = jobs.filter(pending).length;
    nodes.push(panel([
      UI.Row({ spacing: 8, verticalAlignment: "center" }, [UI.Icon({ name: "schedule", size: 18, tint: colors.onPrimaryContainer }),
        UI.Text({ text: upcoming ? t("下次发送", "Next send") : t("主动消息", "Proactive messages"), style: "labelLarge", color: colors.onPrimaryContainer })]),
      UI.Text({ text: upcoming ? planTime(upcoming.dueAt) : enabled ? t("等待安排", "Waiting to be scheduled") : rules.length ? t("所有规则已关闭", "All rules are off") : t("添加第一个对话", "Add your first chat"), style: "headlineMedium", color: colors.onPrimaryContainer }),
      UI.Text({ text: upcoming ? t(`发往「${upcoming.title || upcoming.chatId}」`, `To "${upcoming.title || upcoming.chatId}"`) : enabled ? t("准备好消息后，这里会显示发送时间。", "Once a message is ready, the send time appears here.") : rules.length ? t("在对话规则中开启后，AI 会按设定准备消息。", "Turn on a chat rule and the AI prepares messages as configured.") : t("设定发送节奏，让 AI 主动联系你。", "Set a rhythm and let the AI reach out to you."), style: "bodyMedium", color: colors.onPrimaryContainer, maxLines: 2, overflow: "ellipsis" }),
      UI.Button({ text: rules.length >= 8 ? t("已达 8 个对话上限", "Limit of 8 chats reached") : t("添加对话", "Add chat"), enabled: !view.busy && rules.length < 8, onClick: () => run(async () => {
        await reload(true);
        update({ page: "picker", query: "", offset: 0 });
      }) }),
    ], true),
    entry("rules", "tune", headings.rules, t(`${rules.length} 个对话 · ${enabled} 个已开启`, `${rules.length} chats · ${enabled} on`), () => go("rules")),
    entry("activity", "history", headings.activity, waiting ? t(`${waiting} 条待处理计划`, `${waiting} pending plans`) : t("暂无待处理计划", "No pending plans"), () => go("activity")));
  } else if (view.page === "picker") {
    const available = data.chats.filter(chat => !rules.some(rule => rule.chatId === chat.id));
    const query = view.query.trim().toLowerCase();
    const matches = available.filter(chat => (chat.title || chat.id).toLowerCase().includes(query));
    nodes.push(field(t("搜索对话", "Search chats"), view.query, value => update({ query: value, offset: 0 })));
    const rows: ComposeNode[] = [];
    for (const chat of matches.slice(view.offset, view.offset + pageSize)) {
      if (rows.length) rows.push(UI.HorizontalDivider({ color: colors.outlineVariant, thickness: 1 }));
      rows.push(UI.Surface({ key: chat.id, containerColor: colors.surface, onClick: () => edit(defaultRule(chat.id, chat.title)) },
        UI.Row({ fillMaxWidth: true, paddingVertical: 14, spacing: 12, verticalAlignment: "center" }, [
          UI.Icon({ name: "chatBubbleOutline", size: 18, tint: colors.onSurfaceVariant }),
          UI.Text({ text: chat.title || chat.id, weight: 1, style: "bodyLarge", maxLines: 2, overflow: "ellipsis" }),
          UI.Icon({ name: "chevronRight", size: 16, tint: colors.onSurfaceVariant }),
        ])));
    }
    if (rows.length) nodes.push(UI.Column({ fillMaxWidth: true }, rows));
    if (!matches.length) nodes.push(note(!data.chats.length ? t("还没有对话。创建对话后，再来添加规则。", "No chats yet. Create a chat, then add a rule.") : !available.length ? t("所有对话都已配置规则。", "Every chat already has a rule.") : t("没有匹配的对话，试试其他关键词。", "No matching chats. Try another keyword.")));
    if (matches.length > pageSize) nodes.push(UI.Row({ fillMaxWidth: true, horizontalArrangement: "spaceBetween", verticalAlignment: "center" }, [
      UI.TextButton({ text: t("上一页", "Previous"), enabled: view.offset > 0, onClick: () => update({ offset: view.offset - pageSize }) }),
      note(`${1 + Math.floor(view.offset / pageSize)} / ${Math.ceil(matches.length / pageSize)}`),
      UI.TextButton({ text: t("下一页", "Next"), enabled: view.offset + pageSize < matches.length, onClick: () => update({ offset: view.offset + pageSize }) }),
    ]));
  } else if (view.page === "rules") {
    for (const rule of rules) nodes.push(entry(rule.chatId, rule.enabled ? "notificationsActive" : "notificationsOff", rule.title || rule.chatId,
      `${rule.enabled ? t("已开启", "On") : t("已关闭", "Off")} · ${rule.intervalMinutes}${rule.randomMinutes ? `～${rule.intervalMinutes + rule.randomMinutes}` : ""} ${t("分钟", "min")} · ${t(`${rule.probability}% 触发`, `${rule.probability}% trigger`)}`, () => edit(rule)));
    if (!rules.length) nodes.push(note(t("还没有规则。返回首页添加第一个对话。", "No rules yet. Go back home and add your first chat.")));
    else nodes.push(note(t("停用或卸载插件前，请先关闭规则，以撤销已预约的消息。", "Turn rules off before disabling or uninstalling the plugin so scheduled messages are cancelled.")));
  } else if (view.page === "editor" && draft) {
    nodes.push(panel([
      UI.Text({ text: draft.title || draft.chatId, style: "titleLarge" }),
      UI.Row({ verticalAlignment: "center", spacing: 12 }, [UI.Text({ text: t("启用主动消息", "Enable proactive messages"), weight: 1 }), UI.Switch({ checked: draft.enabled, enabled: !view.busy, onCheckedChange: enabled => patchDraft({ enabled }) })]),
    ]), panel([
      UI.Text({ text: t("发送节奏", "Sending rhythm"), style: "titleMedium" }),
      numericField(t("固定间隔（1～10080 分钟）", "Fixed interval (1-10080 minutes)"), "intervalMinutes"), numericField(t("触发概率（0～100%）", "Trigger probability (0-100%)"), "probability"),
      UI.TextButton({ text: view.advanced ? t("收起高级设置", "Hide advanced settings") : t("高级设置", "Advanced settings"), onClick: () => update({ advanced: !view.advanced }) }),
      ...(view.advanced ? [numericField(t("随机追加（0～10080 分钟）", "Random addition (0-10080 minutes)"), "randomMinutes"), numericField(t("提前准备次数（1～8）", "Prepare-ahead count (1-8)"), "prepareCount")] : []),
    ]), panel([
      UI.Text({ text: t("消息内容", "Message content"), style: "titleMedium" }), field(t("提示词", "Prompt"), draft.prompt, prompt => patchDraft({ prompt }), 4),
      note(t("AI 使用目标对话的角色、模型、记忆和摘要后的上下文。对话或角色变化后，旧计划会失效并在前台重新准备。", "The AI uses the target chat's character, model, memory and summarized context. If the chat or character changes, the old plan is invalidated and prepared again in the foreground.")),
    ]), note(t("保存会撤销原有预约。已开启的规则会重新准备消息。", "Saving cancels the existing schedule. Rules that are on prepare messages again.")),
    UI.Button({ text: view.busy ? t("处理中…", "Working…") : t("保存规则", "Save rule"), enabled: !view.busy, onClick: () => run(async () => {
      const input = live.current.draft!;
      const saved = await withContext("main", { input }, () => saveRule(input));
      update({ snapshot: saved, draft: null, page: "rules" });
    }) }));
    if (existing) nodes.push(UI.TextButton({ text: t("删除规则", "Delete rule"), enabled: !view.busy, onClick: () => update({ confirmDelete: true }) }));
    if (view.confirmDelete) nodes.push(UI.AlertDialog({ title: t("删除这条规则？", "Delete this rule?"), text: t("此对话已预约的消息也会撤销。", "Messages already scheduled for this chat will also be cancelled."), confirmText: t("删除", "Delete"), dismissText: t("取消", "Cancel"),
      onDismissRequest: () => update({ confirmDelete: false }), onDismiss: () => update({ confirmDelete: false }), onConfirm: () => run(async () => {
        update({ confirmDelete: false });
        const chatId = draft.chatId;
        await withContext("main", { chatId }, () => removeRule(chatId));
        go("rules");
        await reload();
      }) }));
  } else if (view.page === "activity") {
    nodes.push(note(t("已写入对话表示消息已保存；界面可见性尚未确认。通知结果单独显示。", "Written to chat means the message was saved; on-screen visibility is not confirmed. Notification results are shown separately.")));
    nodes.push(UI.Row({ spacing: 8 }, [UI.Button({ text: view.busy ? t("处理中…", "Working…") : t("补充发送计划", "Add send plans"), enabled: !view.busy, onClick: () => run(async () => {
      await withContext("main", {}, () => prepare());
      await reload();
    }) }), UI.TextButton({ text: t("刷新", "Refresh"), enabled: !view.busy, onClick: () => run(() => reload()) })]));
    const upcoming = jobs.filter(pending).sort((first, second) => first.dueAt - second.dueAt);
    const history = jobs.filter(job => !pending(job)).sort((first, second) => second.dueAt - first.dueAt).slice(0, 48);
    for (const [title, items] of [[t("待处理", "Pending"), upcoming], [t("最近记录", "Recent history"), history]] as const) {
      if (items.length) nodes.push(UI.Text({ text: title, style: "titleMedium" }));
      for (const job of items) nodes.push(panel([
        UI.Text({ text: job.title || job.chatId, style: "titleSmall" }), note(`${statusLabels[job.status]} · ${new Date(job.dueAt).toLocaleString()}`),
        ...(job.text ? [UI.Text({ text: job.text, maxLines: 4, overflow: "ellipsis" })] : []),
        ...(job.error ? [UI.Text({ text: job.error, color: colors.error })] : []),
        ...(job.notificationError ? [UI.Text({ text: t(`通知失败：${job.notificationError}`, `Notification failed: ${job.notificationError}`), color: colors.error })]
          : job.notificationRegistered ? [note(t("通知请求已由系统宿主接受，实际展示由系统决定。", "The notification request was accepted by the system host; actual display is up to the system."))]
          : job.notificationAttempted ? [note(t("已请求通知，接受结果尚未确认。", "A notification was requested; acceptance is not yet confirmed."))] : []),
      ]));
    }
    if (!jobs.length) nodes.push(note(t("暂无发送计划或记录。开启对话规则后，可在这里查看进度。", "No send plans or history yet. Turn on a chat rule and check progress here.")));
  }
  async function loadHome(): Promise<void> {
    await withContext("main", {}, () => setForeground(true));
    await reload();
  }
  return UI.Box({ fillMaxSize: true, topBarTitle: UI.Text({ text: headings.home }), onLoad: () => run(loadHome) },
    UI.LazyColumn({ key: view.page, fillMaxSize: true, padding: 16, spacing: 12 }, nodes));
}
