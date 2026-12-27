import type { ComposeDslContext, ComposeNode } from "../../../../types/v200/compose-dsl";
import { defaultRule, pending, type Job, type Rule } from "./model";
import type { Snapshot } from "./service";
import { format, lang } from "./lang";
import { satinControls, satinSlider } from "./ui-satin";

declare function snapshot(includeChats: boolean): Promise<Snapshot>;
declare function saveRule(rule: Rule): Promise<Snapshot>;
declare function removeRule(chatId: string): Promise<void>;
declare function prepare(): Promise<void>;
declare function setForeground(value: boolean): Promise<void>;

type Page = "rules" | "picker" | "editor" | "activity";
type NumericField = "idleMinutes" | "intervalMinutes" | "randomMinutes" | "maxUnanswered" | "probability" | "prepareCount";
interface View {
  page: Page; snapshot: Snapshot | null; query: string; offset: number;
  draft: Rule | null; numeric: Partial<Record<NumericField, string>>;
  busy: boolean; error: string; confirmDelete: boolean;
}
const pageSize = 8;

/** Renders the chat rule workspace and its settings using the character card controls. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const UI = ctx.UI, colors = ctx.MaterialTheme.colorScheme, t = lang(getLang());
  const [view, setView] = ctx.useState<View>("proactive-workspace", {
    page: "rules", snapshot: null, query: "", offset: 0, draft: null, numeric: {}, busy: false, error: "", confirmDelete: false,
  });
  const live = ctx.useRef("proactive-live", view);
  live.current = view;
  const ui = satinControls(ctx, !view.busy);
  const data = view.snapshot, rules = data?.state.rules ?? [], jobs = data?.state.jobs ?? [];
  const ids = new Set(rules.map(rule => rule.chatId));
  const draft = view.draft, existing = draft !== null && ids.has(draft.chatId);
  const header: ComposeNode[] = [], nodes: ComposeNode[] = [], footer: ComposeNode[] = [];

  /** Applies concurrent action updates to the latest render state. */
  function update(patch: Partial<View>): void {
    live.current = { ...live.current, ...patch };
    setView(live.current);
  }
  /** Keeps settings actions serialized and reports failures alongside the editor. */
  async function run(action: () => Promise<void>): Promise<void> {
    if (live.current.busy) return;
    update({ busy: true, error: "" });
    try { await action(); }
    catch (error) { update({ error: String(error) }); }
    finally { update({ busy: false }); }
  }
  /** Requests the chat catalogue only when opening the picker. */
  async function reload(includeChats = false): Promise<void> {
    update({ snapshot: await withContext("main", { includeChats }, () => snapshot(includeChats)) });
  }
  /** Reconciles host appointments when the settings workspace opens. */
  async function load(): Promise<void> {
    await withContext("main", {}, () => setForeground(true));
    await reload();
  }
  /** Opens a draft without mutating the saved rule. */
  function edit(rule: Rule): void {
    update({ page: "editor", draft: { ...rule }, numeric: {}, error: "", confirmDelete: false });
  }
  /** Applies a single control change to the current draft. */
  function change(patch: Partial<Rule>): void {
    if (live.current.draft) update({ draft: { ...live.current.draft, ...patch } });
  }
  /** Saves both full edits and quick switches through the same rule transaction. */
  async function save(input: Rule): Promise<void> {
    const saved = await withContext("main", { input }, () => saveRule(input));
    update({ snapshot: saved, draft: null, page: "rules" });
  }
  /** Formats the next local check or appointment time. */
  function time(timestamp: number): string {
    const date = new Date(timestamp);
    const day = date.toDateString() === new Date().toDateString() ? t.today : format(t.monthDay, date.getMonth() + 1, date.getDate());
    return `${day} ${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
  }
  /** Uses the same secondary text treatment as the settings tiles. */
  function note(text: string, error = false): ComposeNode {
    return UI.Text({ text, fontSize: 11.5, color: error ? colors.error : colors.onSurfaceVariant });
  }
  /** Places a labelled action in a compact section header. */
  function action(key: string, label: string, icon: string, onClick: () => void): ComposeNode {
    return UI.TextButton({ key, height: 32, enabled: !view.busy, contentPadding: { horizontal: 7, vertical: 4 }, onClick },
      UI.Row({ spacing: 4, verticalAlignment: "center" }, [UI.Icon({ name: icon, size: 15, tint: colors.primary }),
        UI.Text({ text: label, fontSize: 12, fontWeight: "600", color: colors.primary })]));
  }
  /** Preserves partially entered numbers until the user saves or selects a preset. */
  function setNumber(key: NumericField, value: string): void {
    update({ numeric: { ...live.current.numeric, [key]: value }, draft: { ...live.current.draft!, [key]: value.trim() ? Number(value) : NaN } });
  }
  /** Uses precise text input for durations and a stepped slider for bounded counts. */
  function numeric(key: NumericField, label: string, max?: number): ComposeNode {
    const value = view.numeric[key] ?? String(draft![key]);
    if (max === undefined) return ui.field(key, label, value, next => setNumber(key, next));
    return satinSlider(ctx, key, label, "Tune", value, next => setNumber(key, next),
      { min: key === "probability" ? 0 : 1, max, enabled: !view.busy, precise: true });
  }
  /** Opens the searchable chat picker. */
  function addChat(): Promise<void> {
    return run(async () => {
      await reload(true);
      update({ page: "picker", query: "", offset: 0 });
    });
  }
  /** Distinguishes a potential idle check from a confirmed host appointment. */
  function ruleList(): void {
    if (!rules.length) {
      nodes.push(ui.section("overview", t.overview, "AutoAwesome", [], [note(t.intro),
        UI.Button({ key: "add-chat", text: t.addFirst, height: 38, enabled: !view.busy, onClick: addChat })]));
      return;
    }
    const next = new Map<string, Job>();
    let waiting = 0, enabled = 0, earliest = Infinity, nextTitle = t.waiting, target = "";
    for (const job of jobs) {
      if (!pending(job)) continue;
      waiting++;
      const first = next.get(job.chatId);
      if (!first || job.dueAt < first.dueAt) next.set(job.chatId, job);
    }
    const tiles = rules.map(rule => {
      const name = rule.title || rule.chatId, job = next.get(rule.chatId);
      const idle = rule.mode === "idle";
      const cadence = idle ? format(t.idleSummary, rule.idleMinutes, rule.maxUnanswered) : format(t.intervalSummary, rule.intervalMinutes);
      let status = t.off;
      if (rule.enabled) {
        enabled++;
        const when = job ? job.dueAt : idle ? rule.nextAt : 0;
        const label = job?.status === "scheduled" ? t.nextSend : t.nextCheck;
        status = when ? `${label} · ${time(when)}` : idle ? t.waitingForYou : t.waiting;
        if (when > 0 && when < earliest) { earliest = when; nextTitle = label; target = name; }
      }
      return ui.actionTile(rule.chatId, ui.badge(idle ? "ChatBubbleOutline" : "Schedule", 28), name,
        `${cadence} · ${format(t.chance, rule.probability)}\n${status}`,
        [UI.Switch({ key: `enabled:${rule.chatId}`, width: 36, height: 24, enabled: !view.busy, checked: rule.enabled,
          onCheckedChange: value => run(() => save({ ...rule, enabled: value })) }), UI.Icon({ name: "ChevronRight", size: 16, tint: colors.onSurfaceVariant })],
        () => edit(rule), rule.enabled);
    });
    const paused = enabled > 0 && rules.every(rule => !rule.enabled || (rule.mode === "idle" && rule.unanswered >= rule.maxUnanswered));
    nodes.push(ui.section("overview", t.overview, "AutoAwesome", [note(format(t.summary, rules.length, enabled))], [
      ui.actionTile("next-plan", ui.badge("Schedule", 28), Number.isFinite(earliest) ? `${nextTitle} · ${time(earliest)}` : !enabled ? t.allOff : paused ? t.waitingForYou : t.waiting,
        target || (paused ? t.paused : waiting ? format(t.pendingCount, waiting) : t.noPending),
        [UI.Icon({ name: "ChevronRight", size: 16, tint: colors.onSurfaceVariant })], () => update({ page: "activity" })),
    ]), ui.section("chat-rules", t.rules, "Tune", rules.length < 8 ? [action("add-chat", t.add, "Add", addChat)] : [note(t.limit)], tiles), note(t.uninstall));
  }
  /** Filters the catalogue against the configured chat identities in a single pass. */
  function picker(): void {
    const query = view.query.trim().toLowerCase();
    const matches = data!.chats.filter(chat => !ids.has(chat.id) && (chat.title || chat.id).toLowerCase().includes(query));
    const rows = matches.slice(view.offset, view.offset + pageSize).map(chat => ui.actionTile(chat.id, ui.badge("ChatBubbleOutline"),
      chat.title || chat.id, undefined, [UI.Icon({ name: "ChevronRight", size: 16, tint: colors.onSurfaceVariant })], () => edit(defaultRule(chat.id, chat.title))));
    if (!matches.length) rows.push(note(!data!.chats.length ? t.empty : query ? t.noMatches : t.allAdded));
    nodes.push(ui.section("picker", t.picker, "ChatBubbleOutline", [action("back", t.back, "ArrowBack", () => update({ page: "rules" }))], [
      ui.field("query", t.search, view.query, value => update({ query: value, offset: 0 })), ...rows,
    ]));
    if (matches.length > pageSize) nodes.push(UI.Row({ fillMaxWidth: true, horizontalArrangement: "spaceBetween", verticalAlignment: "center" }, [
      UI.TextButton({ text: t.previous, enabled: view.offset > 0, onClick: () => update({ offset: view.offset - pageSize }) }),
      note(`${1 + Math.floor(view.offset / pageSize)} / ${Math.ceil(matches.length / pageSize)}`),
      UI.TextButton({ text: t.next, enabled: view.offset + pageSize < matches.length, onClick: () => update({ offset: view.offset + pageSize }) }),
    ]));
  }
  /** Shows only the timing and preparation settings that apply to the selected trigger. */
  function editor(rule: Rule): void {
    const idle = rule.mode === "idle";
    nodes.push(ui.section("target", rule.title || rule.chatId, "ChatBubbleOutline", [], [
      ui.toggle("enabled", t.enabled, rule.enabled, enabled => change({ enabled }), undefined, "NotificationsActive"),
    ]), ui.section("trigger", t.trigger, "Schedule", [], [
      ui.tabs("mode", [{ id: "idle", label: t.idle }, { id: "interval", label: t.interval }], rule.mode,
        id => change({ mode: id as Rule["mode"] })),
      note(idle ? t.idleHint : t.intervalHint),
      ...(idle ? [numeric("idleMinutes", t.idleMinutes), ui.tabs("preset", [15, 30, 60, 180].map(value => ({ id: String(value), label: format(t.min, value) })),
        String(rule.idleMinutes), value => setNumber("idleMinutes", value))] : [numeric("intervalMinutes", t.fixedInterval)]),
    ]), ui.section("cadence", t.cadence, "Tune", [], [
      numeric("probability", t.probability, 100),
      ...(idle ? [numeric("maxUnanswered", t.maxUnanswered, 8), numeric("intervalMinutes", t.repeatInterval), note(t.repeatHint)] : []),
      numeric("randomMinutes", t.random), ...(rule.randomMinutes > 0 ? [note(format(t.randomHint, rule.randomMinutes))] : []),
    ]), ui.section("preparation", t.preparation, "NotificationsActive", [], idle ? [
      ui.toggle("prepareEarly", t.prepareEarly, rule.prepareEarly, prepareEarly => change({ prepareEarly }), rule.prepareEarly ? t.earlyHint : t.waitHint, "Schedule"),
    ] : [numeric("prepareCount", t.prepareCount, 8)]), ui.section("content", t.content, "AutoAwesome", [], [
      ui.field("prompt", t.prompt, rule.prompt, prompt => change({ prompt }), 4), note(t.context),
    ]));
    if (existing) nodes.push(UI.TextButton({ key: "delete", text: t.remove, enabled: !view.busy, onClick: () => update({ confirmDelete: true }) }));
    footer.push(ui.divider(), UI.FlowRow({ fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 10, horizontalArrangement: "end", spacing: 8, runSpacing: 4 }, [
      UI.TextButton({ text: t.cancel, height: 38, enabled: !view.busy, onClick: () => update({ page: existing ? "rules" : "picker", draft: null, error: "" }) }),
      UI.Button({ key: "save", text: view.busy ? t.working : t.save, height: 38, enabled: !view.busy, onClick: () => run(() => save(live.current.draft!)) }),
    ]));
    if (view.confirmDelete) footer.push(UI.AlertDialog({ title: t.confirm, text: t.removeHint, confirmText: t.delete, dismissText: t.cancel,
      onDismissRequest: () => update({ confirmDelete: false }), onDismiss: () => update({ confirmDelete: false }), onConfirm: () => run(async () => {
        update({ confirmDelete: false });
        const chatId = rule.chatId;
        await withContext("main", { chatId }, () => removeRule(chatId));
        update({ page: "rules", draft: null });
        await reload();
      }) }));
  }
  /** Keeps delivery receipts and system notification outcomes distinct. */
  function activity(): void {
    nodes.push(ui.section("plans", t.activity, "History", [action("refresh", t.refresh, "Refresh", () => run(() => reload()))], [
      note(t.historyHint), UI.Button({ text: view.busy ? t.working : t.check, height: 38, enabled: !view.busy, onClick: () => run(async () => {
        await withContext("main", {}, () => prepare());
        await reload();
      }) }),
    ]));
    const upcoming: Job[] = [], history: Job[] = [];
    for (const job of jobs) (pending(job) ? upcoming : history).push(job);
    upcoming.sort((a, b) => a.dueAt - b.dueAt);
    history.sort((a, b) => b.dueAt - a.dueAt);
    for (const [label, items] of [[t.pending, upcoming], [t.history, history.slice(0, 48)]] as const) {
      if (items.length) nodes.push(UI.Text({ text: label, paddingBottom: 8, fontWeight: "600", fontSize: 13, color: colors.primary }));
      for (const job of items) nodes.push(ui.section(job.id, job.title || job.chatId, pending(job) ? "Schedule" : "History", [], [
        note(`${t[job.status]} · ${new Date(job.dueAt).toLocaleString()}`),
        ...(job.text ? [UI.Text({ text: job.text, fontSize: 12.5, maxLines: 4, overflow: "ellipsis" })] : []),
        ...(job.error ? [note(job.error, true)] : []),
        ...(job.notificationError ? [note(format(t.notificationFailed, job.notificationError), true)]
          : job.notificationRegistered ? [note(t.registered)] : job.notificationAttempted ? [note(t.attempted)] : []),
      ]));
    }
    if (!jobs.length) nodes.push(note(t.noJobs));
  }

  if (!data) {
    if (view.error) nodes.push(UI.Button({ text: t.retry, enabled: !view.busy, onClick: () => run(load) }));
    else nodes.push(note(t.loading));
  } else if (view.page === "picker") picker();
  else if (view.page === "editor" && draft) editor(draft);
  else {
    header.push(UI.Box({ fillMaxWidth: true, paddingHorizontal: 12, paddingTop: 12 }, ui.tabs("pages", [
      { id: "rules", key: "rules", label: t.rules }, { id: "activity", key: "activity", label: t.activity },
    ], view.page, page => update({ page: page as Page, error: "" }))));
    if (view.page === "activity") activity();
    else ruleList();
  }
  if (view.busy) header.push(UI.LinearProgressIndicator({ fillMaxWidth: true }));
  if (view.error) header.push(UI.Box({ fillMaxWidth: true, padding: 12 }, note(view.error, true)));
  const title = view.page === "editor" ? (existing ? t.edit : t.create) : t.title;
  return UI.Box({ fillMaxSize: true, topBarTitle: UI.Text({ text: title }), onLoad: () => run(load) },
    UI.Column({ fillMaxSize: true }, [...header, UI.LazyColumn({ key: view.page, weight: 1, fillMaxWidth: true, padding: 12 }, nodes), ...footer]));
}
