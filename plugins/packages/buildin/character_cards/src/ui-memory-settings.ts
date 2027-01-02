import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { MemorySettings, MemorySearchConfig, MemoryChatListing, MemoryAutoSaveStatus, MemoryRebuildProgress, MemorySearchDebug } from "./model";
import type { MemoryTarget } from "./ui-memory-workspace";
import { assertMemorySettings, assertSearchConfig, MEMORY_REBUILD_WINDOW_RANGE } from "./validation";
import { memoryQueueDescription } from "./ui-memory-status";
import { satinSlider } from "./ui-satin";
import { InputError, memoryHint, uiFeedback } from "./ui-feedback";
import { nativeUi, uiDate, uiNumber, uiRequest, uiState } from "./ui-controls";
import { text, format } from "./lang.js";

const weights = [
  ["keywordWeight", "keywordWeight"], ["tagWeight", "tagWeight"],
  ["vectorWeight", "vectorWeight"], ["edgeWeight", "linkWeight"],
] as const;

interface SettingsState {
  settings: MemorySettings | null; config: MemorySearchConfig | null; listing: MemoryChatListing | null;
  automatic: boolean; queue: MemoryAutoSaveStatus | null; progress: MemoryRebuildProgress | null;
  tab: string; busy: boolean; error: string; statusError: string; notice: string;
  numbers: Record<string, string>; query: string; threshold: string; result: MemorySearchDebug | null;
  selected: string[]; from: string; to: string; clearFailed: boolean;
}

/** Edits owner-scoped settings and controls durable jobs without a browser form. */
export function renderMemorySettings(ctx: ComposeDslContext, target: MemoryTarget, close: () => void, key: string): ComposeNode {
  const { state, live, update } = uiState<SettingsState>(ctx, key, {
    settings: null, config: null, listing: null, automatic: false, queue: null, progress: null,
    tab: "automatic", busy: false, error: "", statusError: "", notice: "", numbers: {},
    query: "", threshold: "0", result: null, selected: [], from: "", to: "", clearFailed: false,
  });
  const ui = nativeUi(ctx, !state.busy), ownerKey = target.ownerKey;
  const alive = ctx.useRef(key + ":alive", true);
  /** Reads status without replacing active settings drafts or stealing field focus. */
  async function status(): Promise<void> {
    const [queue, progress] = await Promise.all([uiRequest({ action: "readMemoryAutoSaveStatus", ownerKey }), uiRequest({ action: "readMemoryRebuildProgress", ownerKey })]);
    if (alive.current) update({ queue, progress, statusError: "" });
  }
  /** Serializes mutations while retaining explicit errors and all unsaved inputs. */
  async function act(operation: () => Promise<void>): Promise<void> {
    if (live.current.busy || !alive.current) return;
    update({ busy: true, error: "", notice: "" });
    try { await operation(); } catch (error) { if (alive.current) update({ error: uiFeedback(error) }); }
    finally { if (alive.current) update({ busy: false }); }
  }
  /** Loads complete settings before enabling saves; read failures never create defaults. */
  async function load(): Promise<void> {
    await act(async () => {
      const [settings, config, listing, queue, progress, preferences] = await Promise.all([
        uiRequest({ action: "readMemorySettings", ownerKey }), uiRequest({ action: "readMemorySearchConfig", ownerKey }), uiRequest({ action: "listMemoryChats", ownerKey }), uiRequest({ action: "readMemoryAutoSaveStatus", ownerKey }), uiRequest({ action: "readMemoryRebuildProgress", ownerKey }),
        uiRequest({ action: "readGlobalMemoryPreferences" }),
      ]);
      assertMemorySettings(settings); assertSearchConfig(config);
      if (!alive.current) return;
      update({ settings, config, listing, queue, progress, automatic: preferences.autoUpdateEnabled, numbers: {
        interval: String(settings.autoSaveIntervalMinutes), embeddingBatch: String(settings.cloudEmbeddingBatchSize), rebuildWindow: String(settings.rebuildWindowMessageCount),
        keywordWeight: String(config.keywordWeight), tagWeight: String(config.tagWeight), vectorWeight: String(config.vectorWeight), edgeWeight: String(config.edgeWeight),
      } });
    });
  }
  ctx.useEffect(key + ":poll", () => {
    alive.current = true;
    let stopped = false, timer: ReturnType<typeof setTimeout>;
    /** Polls only while this exact settings page remains composed. */
    async function tick(): Promise<void> {
      try { if (!stopped && !live.current.busy && live.current.settings !== null) await status(); }
      catch { if (!stopped) update({ statusError: text("failedToReadStatus") }); }
      finally { if (!stopped) timer = setTimeout(tick, 3000); }
    }
    timer = setTimeout(tick, 3000);
    return () => { stopped = true; alive.current = false; clearTimeout(timer); };
  }, []);
  /** Patches only an authoritative settings draft that has finished loading. */
  function settingsChange(patch: Partial<MemorySettings>): void { if (live.current.settings !== null && !live.current.busy) update({ settings: { ...live.current.settings, ...patch } }); }
  /** Preserves numeric text until a validated search or save is submitted. */
  function numberChange(name: string, value: string): void { update({ numbers: { ...live.current.numbers, [name]: value } }); }
  /** Validates all configured search weights using the existing domain contract. */
  function configDraft(): MemorySearchConfig {
    if (live.current.config === null) throw new Error("检索设置尚未读取成功");
    const draft = { ...live.current.config };
    for (const [name, label] of weights) draft[name] = uiNumber(live.current.numbers[name], text(label), 0);
    assertSearchConfig(draft); return draft;
  }
  /** Uses the same validated window value for settings saves and rebuild submissions. */
  function rebuildWindow(): number {
    return uiNumber(live.current.numbers.rebuildWindow, text("windowMessageCount848"), MEMORY_REBUILD_WINDOW_RANGE.min, MEMORY_REBUILD_WINDOW_RANGE.max, true);
  }
  /** Saves settings and search configuration through the existing atomic owner operation. */
  async function save(): Promise<void> {
    await act(async () => {
      if (live.current.settings === null) throw new Error("记忆设置尚未读取成功");
      const settings = {
        ...live.current.settings,
        autoSaveIntervalMinutes: uiNumber(live.current.numbers.interval, text("checkInterval130Min"), 1, 30, true),
        cloudEmbeddingBatchSize: uiNumber(live.current.numbers.embeddingBatch, text("embeddingBatchSize"), 1, Number.MAX_SAFE_INTEGER, true),
        rebuildWindowMessageCount: rebuildWindow(),
      }, config = configDraft();
      assertMemorySettings(settings);
      const result = await uiRequest({ action: "writeMemoryOwnerSettings", ownerKey, settings, config });
      if (alive.current) update({ settings: result.settings, config: result.config, notice: text("settingsSaved") });
      await status();
    });
  }
  /** Schedules a deliberate retry for unclassified history or a remaining service failure. */
  async function retryFailed(): Promise<void> {
    const result = await uiRequest({ action: "retryFailedCandidates", ownerKey });
    if (alive.current) update({ clearFailed: false, notice: format("requeuedFailedCandidates", result.retried) });
    await status();
  }
  /** Discards only terminal jobs after a second, explicit confirmation. */
  async function dismissFailed(): Promise<void> {
    const result = await uiRequest({ action: "clearFailedCandidates", ownerKey });
    if (alive.current) update({ clearFailed: false, notice: format("clearedFailureRecords", result.cleared) });
    await status();
  }
  /** Runs the user's draft weights against the saved retrieval service. */
  async function search(): Promise<void> {
    const { query, threshold } = live.current;
    if (!query.trim()) throw new InputError(format("requiredField", text("query")));
    const result = await uiRequest({ action: "searchMemoryDebug", ownerKey, query, config: configDraft(),
      relevanceThreshold: uiNumber(threshold, text("relevanceThreshold01"), 0, 1) });
    if (alive.current) update({ result });
  }
  /** Validates the date range before scheduling any background work. */
  async function startRebuild(): Promise<void> {
    const { selected, from, to } = live.current;
    const fromInclusive = uiDate(from, false), toInclusive = uiDate(to, true);
    if (fromInclusive !== null && toInclusive !== null && fromInclusive > toInclusive) {
      throw new InputError(text("invalidDateRange"));
    }
    const progress = await uiRequest({ action: "startMemoryRebuild", ownerKey, rebuild: {
      chatIds: [...selected], windowMessageCount: rebuildWindow(), fromInclusive, toInclusive,
    } });
    if (alive.current) update({ progress, notice: text("backgroundRebuildSubmitted") });
  }
  /** Removes stale associations only when the user chooses to clean them up. */
  async function pruneBindings(): Promise<void> {
    const result = await uiRequest({ action: "pruneMissingChatBindings", ownerKey });
    const listing = await uiRequest({ action: "listMemoryChats", ownerKey });
    if (alive.current) update({ listing, notice: format("removedChatBindingsAndExtractionCandidates",
      result.removedChatIds.length, result.removedCandidateIds.length) });
  }
  const colors = ctx.MaterialTheme.colorScheme;
  const children: ComposeNode[] = [];
  if (state.settings && state.error !== "") children.push(ctx.UI.Text({ key: "memory-settings-error", text: state.error, color: ctx.MaterialTheme.colorScheme.error }));
  if (state.statusError !== "") children.push(ui.text(state.statusError));
  if (state.notice !== "") children.push(ui.text(state.notice));
  const settings = state.settings, config = state.config;
  if (settings === null || config === null || state.listing === null) children.push(ui.text(state.busy ? (text("loadingMemorySettings")) : (text("memorySettingsCouldNotBeLoaded"))), ui.button("memory-settings-retry", text("retry"), load));
  else {

    if (state.listing.missingChatIds.length > 0) children.push(
      ui.text(format("chatBindingsAreStaleAutomaticExtractionAndHistoryRebuildWillSkip", state.listing.missingChatIds.length)),
      ui.button("memory-prune-bindings", text("cleanUpStaleBindings"), () => act(pruneBindings)),
    );
    if (state.tab === "automatic") {
      const queue = state.queue;
      if (queue !== null) {
        children.push(ctx.UI.Row({ key: "memory-progress", fillMaxWidth: true, spacing: 8, verticalAlignment: "center" }, [
          ctx.UI.Icon({ name: "InfoOutline", size: 15, tint: colors.onSurfaceVariant }),
          ctx.UI.Text({ text: memoryQueueDescription(queue, state.automatic), weight: 1, fontSize: 12,
            color: colors.onSurfaceVariant }),
        ]));
        if (queue.failedCandidates > 0) {
          if (state.clearFailed) children.push(ui.text(text("clearFailedHint")));
          children.push(ui.actions(state.clearFailed ? [
            ui.button("memory-clear-failed-cancel", text("cancel"), () => update({ clearFailed: false })),
            ui.button("memory-clear-failed", text("confirmClearingFailureRecords"), () => act(dismissFailed)),
          ] : [
            ui.button("memory-retry-failed", text("retryFailedCandidates2"), () => act(retryFailed)),
            ui.button("memory-clear-failed", text("clearFailureRecords"), () => update({ clearFailed: true })),
          ]));
        }
      }
      children.push(
        satinSlider(ctx, "memory-interval", text("checkInterval130Min"), "Schedule", state.numbers.interval,
          value => numberChange("interval", value), { min: 1, max: 30, enabled: !state.busy }),
        ui.field("memory-extraction-rules", text("customMemoryExtractionRules"), settings.memoryExtractionCustomRules,
          memoryExtractionCustomRules => settingsChange({ memoryExtractionCustomRules }), 3),
        ui.section("memory-profile-options", text("userProfile"), "AccountBoxOutlined", [], [
          ui.toggle("memory-profile-auto", text("autoUpdateUserMd"), settings.profileAutoUpdateEnabled,
            profileAutoUpdateEnabled => settingsChange({ profileAutoUpdateEnabled }), undefined, "AutoAwesome"),
          ui.toggle("memory-profile-locked", text("lockUserMdAgainstModelOverwrites"), settings.profileAutoUpdateLocked,
            profileAutoUpdateLocked => settingsChange({ profileAutoUpdateLocked }), undefined, "Lock"),
        ]),
      );
    } else if (state.tab === "search") {

      for (const [name, label] of weights) {
        children.push(satinSlider(ctx, "memory-" + name, text(label), "Tune", state.numbers[name], value => numberChange(name, value),
          { min: 0, max: Math.max(10, config[name]), decimals: 2, precise: true, enabled: !state.busy }));
      }
      children.push(ui.toggle("memory-embedding", text("cloudEmbedding"), settings.cloudEmbeddingEnabled, cloudEmbeddingEnabled => settingsChange({ cloudEmbeddingEnabled })));
      if (settings.cloudEmbeddingEnabled && state.numbers.vectorWeight.trim() !== "" && Number(state.numbers.vectorWeight) === 0) {
        children.push(ctx.UI.Text({ key: "memory-embedding-zero-weight", text: text("embeddingZeroWeightHint"), color: colors.onSurface, fontWeight: "600" }));
      }
      if (settings.cloudEmbeddingEnabled) children.push(
        ui.text(text("embeddingServiceHint")),
        ui.field("memory-embedding-endpoint", text("fullEmbeddingRequestUrl"), settings.cloudEmbeddingEndpoint, cloudEmbeddingEndpoint => settingsChange({ cloudEmbeddingEndpoint })),
        ui.field("memory-embedding-model", text("embeddingModel"), settings.cloudEmbeddingModel, cloudEmbeddingModel => settingsChange({ cloudEmbeddingModel })),
        satinSlider(ctx, "memory-embedding-batch", text("embeddingBatchSize"), "Tune", state.numbers.embeddingBatch,
          value => numberChange("embeddingBatch", value), { min: 1, max: Math.max(128, settings.cloudEmbeddingBatchSize), precise: true, enabled: !state.busy }),
        ctx.UI.TextField({ key: "memory-embedding-key", decoration: ui.decoration, style: { fontSize: 13 }, label: "API Key", value: settings.cloudEmbeddingApiKey, readOnly: state.busy, isPassword: true, fillMaxWidth: true, onValueChange: cloudEmbeddingApiKey => settingsChange({ cloudEmbeddingApiKey }) }),
        ui.button("memory-embedding-rebuild", text("rebuildEmbeddingsWithSavedSettings"), () => act(async () => {
          const count = await uiRequest({ action: "rebuildMemoryEmbeddings", ownerKey });
          if (alive.current) update({ notice: format("rebuiltEmbeddingsForMemories", count) });
        })),
      );
      children.push(
        ui.text(text("retrievalDebug"), true),
        ui.field("memory-debug-query", text("query"), state.query, query => update({ query })),
        satinSlider(ctx, "memory-debug-threshold", text("relevanceThreshold01"), "Tune", state.threshold,
          threshold => update({ threshold }), { min: 0, max: 1, decimals: 2, enabled: !state.busy }),
        ui.text(text("runsARealRetrievalWithTheCurrentWeightsWithoutSavingThemVectorRe")),
        ui.button("memory-debug-search", text("searchWithCurrentWeights"), () => act(search)),
      );
      if (state.result) {
        const { candidates, memoriesInScopeCount } = state.result;
        children.push(ui.text(format("scopeHits", memoriesInScopeCount, candidates.filter(hit => hit.passedThreshold).length)));
        for (const hit of candidates) {
          const scores = format("memoryHitScores", hit.score.toFixed(4), text(hit.passedThreshold ? "hitPassedThreshold" : "hitBelowThreshold"),
            hit.keywordScore.toFixed(4), hit.tagScore.toFixed(4), hit.vectorScore.toFixed(4), hit.edgeScore.toFixed(4));
          children.push(ui.card("memory-hit:" + hit.memory.uuid, hit.memory.title, scores, []));
        }
      }
    } else {
      const progress = state.progress;
      const running = progress?.status === "preparing" || progress?.status === "running";
      children.push(
        ui.text(text("rebuildMemoriesFromChatHistoryAppendOrUpdateWhileKeepingExisting")),
        satinSlider(ctx, "memory-rebuild-window", text("windowMessageCount848"), "History", state.numbers.rebuildWindow,
          value => numberChange("rebuildWindow", value), { ...MEMORY_REBUILD_WINDOW_RANGE, enabled: !state.busy }),
        ui.field("memory-rebuild-from", text("startDateYyyyMmDdOptional"), state.from, from => update({ from })),
        ui.field("memory-rebuild-to", text("endDateYyyyMmDdOptional"), state.to, to => update({ to })),
      );
      for (const chat of state.listing.chats) {
        children.push(ctx.UI.Row({ key: "memory-rebuild-chat:" + chat.id, fillMaxWidth: true, spacing: 8, verticalAlignment: "center" }, [
          ctx.UI.Checkbox({ key: "memory-rebuild-check:" + chat.id, checked: state.selected.includes(chat.id), enabled: !state.busy && !running,
            onCheckedChange: checked => {
              const selected = new Set(live.current.selected);
              if (checked) selected.add(chat.id); else selected.delete(chat.id);
              update({ selected: [...selected] });
            } }),
          ctx.UI.Column({ weight: 1, spacing: 4 }, [ui.text(chat.title), ui.text(format("messages2", chat.messageCount))]),
        ]));
      }
      if (!state.listing.chats.length) children.push(ui.text(text("noChatsAreBoundToThisMemoryStoreYet")));
      children.push(ui.actions([
        ui.button("memory-rebuild-start", text("startRebuild"), () => act(startRebuild), !running && state.selected.length > 0),
        ui.button("memory-rebuild-cancel", text("cancelRebuild"), () => act(async () => {
          const progress = await uiRequest({ action: "cancelMemoryRebuild", ownerKey });
          if (alive.current) update({ progress });
        }), running),
        ui.button("memory-status-refresh", text("refreshStatus"), () => act(status)),
      ]));
      if (progress && progress.status !== "idle") {
        const labels: Record<string, string> = { preparing: text("preparing"), running: text("rebuilding"),
          completed: text("completed"), cancelled: text("cancelled"), failed: text("failed2") };
        children.push(ui.text(format("chatsWindowsFailed", labels[progress.status], progress.completedChats,
          progress.totalChats, progress.completedWindows, progress.totalWindows, progress.failedWindows)));
        children.push(ui.text(format("processedSourceMessages", progress.processedSourceMessages,
          progress.totalSourceMessages, progress.currentChatTitle)));
        if (progress.status === "failed" || progress.failedWindows > 0) {
          children.push(ui.text(memoryHint(progress.issue, "memoryRebuildIncomplete")));
        }
      }
    }
  }
  const tabs = [{ id: "automatic", label: text("automaticExtraction") }, { id: "search", label: text("retrieval") }, { id: "rebuild", label: text("historyRebuild") }];
  return ui.dialog("memory-settings-root", target.name + (text("memorySettings2")), ctx.UI.Column({ fillMaxSize: true }, [
    ui.tabs("memory-settings-tabs", tabs, state.tab, tab => update({ tab })),
    ui.list("memory-settings-body", children),
  ]), [ui.button("memory-settings-back", text("close"), close), ...(settings !== null && config !== null && state.listing !== null ? [ui.primary("memory-settings-save", text("save"), save)] : [])], close, "large", load, 570, "Tune");
}
