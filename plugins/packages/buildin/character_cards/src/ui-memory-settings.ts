import type { ComposeDslContext, ComposeNode } from "../../../../types/compose-dsl";
import type { MemorySettings, MemorySearchConfig, MemoryChatListing, MemoryAutoSaveStatus, MemoryRebuildProgress, MemorySearchDebug } from "./model";
import type { MemoryTarget } from "./ui-memory-workspace";
import { assertMemorySettings, assertSearchConfig, MEMORY_REBUILD_WINDOW_RANGE } from "./validation";
import { nativeUi, uiDate, uiNumber, uiRequest, uiState } from "./ui-controls";

interface SettingsState {
  settings: MemorySettings | null; config: MemorySearchConfig | null; listing: MemoryChatListing | null;
  queue: MemoryAutoSaveStatus | null; progress: MemoryRebuildProgress | null;
  tab: string; busy: boolean; error: string; statusError: string; notice: string;
  numbers: Record<string, string>; query: string; threshold: string; result: MemorySearchDebug | null;
  selected: string[]; from: string; to: string; clearFailed: boolean;
}

/** Edits owner-scoped settings and controls durable jobs without a browser form. */
export function renderMemorySettings(ctx: ComposeDslContext, target: MemoryTarget, close: () => void, key: string): ComposeNode {
  const { state, live, update } = uiState<SettingsState>(ctx, key, { settings: null, config: null, listing: null, queue: null, progress: null, tab: "automatic", busy: false, error: "", statusError: "", notice: "", numbers: {}, query: "", threshold: "0", result: null, selected: [], from: "", to: "", clearFailed: false });
  const ui = nativeUi(ctx, !state.busy), ownerKey = target.ownerKey;
  const [locale] = ctx.useState("locale", "zh");
  const en = locale.startsWith("en");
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
    try { await operation(); } catch (error) { if (alive.current) update({ error: String(error) }); }
    finally { if (alive.current) update({ busy: false }); }
  }
  /** Loads complete settings before enabling saves; read failures never create defaults. */
  async function load(): Promise<void> {
    await act(async () => {
      const [settings, config, listing, queue, progress] = await Promise.all([
        uiRequest({ action: "readMemorySettings", ownerKey }), uiRequest({ action: "readMemorySearchConfig", ownerKey }), uiRequest({ action: "listMemoryChats", ownerKey }), uiRequest({ action: "readMemoryAutoSaveStatus", ownerKey }), uiRequest({ action: "readMemoryRebuildProgress", ownerKey }),
      ]);
      assertMemorySettings(settings); assertSearchConfig(config);
      if (!alive.current) return;
      update({ settings, config, listing, queue, progress, numbers: {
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
      catch (error) { if (!stopped) update({ statusError: en ? "Failed to read status: " + String(error) : "状态读取失败：" + String(error) }); }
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
    for (const name of ["keywordWeight", "tagWeight", "vectorWeight", "edgeWeight"] as const) draft[name] = uiNumber(live.current.numbers[name], name, 0);
    assertSearchConfig(draft); return draft;
  }
  /** Uses the same validated window value for settings saves and rebuild submissions. */
  function rebuildWindow(): number {
    return uiNumber(live.current.numbers.rebuildWindow, "窗口消息数", MEMORY_REBUILD_WINDOW_RANGE.min, MEMORY_REBUILD_WINDOW_RANGE.max, true);
  }
  /** Saves settings and search configuration through the existing atomic owner operation. */
  async function save(): Promise<void> {
    await act(async () => {
      if (live.current.settings === null) throw new Error("记忆设置尚未读取成功");
      const settings = {
        ...live.current.settings,
        autoSaveIntervalMinutes: uiNumber(live.current.numbers.interval, "检查间隔", 1, 30, true),
        cloudEmbeddingBatchSize: uiNumber(live.current.numbers.embeddingBatch, "Embedding 每批条数", 1, Number.MAX_SAFE_INTEGER, true),
        rebuildWindowMessageCount: rebuildWindow(),
      }, config = configDraft();
      assertMemorySettings(settings);
      const result = await uiRequest({ action: "writeMemoryOwnerSettings", ownerKey, settings, config });
      if (alive.current) update({ settings: result.settings, config: result.config, notice: en ? "Settings saved" : "设置已保存" });
      await status();
    });
  }
  const children: ComposeNode[] = [ui.text(en ? "Memory store: " + ownerKey : "所属记忆库：" + ownerKey)];
  if (state.error !== "") children.push(ctx.UI.Text({ key: "memory-settings-error", text: state.error, color: ctx.MaterialTheme.colorScheme.error }));
  if (state.statusError !== "") children.push(ui.text(state.statusError));
  if (state.notice !== "") children.push(ui.text(state.notice));
  const settings = state.settings, config = state.config;
  if (settings === null || config === null || state.listing === null) children.push(ui.text(state.busy ? (en ? "Loading memory settings…" : "正在读取记忆设置…") : (en ? "Memory settings could not be loaded" : "记忆设置尚未读取成功")), ui.button("memory-settings-retry", en ? "Retry" : "重试", load));
  else {

    if (state.listing.missingChatIds.length > 0) children.push(ui.text(en ? `${state.listing.missingChatIds.length} chat bindings are stale; automatic extraction and history rebuild will skip them.` : `检测到 ${state.listing.missingChatIds.length} 条已失效的会话绑定，自动提取与历史重建会跳过它们。`), ui.button("memory-prune-bindings", en ? "Clean up stale bindings" : "清理失效绑定", () => act(async () => { const result = await uiRequest({ action: "pruneMissingChatBindings", ownerKey }); const listing = await uiRequest({ action: "listMemoryChats", ownerKey }); if (alive.current) update({ listing, notice: en ? `Removed ${result.removedChatIds.length} chat bindings and ${result.removedCandidateIds.length} extraction candidates` : `已清理 ${result.removedChatIds.length} 条会话绑定和 ${result.removedCandidateIds.length} 条提取候选` }); })));
    if (state.tab === "automatic") {
      const queue = state.queue;
      if (queue !== null) {
        children.push(ui.text(en ? `${queue.pendingCandidates} pending / ${queue.pendingChats} chats · ${queue.processingCandidates} processing · ${queue.failedCandidates} failed` : `待处理 ${queue.pendingCandidates} 条 / ${queue.pendingChats} 个聊天 · 处理中 ${queue.processingCandidates} · 失败 ${queue.failedCandidates}`), ui.text(queue.nextRunAtMs === 0 ? (en ? "No next check scheduled" : "尚未安排下次检查") : (en ? `Next check: in about ${queue.minutesUntilNextRun} min` : `下次检查：约 ${queue.minutesUntilNextRun} 分钟后`)));
        if (queue.lastError !== "") children.push(ui.text(en ? "Extraction failed: " + queue.lastError : "提取失败：" + queue.lastError));
        if (queue.failedCandidates > 0) children.push(ui.actions([
          ui.button("memory-retry-failed", en ? "Retry failed candidates" : "重试失败候选", () => act(async () => { const result = await uiRequest({ action: "retryFailedCandidates", ownerKey }); if (alive.current) update({ notice: en ? `Requeued ${result.retried} failed candidates` : `已重新排队 ${result.retried} 条失败候选` }); await status(); })),
          ui.button("memory-clear-failed", state.clearFailed ? (en ? "Confirm clearing failure records" : "确认清除失败记录") : (en ? "Clear failure records" : "清除失败记录"), () => state.clearFailed ? act(async () => { const result = await uiRequest({ action: "clearFailedCandidates", ownerKey }); if (alive.current) update({ clearFailed: false, notice: en ? `Cleared ${result.cleared} failure records` : `已清除 ${result.cleared} 条失败记录` }); await status(); }) : update({ clearFailed: true })),
          ...(state.clearFailed ? [ui.button("memory-clear-failed-cancel", en ? "Cancel clearing" : "取消清除", () => update({ clearFailed: false }))] : []),
        ]));
      }
      children.push(ui.text(en ? "Extraction runs automatically after at least 5 candidates accumulate; clearing failure records keeps existing memories." : "至少积累 5 个候选后自动提取；清除失败记录不会删除已有记忆。"), ui.field("memory-interval", en ? "Check interval (1–30 min)" : "检查间隔（1–30 分钟）", state.numbers.interval, value => numberChange("interval", value)), ui.field("memory-extraction-rules", en ? "Custom memory extraction rules" : "记忆提取自定义规则", settings.memoryExtractionCustomRules, memoryExtractionCustomRules => settingsChange({ memoryExtractionCustomRules }), 5), ui.toggle("memory-profile-auto", en ? "Auto-update USER.md" : "自动更新 USER.md", settings.profileAutoUpdateEnabled, profileAutoUpdateEnabled => settingsChange({ profileAutoUpdateEnabled })), ui.toggle("memory-profile-locked", en ? "Lock USER.md against model overwrites" : "锁定 USER.md，禁止模型覆盖", settings.profileAutoUpdateLocked, profileAutoUpdateLocked => settingsChange({ profileAutoUpdateLocked })));
    } else if (state.tab === "search") {

      for (const [name, label] of [["keywordWeight", en ? "Keyword weight" : "关键词权重"], ["tagWeight", en ? "Tag weight" : "标签权重"], ["vectorWeight", en ? "Vector weight" : "向量权重"], ["edgeWeight", en ? "Link weight" : "关系权重"]] as const) children.push(ui.field("memory-" + name, label, state.numbers[name], value => numberChange(name, value)));
      children.push(ui.toggle("memory-embedding", en ? "Cloud embedding" : "云端 Embedding", settings.cloudEmbeddingEnabled, cloudEmbeddingEnabled => settingsChange({ cloudEmbeddingEnabled })));
      if (settings.cloudEmbeddingEnabled) children.push(
        ui.text(en ? "Search text and memory text are sent to the configured service. After changing the service URL, model, key or batch size, save before rebuilding. The batch size must not exceed the provider's per-request limit." : "搜索文本与记忆文本会发送至指定服务。修改服务地址、模型、密钥或每批条数后，请先保存再重建。每批条数应不超过服务商的单次上限。"),
        ui.field("memory-embedding-endpoint", en ? "Full embedding request URL" : "Embedding 完整请求地址", settings.cloudEmbeddingEndpoint, cloudEmbeddingEndpoint => settingsChange({ cloudEmbeddingEndpoint })),
        ui.field("memory-embedding-model", en ? "Embedding model" : "Embedding 模型", settings.cloudEmbeddingModel, cloudEmbeddingModel => settingsChange({ cloudEmbeddingModel })),
        ui.field("memory-embedding-batch", en ? "Embedding batch size" : "Embedding 每批条数", state.numbers.embeddingBatch, value => numberChange("embeddingBatch", value)),
        ctx.UI.TextField({ key: "memory-embedding-key", label: "API Key", value: settings.cloudEmbeddingApiKey, enabled: !state.busy, isPassword: true, fillMaxWidth: true, onValueChange: cloudEmbeddingApiKey => settingsChange({ cloudEmbeddingApiKey }) }),
        ui.button("memory-embedding-rebuild", en ? "Rebuild embeddings with saved settings" : "使用已保存设置重建 Embedding", () => act(async () => {
          const count = await uiRequest({ action: "rebuildMemoryEmbeddings", ownerKey });
          if (alive.current) update({ notice: en ? `Rebuilt embeddings for ${count} memories` : `已重建 ${count} 条记忆的 Embedding` });
        })),
      );
      children.push(ui.text(en ? "Retrieval debug" : "检索调试", true), ui.field("memory-debug-query", en ? "Query" : "查询", state.query, query => update({ query })), ui.field("memory-debug-threshold", en ? "Relevance threshold (0–1)" : "相关性阈值（0–1）", state.threshold, threshold => update({ threshold })), ui.text(en ? "Runs a real retrieval with the current weights without saving them; vector retrieval uses the saved service settings." : "使用当前权重执行真实检索，不保存权重；向量检索使用已保存的服务配置。"), ui.button("memory-debug-search", en ? "Search with current weights" : "使用当前权重检索", () => act(async () => { const result = await uiRequest({ action: "searchMemoryDebug", ownerKey, query: live.current.query, config: configDraft(), relevanceThreshold: uiNumber(live.current.threshold, "相关性阈值", 0, 1) }); if (alive.current) update({ result }); })));
      if (state.result !== null) { children.push(ui.text(en ? `Scope ${state.result.memoriesInScopeCount} · Hits ${state.result.candidates.filter(hit => hit.passedThreshold).length}` : `范围 ${state.result.memoriesInScopeCount} 条 · 命中 ${state.result.candidates.filter(hit => hit.passedThreshold).length} 条`)); for (const hit of state.result.candidates) children.push(ui.card("memory-hit:" + hit.memory.uuid, hit.memory.title, en ? `Total ${hit.score.toFixed(4)} · ${hit.passedThreshold ? "Passed" : "Below threshold"}\nKeyword ${hit.keywordScore.toFixed(4)} · Tag ${hit.tagScore.toFixed(4)} · Vector ${hit.vectorScore.toFixed(4)} · Link ${hit.edgeScore.toFixed(4)}` : `总分 ${hit.score.toFixed(4)} · ${hit.passedThreshold ? "命中" : "未过阈值"}\n关键词 ${hit.keywordScore.toFixed(4)} · 标签 ${hit.tagScore.toFixed(4)} · 向量 ${hit.vectorScore.toFixed(4)} · 关系 ${hit.edgeScore.toFixed(4)}`, [])); }
    } else {
      const progress = state.progress, running = progress !== null && (progress.status === "preparing" || progress.status === "running");
      children.push(ui.text(en ? "Rebuild memories from chat history: append or update while keeping existing memories. Closing this page does not stop the background job." : "从聊天历史重建记忆：追加或更新，保留现有记忆。关闭此页不会终止后台任务。"), ui.field("memory-rebuild-window", en ? "Window message count (8–48)" : "窗口消息数（8–48）", state.numbers.rebuildWindow, value => numberChange("rebuildWindow", value)), ui.field("memory-rebuild-from", en ? "Start date (YYYY-MM-DD, optional)" : "开始日期（YYYY-MM-DD，可留空）", state.from, from => update({ from })), ui.field("memory-rebuild-to", en ? "End date (YYYY-MM-DD, optional)" : "结束日期（YYYY-MM-DD，可留空）", state.to, to => update({ to })));
      for (const chat of state.listing.chats) children.push(ctx.UI.Row({ key: "memory-rebuild-chat:" + chat.id, fillMaxWidth: true, spacing: 8, verticalAlignment: "center" }, [ctx.UI.Checkbox({ key: "memory-rebuild-check:" + chat.id, checked: state.selected.includes(chat.id), enabled: !state.busy && !running, onCheckedChange: checked => update({ selected: checked ? [...new Set([...live.current.selected, chat.id])] : live.current.selected.filter(id => id !== chat.id) }) }), ctx.UI.Column({ weight: 1, spacing: 4 }, [ui.text(chat.title), ui.text(en ? `${chat.messageCount} messages` : `${chat.messageCount} 条消息`)])]));
      if (state.listing.chats.length === 0) children.push(ui.text(en ? "No chats are bound to this memory store yet" : "此记忆库暂无绑定聊天"));
      children.push(ui.actions([ui.button("memory-rebuild-start", en ? "Start rebuild" : "开始重建", () => act(async () => { const value = live.current, fromInclusive = uiDate(value.from, false), toInclusive = uiDate(value.to, true); if (fromInclusive !== null && toInclusive !== null && fromInclusive > toInclusive) throw new Error("开始日期不能晚于结束日期"); const result = await uiRequest({ action: "startMemoryRebuild", ownerKey, rebuild: { chatIds: [...value.selected], windowMessageCount: rebuildWindow(), fromInclusive, toInclusive } }); if (alive.current) update({ progress: result, notice: en ? "Background rebuild submitted" : "后台重建任务已提交" }); }), !running && state.selected.length > 0), ui.button("memory-rebuild-cancel", en ? "Cancel rebuild" : "取消重建", () => act(async () => { const progress = await uiRequest({ action: "cancelMemoryRebuild", ownerKey }); if (alive.current) update({ progress }); }), running), ui.button("memory-status-refresh", en ? "Refresh status" : "刷新状态", () => act(status))]));
      if (progress !== null) { const labels: Record<string, string> = en ? { idle: "Not started", preparing: "Preparing", running: "Rebuilding", completed: "Completed", cancelled: "Cancelled", failed: "Failed" } : { idle: "未开始", preparing: "准备中", running: "重建中", completed: "已完成", cancelled: "已取消", failed: "失败" }; children.push(ui.text(en ? `${labels[progress.status] ?? progress.status} · Chats ${progress.completedChats}/${progress.totalChats} · Windows ${progress.completedWindows}/${progress.totalWindows} · Failed ${progress.failedWindows}` : `${labels[progress.status] ?? progress.status} · 聊天 ${progress.completedChats}/${progress.totalChats} · 窗口 ${progress.completedWindows}/${progress.totalWindows} · 失败 ${progress.failedWindows}`), ui.text(en ? `Processed source messages ${progress.processedSourceMessages}/${progress.totalSourceMessages} · ${progress.currentChatTitle}` : `已处理源消息 ${progress.processedSourceMessages}/${progress.totalSourceMessages} · ${progress.currentChatTitle}`)); if (progress.lastError !== "") children.push(ui.text(progress.lastError)); }
    }

  }
  const tabs = [{ id: "automatic", label: en ? "Automatic extraction" : "自动提取" }, { id: "search", label: en ? "Retrieval" : "检索" }, { id: "rebuild", label: en ? "History rebuild" : "历史重建" }];
  return ui.dialog("memory-settings-root", target.name + (en ? " · Memory settings" : " · 记忆设置"), ctx.UI.Column({ fillMaxSize: true }, [
    ctx.UI.PrimaryTabRow({ key: "memory-settings-tabs", fillMaxWidth: true, selectedTabIndex: tabs.findIndex(tab => tab.id === state.tab), tabs: tabs.map(tab => ctx.UI.Tab({ key: "memory-settings-tabs:" + tab.id, selected: state.tab === tab.id, enabled: !state.busy, onClick: () => update({ tab: tab.id }) }, ctx.UI.Text({ text: tab.label, style: "titleSmall" }))) }),
    ui.list("memory-settings-body", children),
  ]), [ui.button("memory-settings-back", en ? "Close" : "关闭", close), ...(settings !== null && config !== null && state.listing !== null ? [ui.primary("memory-settings-save", en ? "Save" : "保存", save)] : [])], close, "large", load);
}
