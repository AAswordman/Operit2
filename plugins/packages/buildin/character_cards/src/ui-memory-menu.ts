import { callMainDomain } from "./ui-contributions";
import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { Card, GlobalMemoryPreferences, MemoryAutoSaveStatus, MemoryRecallSettings, Request, RequestOutput } from "./model";
import { memorySlider } from "./ui-memory-controls";
import { MEMORY_RECALL_LIMIT_RANGE } from "./storage/state";
import { chatIdentity } from "./ui-contributions";
import { memoryQueueDescription } from "./ui-memory-status";
import { definition } from "./definition";
import { parseChatSelection } from "./chat-bindings";
import { text, format } from "./lang.js";

/** Calls the same serialized main-runtime service used by the memory editor and scheduler. */
function request<R extends Request>(input: R): Promise<RequestOutput<R>> {
  return ToolPkg.ipc.call<R, RequestOutput<R>>("character-memory.request", input, { targetRuntime: "main" });
}

/** Shows character shortcuts and global preferences as separate views. */
export function renderMemoryMenu(ctx: ComposeDslContext): ComposeNode {
  const [chatId] = ctx.useState<string | null>("chatId", null);
  if (chatId !== null) chatIdentity(chatId, "memory menu chatId");
  const owner = ctx.useRef("memory-menu-chat", chatId);
  const [available, setAvailable] = ctx.useState<boolean | null>("memory-menu-available", null);
  const [preferences, setPreferences] = ctx.useState<GlobalMemoryPreferences | null>("memory-menu-preferences", null);
  const [recall, setRecall] = ctx.useState<MemoryRecallSettings | null>("memory-menu-recall", null);
  const [character, setCharacter] = ctx.useState<Card | null>("memory-menu-character", null);
  const [limitInput, setLimitInput] = ctx.useState("memory-recall-limit-input", "3");
  const [queue, setQueue] = ctx.useState<MemoryAutoSaveStatus | null>("memory-menu-queue", null);
  const [view, setView] = ctx.useState<"summary" | "shortcuts" | "settings">("memory-menu-view", "summary");
  const [busy, setBusy] = ctx.useState("memory-menu-busy", false);
  const liveBusy = ctx.useRef("memory-menu-busy-live", false);
  const started = ctx.useRef("memory-menu-started", false);
  const colors = ctx.MaterialTheme.colorScheme;
  /** Rejects actions retained after the host changes the chat owner. */
  function assertOwner(): void {
    const [current] = ctx.useState<string | null>("chatId", null);
    if (current !== owner.current) throw new Error("Memory menu chat owner changed");
  }
  assertOwner();
  /** Reads current queue status only when the menu or a user action requests it. */
  async function refreshQueue(): Promise<void> {
    assertOwner();
    if (chatId === null) return;
    const value = await request({ action: "readChatMemoryAutoSaveStatus", chatId });
    assertOwner(); setQueue(value);
  }
  /** Loads memory controls only for conversations whose bound character record still exists. */
  async function load(): Promise<void> {
    assertOwner(); if (started.current) return; started.current = true;
    if (chatId !== null) {
      const binding = await callMainDomain("chat.configuration.binding.find", { chatId }); assertOwner();
      const selection = binding === null ? null : parseChatSelection(binding.selection);
      if (selection === null || selection.kind !== "card") { setAvailable(false); return; }
      /** A dangling binding keeps the whole section hidden instead of failing on every render. */
      let card: Card;
      try { card = await request({ action: "getCharacter", id: selection.id }); }
      catch { setAvailable(false); return; }
      assertOwner(); setCharacter(card); setAvailable(true);
    }
    const value = await request({ action: "readGlobalMemoryPreferences" }); assertOwner(); setPreferences(value);
    const recallValue = await request({ action: "readMemoryRecallSettings" }); assertOwner(); setRecall(recallValue); setLimitInput(String(recallValue.limit));
    await refreshQueue();
  }
  /** Reads current status before presenting the user-requested explanation. */
  async function showInfo(): Promise<ToolPkg.JsonValue> {
    await refreshQueue(); assertOwner();
    const [current] = ctx.useState<MemoryAutoSaveStatus | null>("memory-menu-queue", null);
    const [prefs] = ctx.useState<GlobalMemoryPreferences | null>("memory-menu-preferences", null);
    if (prefs === null) throw new Error("Memory preferences are not loaded");
    return { type: "toolpkg.ui.present", routeId: `toolpkg:${definition.id}:ui:memory-status`,
      input: { description: memoryQueueDescription(current, prefs.autoUpdateEnabled) } };
  }
  /** Writes the same global preference consumed by prompt composition or the automatic job scheduler. */
  async function toggle(key: keyof GlobalMemoryPreferences): Promise<void> {
    assertOwner();
    const [current] = ctx.useState<GlobalMemoryPreferences | null>("memory-menu-preferences", null);
    if (current === null) throw new Error("Memory preferences are not loaded");
    const value = await request({ action: "writeGlobalMemoryPreference", key, value: !current[key] });
    assertOwner(); setPreferences(value);
  }
  /** Commits the full recall settings consumed by the built-in prompt finalize hook. */
  async function writeRecall(settings: MemoryRecallSettings): Promise<void> {
    assertOwner();
    const value = await request({ action: "writeMemoryRecallSettings", settings });
    assertOwner(); setRecall(value);
  }
  /** Commits the recall switch consumed by the built-in prompt finalize hook. */
  async function toggleRecall(): Promise<void> {
    const [current] = ctx.useState<MemoryRecallSettings | null>("memory-menu-recall", null);
    if (current === null) throw new Error("Memory recall settings are not loaded");
    await writeRecall({ ...current, enabled: !current.enabled });
  }
  /** Commits the repeat switch that decides whether per-chat snapshots exclude delivered memories. */
  async function toggleRecallRepeat(): Promise<void> {
    const [current] = ctx.useState<MemoryRecallSettings | null>("memory-menu-recall", null);
    if (current === null) throw new Error("Memory recall settings are not loaded");
    await writeRecall({ ...current, allowRepeated: !current.allowRepeated });
  }
  /** Commits this chat's character master switch through the same validated character update channel. */
  async function toggleCharacterRecall(): Promise<void> {
    assertOwner();
    const [current] = ctx.useState<Card | null>("memory-menu-character", null);
    if (current === null) throw new Error("The chat character is not loaded");
    await callMainDomain("character.update", { id: current.id, changes: { memoryRecallEnabled: !current.memoryRecallEnabled } });
    const card = await request({ action: "getCharacter", id: current.id });
    assertOwner(); setCharacter(card);
  }
  /** Commits the per-turn injection count inside the shared validated range. */
  async function changeRecallLimit(limit: number): Promise<void> {
    const [current] = ctx.useState<MemoryRecallSettings | null>("memory-menu-recall", null);
    if (current === null) throw new Error("Memory recall settings are not loaded");
    if (limit === current.limit) return;
    await writeRecall({ ...current, limit });
  }
  /** Runs real extraction once and sends the original completion or failure text to the generic snackbar host. */
  async function manual(): Promise<ToolPkg.JsonValue> {
    assertOwner(); if (liveBusy.current || chatId === null) return null;
    liveBusy.current = true; setBusy(true);
    try {
      await request({ action: "updateCurrentChatMemory", chatId }); assertOwner(); await refreshQueue();
      return { type: "toolpkg.ui.message", message: text("memoryExtractionComplete") };
    } catch (error) {
      assertOwner(); return { type: "toolpkg.ui.message", message: (text("memoryExtractionFailed")) + String(error) };
    } finally { liveBusy.current = false; assertOwner(); setBusy(false); }
  }
  /** Returns every failed record to the pending queue and reports the actual requeued count. */
  async function retryFailed(): Promise<ToolPkg.JsonValue> {
    assertOwner(); if (liveBusy.current || chatId === null) return null;
    liveBusy.current = true; setBusy(true);
    try {
      const result = await request({ action: "retryFailedCandidates", chatId }); assertOwner(); await refreshQueue();
      return { type: "toolpkg.ui.message", message: format("reQueuedFailedCandidateS", result.retried) };
    } catch (error) {
      assertOwner(); return { type: "toolpkg.ui.message", message: (text("failedToRetryCandidates")) + String(error) };
    } finally { liveBusy.current = false; assertOwner(); setBusy(false); }
  }
  /** Deletes every terminal failed record and reports the actual cleared count. */
  async function clearFailed(): Promise<ToolPkg.JsonValue> {
    assertOwner(); if (liveBusy.current || chatId === null) return null;
    liveBusy.current = true; setBusy(true);
    try {
      const result = await request({ action: "clearFailedCandidates", chatId }); assertOwner(); await refreshQueue();
      return { type: "toolpkg.ui.message", message: format("clearedFailedRecordS", result.cleared) };
    } catch (error) {
      assertOwner(); return { type: "toolpkg.ui.message", message: (text("failedToClearRecords")) + String(error) };
    } finally { liveBusy.current = false; assertOwner(); setBusy(false); }
  }
  /** The host already supplies the section background and outline. */
  function row(key: string, icon: string, title: string, action?: () => void | Promise<void> | Promise<ToolPkg.JsonValue>,
      trailing?: ComposeNode, compactAction = false): ComposeNode {
    const muted = !action && !trailing;
    const tint = muted ? colors.onSurfaceVariant.copy({ alpha: 0.45 }) : colors.onSurfaceVariant;
    return ctx.UI.Row({ key: "memory-" + key, ...(compactAction ? { weight: 1 } : { fillMaxWidth: true }),
      paddingHorizontal: 10, verticalAlignment: "center", spacing: 8, modifier: ctx.Modifier.heightIn({ minHeight: 34 }),
      ...(action ? { onClick: action } : {}) }, [
      ctx.UI.Icon({ name: icon, size: 15, tint }),
      ctx.UI.Text({ text: title, weight: 1, fontSize: 11.5, color: muted ? tint : colors.onSurface,
        fontWeight: key === "summary" || key === "collapse" || key === "back" ? "600" : "400" }),
      ...(trailing ? [trailing] : []),
    ]);
  }
  /** The whole row and its switch share one write action. */
  function switchRow(key: string, icon: string, title: string, checked: boolean, change: () => Promise<void>): ComposeNode {
    return row(key, icon, title, change, ctx.UI.Switch({ checked, width: 34, height: 24, onCheckedChange: change }));
  }
  /** Keeps secondary navigation within this chat's popup. */
  function changeView(next: typeof view): void {
    assertOwner(); setView(next);
  }
  if (available === false) return ctx.UI.Box({ key: "memory-menu-unavailable" });
  if (preferences === null || recall === null) return ctx.UI.Box({ key: "memory-menu-loading", onLoad: load });
  const rows: ComposeNode[] = [];
  const enabled = !busy && chatId !== null;
  const arrow = ctx.UI.Icon({ name: "ChevronRight", size: 18, tint: colors.onSurfaceVariant });
  if (view !== "settings") {
    const expanded = view === "shortcuts";
    const status = !recall.enabled ? text("globalRecallOff") : expanded || character === null ? null
      : text(character.memoryRecallEnabled ? "recallOn" : "recallOff");
    const header = row(expanded ? "collapse" : "summary", "AutoAwesome", text("memory"),
      () => changeView(expanded ? "summary" : "shortcuts"), ctx.UI.Row({ verticalAlignment: "center", spacing: 4 }, [
        ...(status ? [ctx.UI.Text({ text: status, fontSize: 11, color: colors.onSurfaceVariant })] : []),
        ctx.UI.Icon({ name: expanded ? "KeyboardArrowUp" : "KeyboardArrowDown", size: 17, tint: colors.onSurfaceVariant }),
      ]));
    if (!expanded) return header;
    rows.push(header);
    if (character !== null && recall.enabled) {
      rows.push(switchRow("characterRecall", "Person", text("chatRecall"), character.memoryRecallEnabled, toggleCharacterRecall));
    }
    rows.push(ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center" }, [
      row("manual", "SaveOutlined", text(busy ? "updatingMemory" : "organizeChat"), enabled ? manual : undefined, undefined, true),
      row("settings", "Tune", text("memorySettings"), () => changeView("settings"), arrow, true),
    ]));
  } else {
    rows.push(row("back", "ArrowBack", text("globalMemorySettings"), () => changeView("shortcuts")),
      switchRow("userDescriptionEnabled", "AssignmentIndOutlined", text("provideUserProfile"), preferences.userDescriptionEnabled, () => toggle("userDescriptionEnabled")),
      switchRow("autoUpdateEnabled", "SaveOutlined", text("autoOrganize"), preferences.autoUpdateEnabled, () => toggle("autoUpdateEnabled")),
      switchRow("memoryRecall", "AutoAwesome", text("globalRecall"), recall.enabled, toggleRecall),
      memorySlider(ctx, "memory-recall-limit", text("recallCount"), "Tune", limitInput, setLimitInput,
        { ...MEMORY_RECALL_LIMIT_RANGE, enabled: !busy, finish: changeRecallLimit }),
      switchRow("memoryRecallRepeat", "Repeat", text("repeatMemories"), recall.allowRepeated, toggleRecallRepeat),
      row("info", "InfoOutline", text("memoryStatus"), showInfo, arrow));
    if (queue !== null && queue.failedCandidates > 0) {
      rows.push(row("retry-failed", "Refresh", format("retryFailedCandidates", queue.failedCandidates), enabled ? retryFailed : undefined),
        row("clear-failed", "DeleteOutline", format("clearFailedRecords", queue.failedCandidates), enabled ? clearFailed : undefined));
    }
  }
  return ctx.UI.Column({ key: "memory-section", fillMaxWidth: true }, rows);
}
