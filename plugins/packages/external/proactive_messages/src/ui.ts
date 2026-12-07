import type { ComposeDslContext, ComposeNode } from "../../../../types/v200/compose-dsl";
import { defaultRule, pending, type Rule } from "./model";
import type { Snapshot } from "./service";
import { format, text } from "./lang";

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
function titles(): Record<Page, string> {
  return {
    home: text("aiProactiveMessages"),
    picker: text("chooseChat"),
    rules: text("chatRules"),
    editor: text("editRule"),
    activity: text("scheduleHistory"),
  };
}
function labels(): Record<string, string> {
  return {
    preparing: text("preparing"),
    ready: text("readyPrepare"),
    scheduling: text("preparingScheduling"),
    scheduled: text("scheduledBySystem"),
    delivering: text("sending"),
    delivered: text("writtenChat"),
    skipped: text("skipped"),
    failed: text("failed"),
    cancelled: text("cancelled"),
    invalidated: text("contextChanged"),
  };
}
const pageSize = 6;

function planTime(timestamp: number): string {
  const date = new Date(timestamp);
  const today = new Date();
  const day = date.toDateString() === today.toDateString()
    ? text("today")
    : format("monthDay", date.getMonth() + 1, date.getDate());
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
      UI.Text({ weight: 1, text: view.page === "editor" && !existing ? text("newRule") : headings[view.page], style: "titleLarge" }),
      UI.TextButton({ text: view.page === "editor" ? text("cancel") : text("backOverview"), enabled: !view.busy, onClick: () => go(back) }),
    ]));
  }
  if (view.error) nodes.push(UI.Text({ text: view.error, color: colors.error }));
  if (!data) {
    if (view.error) nodes.push(UI.Button({ text: text("retry"), enabled: !view.busy, onClick: () => run(loadHome) }));
    else nodes.push(note(text("readingProactiveMessageSettings")));
  } else if (view.page === "home") {
    const enabled = rules.filter(rule => rule.enabled).length;
    const upcoming = jobs.filter(job => job.status === "scheduled" && job.dueAt > Date.now()).sort((first, second) => first.dueAt - second.dueAt)[0];
    const waiting = jobs.filter(pending).length;
    nodes.push(panel([
      UI.Row({ spacing: 8, verticalAlignment: "center" }, [UI.Icon({ name: "schedule", size: 18, tint: colors.onPrimaryContainer }),
        UI.Text({ text: upcoming ? text("nextSend") : text("proactiveMessages"), style: "labelLarge", color: colors.onPrimaryContainer })]),
      UI.Text({ text: upcoming ? planTime(upcoming.dueAt) : enabled ? text("waitingBeScheduled") : rules.length ? text("allRulesOff") : text("addFirstChat"), style: "headlineMedium", color: colors.onPrimaryContainer }),
      UI.Text({ text: upcoming ? format("to0", upcoming.title || upcoming.chatId) : enabled ? text("onceMessageReadySendTimeAppearsHere") : rules.length ? text("turnChatRuleAiPreparesMessagesAsConfigured") : text("setRhythmLetAiReachOut"), style: "bodyMedium", color: colors.onPrimaryContainer, maxLines: 2, overflow: "ellipsis" }),
      UI.Button({ text: rules.length >= 8 ? text("limit8ChatsReached") : text("addChat"), enabled: !view.busy && rules.length < 8, onClick: () => run(async () => {
        await reload(true);
        update({ page: "picker", query: "", offset: 0 });
      }) }),
    ], true),
    entry("rules", "tune", headings.rules, format("chatsEnabledSummary", rules.length, enabled), () => go("rules")),
    entry("activity", "history", headings.activity, waiting ? format("pendingPlansCount", waiting) : text("noPendingPlans"), () => go("activity")));
  } else if (view.page === "picker") {
    const available = data.chats.filter(chat => !rules.some(rule => rule.chatId === chat.id));
    const query = view.query.trim().toLowerCase();
    const matches = available.filter(chat => (chat.title || chat.id).toLowerCase().includes(query));
    nodes.push(field(text("searchChats"), view.query, value => update({ query: value, offset: 0 })));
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
    if (!matches.length) nodes.push(note(!data.chats.length ? text("noChatsYetCreateChatThenAddRule") : !available.length ? text("everyChatAlreadyHasRule") : text("noMatchingChatsTryAnotherKeyword")));
    if (matches.length > pageSize) nodes.push(UI.Row({ fillMaxWidth: true, horizontalArrangement: "spaceBetween", verticalAlignment: "center" }, [
      UI.TextButton({ text: text("previous"), enabled: view.offset > 0, onClick: () => update({ offset: view.offset - pageSize }) }),
      note(`${1 + Math.floor(view.offset / pageSize)} / ${Math.ceil(matches.length / pageSize)}`),
      UI.TextButton({ text: text("next"), enabled: view.offset + pageSize < matches.length, onClick: () => update({ offset: view.offset + pageSize }) }),
    ]));
  } else if (view.page === "rules") {
    for (const rule of rules) nodes.push(entry(rule.chatId, rule.enabled ? "notificationsActive" : "notificationsOff", rule.title || rule.chatId,
      `${rule.enabled ? text("on") : text("off")} · ${rule.intervalMinutes}${rule.randomMinutes ? `～${rule.intervalMinutes + rule.randomMinutes}` : ""} ${text("min")} · ${format("probabilityTrigger", rule.probability)}`, () => edit(rule)));
    if (!rules.length) nodes.push(note(text("noRulesYetGoBackHomeAddFirstChat")));
    else nodes.push(note(text("turnRulesOffBeforeDisablingUninstallingPluginSoScheduledMessagesCancelled")));
  } else if (view.page === "editor" && draft) {
    nodes.push(panel([
      UI.Text({ text: draft.title || draft.chatId, style: "titleLarge" }),
      UI.Row({ verticalAlignment: "center", spacing: 12 }, [UI.Text({ text: text("enableProactiveMessages"), weight: 1 }), UI.Switch({ checked: draft.enabled, enabled: !view.busy, onCheckedChange: enabled => patchDraft({ enabled }) })]),
    ]), panel([
      UI.Text({ text: text("sendingRhythm"), style: "titleMedium" }),
      numericField(text("fixedInterval110080Minutes"), "intervalMinutes"), numericField(text("triggerProbability0100"), "probability"),
      UI.TextButton({ text: view.advanced ? text("hideAdvancedSettings") : text("advancedSettings"), onClick: () => update({ advanced: !view.advanced }) }),
      ...(view.advanced ? [numericField(text("randomAddition010080Minutes"), "randomMinutes"), numericField(text("prepareAheadCount18"), "prepareCount")] : []),
    ]), panel([
      UI.Text({ text: text("messageContent"), style: "titleMedium" }), field(text("prompt"), draft.prompt, prompt => patchDraft({ prompt }), 4),
      note(text("theAiUsesTargetChatSCharacterModelMemorySummarizedContextIfChatCharacterChangesOldPlanInvalidatedPreparedAgainForeground")),
    ]), note(text("savingCancelsExistingScheduleRulesPrepareMessagesAgain")),
    UI.Button({ text: view.busy ? text("working") : text("saveRule"), enabled: !view.busy, onClick: () => run(async () => {
      const input = live.current.draft!;
      const saved = await withContext("main", { input }, () => saveRule(input));
      update({ snapshot: saved, draft: null, page: "rules" });
    }) }));
    if (existing) nodes.push(UI.TextButton({ text: text("deleteRule"), enabled: !view.busy, onClick: () => update({ confirmDelete: true }) }));
    if (view.confirmDelete) nodes.push(UI.AlertDialog({ title: text("deleteRule2"), text: text("messagesAlreadyScheduledChatWillAlsoBeCancelled"), confirmText: text("delete"), dismissText: text("cancel"),
      onDismissRequest: () => update({ confirmDelete: false }), onDismiss: () => update({ confirmDelete: false }), onConfirm: () => run(async () => {
        update({ confirmDelete: false });
        const chatId = draft.chatId;
        await withContext("main", { chatId }, () => removeRule(chatId));
        go("rules");
        await reload();
      }) }));
  } else if (view.page === "activity") {
    nodes.push(note(text("writtenChatMeansMessageWasSavedScreenVisibilityNotConfirmedNotificationResultsShownSeparately")));
    nodes.push(UI.Row({ spacing: 8 }, [UI.Button({ text: view.busy ? text("working") : text("addSendPlans"), enabled: !view.busy, onClick: () => run(async () => {
      await withContext("main", {}, () => prepare());
      await reload();
    }) }), UI.TextButton({ text: text("refresh"), enabled: !view.busy, onClick: () => run(() => reload()) })]));
    const upcoming = jobs.filter(pending).sort((first, second) => first.dueAt - second.dueAt);
    const history = jobs.filter(job => !pending(job)).sort((first, second) => second.dueAt - first.dueAt).slice(0, 48);
    for (const [title, items] of [[text("pending"), upcoming], [text("recentHistory"), history]] as const) {
      if (items.length) nodes.push(UI.Text({ text: title, style: "titleMedium" }));
      for (const job of items) nodes.push(panel([
        UI.Text({ text: job.title || job.chatId, style: "titleSmall" }), note(`${statusLabels[job.status]} · ${new Date(job.dueAt).toLocaleString()}`),
        ...(job.text ? [UI.Text({ text: job.text, maxLines: 4, overflow: "ellipsis" })] : []),
        ...(job.error ? [UI.Text({ text: job.error, color: colors.error })] : []),
        ...(job.notificationError ? [UI.Text({ text: format("notificationFailed0", job.notificationError), color: colors.error })]
          : job.notificationRegistered ? [note(text("theNotificationRequestWasAcceptedBySystemHostActualDisplayUpSystem"))]
          : job.notificationAttempted ? [note(text("aNotificationWasRequestedAcceptanceNotYetConfirmed"))] : []),
      ]));
    }
    if (!jobs.length) nodes.push(note(text("noSendPlansHistoryYetTurnChatRuleCheckProgressHere")));
  }
  async function loadHome(): Promise<void> {
    await withContext("main", {}, () => setForeground(true));
    await reload();
  }
  return UI.Box({ fillMaxSize: true, topBarTitle: UI.Text({ text: headings.home }), onLoad: () => run(loadHome) },
    UI.LazyColumn({ key: view.page, fillMaxSize: true, padding: 16, spacing: 12 }, nodes));
}
