import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { Memory, MemoryGraphPage, MemoryLink, MemorySearchDebug } from "./model";
import { uiFeedback, InputError } from "./ui-feedback";
import { nativeUi, readUiImport, uiNumber, uiRequest, uiState } from "./ui-controls";
import { renderMemoryGraph } from "./ui-memory-graph";
import { renderMemorySettings } from "./ui-memory-settings";
import { text, format } from "./lang.js";

export interface MemoryTarget { ownerKey: string; name: string; initial?: "browse" | "profile" | "settings" }
interface MemoryDraft { originalTitle: string | null; title: string; content: string; contentType: string; source: string; credibility: string; importance: string; alwaysInject: boolean; folderPath: string; tags: string }
interface LinkDraft { id: string | null; sourceTitle: string; targetTitle: string; linkType: string; weight: string; description: string }
type MemoryPanel = { type: "memory"; advanced: boolean; draft: MemoryDraft } | { type: "link"; draft: LinkDraft }
  | { type: "profile"; content: string; loaded: boolean }
  | { type: "import"; strategy: "SKIP" | "UPDATE" | "CREATE_NEW"; content: string }
  | { type: "export"; content: string; name: string }
  | { type: "delete-memory"; title: string } | { type: "delete-link"; id: string }  | { type: "settings" };
interface WorkspaceState { data: MemoryGraphPage | null; panel: MemoryPanel | null; busy: boolean; error: string; notice: string; query: string; appliedQuery: string; folders: string[]; folder: string; forcedOnly: boolean; page: number; searchResult: MemorySearchDebug | null; selected: string | null; selectedEdge: string | null; linkSource: string | null; linking: boolean; panelSequence: number }

export const MEMORY_GRAPH_PAGE_SIZE = 200;
export const MEMORY_GRAPH_EDGE_LIMIT = 1000;

/** Provides native memory browsing, editing and tools with an optional read-only web canvas. */
export function renderMemoryWorkspace(ctx: ComposeDslContext, target: MemoryTarget, close: () => void, instance: string): ComposeNode {
  const key = instance + ":" + target.ownerKey;
  const { state, live, update } = uiState<WorkspaceState>(ctx, key, { data: null, panel: target.initial === "settings" ? { type: "settings" } : target.initial === "profile" ? { type: "profile", content: "", loaded: false } : null, busy: false, error: "", notice: "", query: "", appliedQuery: "", folders: [], folder: "*", forcedOnly: false, page: 0, searchResult: null, selected: null, selectedEdge: null, linkSource: null, linking: false, panelSequence: 0 });
  const ui = nativeUi(ctx, !state.busy), ownerKey = target.ownerKey;
  const alive = ctx.useRef(key + ":alive", true);
  ctx.useEffect(key + ":lifetime", () => { alive.current = true; return () => { alive.current = false; }; }, []);
  /** Serializes operations and ignores completion after this owner has left the composition. */
  async function act(operation: () => Promise<void>): Promise<void> {
    if (live.current.busy || !alive.current) return;
    update({ busy: true, error: "", notice: "" });
    try { await operation(); } catch (error) { if (alive.current) update({ error: uiFeedback(error, live.current.panel?.type === "import" ? "importFileFailed" : "actionFailed") }); }
    finally { if (alive.current) update({ busy: false }); }
  }
  /** Opens a fresh native panel and removes the graph WebView from the tree. */
  function open(panel: MemoryPanel): void { update({ panel, panelSequence: live.current.panelSequence + 1, error: "" }); }
  /** Returns to the existing browse filters without reconstructing service state. */
  function back(): void { if (live.current.busy) return; if (target.initial !== undefined && target.initial !== "browse" && live.current.data === null) close(); else update({ panel: null, error: "" }); }
  /** Loads one filtered database page, retaining production search rank. */
  async function refresh(page = live.current.page): Promise<void> {
    const current = live.current, query = current.query.trim();
    const filters = { ownerKey, folderPath: current.folder === "*" ? null : current.folder, ...(current.forcedOnly ? { alwaysInject: true } : {}) };
    const result = query === "" ? null : await uiRequest({ action: "previewMemorySearch", ...filters, query });
    const data = await uiRequest({ action: "graph", ...filters, offset: page * MEMORY_GRAPH_PAGE_SIZE, limit: MEMORY_GRAPH_PAGE_SIZE, ids: result?.candidates.map(hit => hit.memory.id) });
    const folders = await uiRequest({ action: "listMemoryFolders", ownerKey });
    if (alive.current) update({ data, folders, page, searchResult: result, appliedQuery: query, selected: null, selectedEdge: null, linkSource: null });
  }
  /** Loads profile content before it can be written, never saving an unread empty draft. */
  async function profile(): Promise<void> {
    open({ type: "profile", content: "", loaded: false });
    await act(async () => { const result = await uiRequest({ action: "readUser", ownerKey }); if (alive.current) update({ panel: { type: "profile", content: result.content, loaded: true } }); });
  }
  /** Loads the canonical owner once when entering this workspace. */
  async function load(): Promise<void> { if (target.initial === "profile") { await profile(); return; } if (target.initial === "settings" || live.current.data !== null) return; await act(() => refresh(0)); }
  /** Builds a memory draft without changing the original record until explicit save. */
  function editMemory(item: Memory | null): void {
    open({ type: "memory", advanced: false, draft: item === null ? { originalTitle: null, title: "", content: "", contentType: "text/plain", source: "manual", credibility: "0.5", importance: "0.5", alwaysInject: false, folderPath: live.current.folder === "*" ? "" : live.current.folder, tags: "" } : { originalTitle: item.title, title: item.title, content: item.content, contentType: item.contentType, source: item.source, credibility: String(item.credibility), importance: String(item.importance), alwaysInject: item.alwaysInject, folderPath: item.folderPath ?? "", tags: item.tags.map(tag => tag.name).join(",") } });
  }
  /** Stages a new relationship between explicitly selected memories. */
  function newLink(sourceTitle = "", targetTitle = ""): void { open({ type: "link", draft: { id: null, sourceTitle, targetTitle, linkType: "related", weight: "1", description: "" } }); }
  /** Resolves an existing relationship through its full domain record. */
  async function editLink(id: string): Promise<void> {
    await act(async () => {
      const link: MemoryLink = await uiRequest({ action: "readMemoryLink", ownerKey, linkId: id });
      if (!alive.current) return;
      const source = live.current.data?.items.find(item => item.id === link.sourceMemoryId), destination = live.current.data?.items.find(item => item.id === link.targetMemoryId);
      if (source === undefined || destination === undefined) throw new Error("记忆关系端点不存在");
      open({ type: "link", draft: { id, sourceTitle: source.title, targetTitle: destination.title, linkType: link.type_, weight: String(link.weight), description: link.description } });
    });
  }
  /** Handles graph or list selections locally; two-node linking opens a native form. */
  function select(kind: "memory" | "edge", id: string): void {
    if (live.current.busy || live.current.panel !== null) return;
    if (kind === "edge") { update({ selected: null, selectedEdge: id }); return; }
    if (!live.current.linking) { update({ selected: id, selectedEdge: null }); return; }
    const first = live.current.linkSource;
    if (first === null) { update({ linkSource: id }); return; }
    if (first === id) return;
    const source = live.current.data?.items.find(item => item.uuid === first), destination = live.current.data?.items.find(item => item.uuid === id);
    if (source === undefined || destination === undefined) throw new Error("记忆节点不存在");
    newLink(source.title, destination.title);
  }
  /** Updates a memory draft from its current state rather than a stale field closure. */
  function memoryChange(patch: Partial<MemoryDraft>): void { const panel = live.current.panel; if (!live.current.busy && panel?.type === "memory") update({ panel: { ...panel, draft: { ...panel.draft, ...patch } } }); }
  /** Updates a relationship draft without changing its fixed persisted endpoints. */
  function linkChange(patch: Partial<LinkDraft>): void { const panel = live.current.panel; if (!live.current.busy && panel?.type === "link") update({ panel: { ...panel, draft: { ...panel.draft, ...patch } } }); }
  /** Commits one native draft through the same validated service used by tools. */
  async function saveMemory(): Promise<void> {
    await act(async () => { const panel = live.current.panel; if (panel?.type !== "memory") return; const draft = panel.draft;
      if (!draft.title.trim()) throw new InputError(format("requiredField", text("name")));
      await uiRequest({ action: "saveMemory", ownerKey, ...draft,
        credibility: uiNumber(draft.credibility, text("credibility"), 0, 1),
        importance: uiNumber(draft.importance, text("importance"), 0, 1),
      });
      await refresh(0); if (alive.current) update({ panel: null, notice: text("memorySaved") });
    });
  }
  /** Commits a complete relationship and preserves service-assigned identities. */
  async function saveLink(): Promise<void> {
    await act(async () => { const panel = live.current.panel; if (panel?.type !== "link") return; const draft = panel.draft, weight = uiNumber(draft.weight, text("linkWeight"), 0, 1);
      if (draft.linkType.trim() === "" || draft.sourceTitle === "" || draft.targetTitle === "" || draft.sourceTitle === draft.targetTitle) throw new InputError(text("invalidLink"));
      await uiRequest(draft.id === null ? { action: "createLink", ownerKey, sourceTitle: draft.sourceTitle, targetTitle: draft.targetTitle, linkType: draft.linkType, weight, description: draft.description } : { action: "updateLink", ownerKey, linkId: draft.id, linkType: draft.linkType, weight, description: draft.description });
      await refresh(); if (alive.current) update({ panel: null, linking: false, notice: text("linkSaved") });
    });
  }
  /** Renders all mutation and transfer forms using native fields. */
  function panelBody(panel: Exclude<MemoryPanel, { type: "settings" }>): ComposeNode[] {
    switch (panel.type) {
      case "memory": {
        const draft = panel.draft;
        return [
          ui.text(text(draft.originalTitle === null ? "newMemory" : "editMemory"), true),
          ui.field("memory-title", text("title"), draft.title, title => memoryChange({ title })),
          ui.field("memory-content", text("content"), draft.content, content => memoryChange({ content }), 5),
          ui.field("memory-tags", text("tagsCommaSeparated"), draft.tags, tags => memoryChange({ tags })),
          ui.actionTile("memory-advanced", ctx.UI.Icon({ name: "Tune", size: 15 }), text("advancedMemoryOptions"), undefined,
            [ctx.UI.Icon({ name: panel.advanced ? "KeyboardArrowUp" : "KeyboardArrowDown", size: 18 })], () => {
              const current = live.current.panel;
              if (current?.type === "memory") update({ panel: { ...current, advanced: !current.advanced } });
            }),
          ...(panel.advanced ? [
            ui.field("memory-folder", text("folder"), draft.folderPath, folderPath => memoryChange({ folderPath })),
            ctx.UI.Row({ key: "memory-metadata", fillMaxWidth: true, spacing: 12 }, [
              ctx.UI.Box({ weight: 1 }, ui.field("memory-content-type", text("contentType"), draft.contentType, contentType => memoryChange({ contentType }))),
              ctx.UI.Box({ weight: 1 }, ui.field("memory-source", text("source"), draft.source, source => memoryChange({ source }))),
            ]),
            ui.score("memory-credibility", text("credibility"), draft.credibility, credibility => memoryChange({ credibility })),
            ui.score("memory-importance", text("importance"), draft.importance, importance => memoryChange({ importance })),
            ui.toggle("memory-always-inject", text("alwaysInjectMemory"), draft.alwaysInject, alwaysInject => memoryChange({ alwaysInject }), text("alwaysInjectMemoryHint"), "PushPin"),
          ] : []),
          ui.primary("memory-save", text("save"), saveMemory),
        ];
      }
      case "link": {
        const draft = panel.draft, options = (state.data?.items ?? []).map(item => ({ id: item.title, label: item.title }));
        return [ui.text(draft.id === null ? (text("newMemoryLink")) : (text("editMemoryLink")), true), ...(draft.id === null ? [ui.choose("link-source", text("sourceMemory"), draft.sourceTitle, options, sourceTitle => linkChange({ sourceTitle })), ui.choose("link-target", text("targetMemory"), draft.targetTitle, options, targetTitle => linkChange({ targetTitle }))] : [ui.text(draft.sourceTitle + " → " + draft.targetTitle)]), ui.field("link-type", text("linkType"), draft.linkType, linkType => linkChange({ linkType })), ui.score("link-weight", text("strength01"), draft.weight, weight => linkChange({ weight })), ui.field("link-description", text("description"), draft.description, description => linkChange({ description }), 3), ui.primary("link-save", text("save"), saveLink)];
      }
      case "profile": return [ui.text(text("userProfileUserMd"), true), ...(panel.loaded ? [ui.primary("memory-profile-save", text("save"), () => act(async () => { const current = live.current.panel; if (current?.type !== "profile" || !current.loaded) throw new Error("用户资料尚未读取成功"); await uiRequest({ action: "writeUser", ownerKey, content: current.content }); if (alive.current) { if (live.current.data === null) close(); else update({ panel: null, notice: text("userProfileSaved") }); } }))] : [ui.text(state.busy ? (text("loadingUserProfile")) : (text("failedToLoadUserProfile"))), ui.button("memory-profile-retry", text("retry"), profile)])];
      case "import": return [ui.text(text("importMemoryJson"), true), ui.choose("memory-import-strategy", text("duplicateUuidHandling"), panel.strategy, [{ id: "SKIP", label: text("skip") }, { id: "UPDATE", label: text("update") }, { id: "CREATE_NEW", label: text("createNewMemory") }], strategy => update({ panel: { ...panel, strategy: strategy as "SKIP" | "UPDATE" | "CREATE_NEW" } })), ui.text(text("chooseAJsonBackupExportedFromAMemoryStoreMemoriesLinksDocumentCh")), ui.primary("memory-import-submit", text("chooseJsonFileAndImport"), () => act(async () => { const current = live.current.panel; if (current?.type !== "import") return; const imported = await readUiImport(ctx); if (imported === null) return; const result = await uiRequest({ action: "importMemory", ownerKey, content: imported.content, strategy: current.strategy }); await refresh(); if (alive.current) update({ panel: null, notice: format("addedUpdatedSkippedLinks", result.result.newMemories, result.result.updatedMemories, result.result.skippedMemories, result.result.newLinks) }); }))];
      case "export": return [ui.text(text("exportJson"), true), ctx.UI.TextField({ key: "memory-export-content", label: text("jsonContent"), value: panel.content, readOnly: true, onValueChange: () => {}, fillMaxWidth: true, minLines: 16, maxLines: 24 }), ui.text(text("containsTheFullRecordsOfTheCurrentMemoryStorePlusUserMdTapSaveFi")), ui.primary("memory-export-save", text("saveFile"), () => act(async () => { const current = live.current.panel; if (current?.type !== "export") return; const result = await ctx.saveFile({ suggestedName: current.name, content: current.content, mimeType: "application/json", extensions: ["json"] }); if (!result.cancelled && alive.current) update({ panel: null, notice: text("fileExported") }); }))];
      case "delete-memory": return [ui.text(format("deleteMemoryAndItsLinks", panel.title)), ui.primary("memory-delete-confirm", text("delete2"), () => act(async () => { await uiRequest({ action: "deleteMemory", ownerKey, title: panel.title }); await refresh(0); if (alive.current) update({ panel: null, notice: text("memoryDeleted") }); }))];
      case "delete-link": return [ui.text(text("deleteThisMemoryLink")), ui.primary("link-delete-confirm", text("delete2"), () => act(async () => { await uiRequest({ action: "deleteLink", ownerKey, linkId: panel.id }); await refresh(); if (alive.current) update({ panel: null, notice: text("linkDeleted") }); }))];

    }
  }
  /** Executes search with native controls and the production retrieval service. */
  async function search(): Promise<void> { await act(() => refresh(0)); }
  const messages: ComposeNode[] = [];
  if (state.error !== "") messages.push(ctx.UI.Text({ key: "memory-workspace-error", text: state.error, color: ctx.MaterialTheme.colorScheme.error }));
  if (state.notice !== "") messages.push(ui.text(state.notice));
  const layers: ComposeNode[] = [];
  const direct = target.initial !== undefined && target.initial !== "browse" && state.data === null;
  if (!direct) {
    const data = state.data;
    const page = state.page, projection = data;
    const selected = data?.items.find(item => item.uuid === state.selected), edge = data?.graph.edges.find(item => item.id === state.selectedEdge);
    const header = ctx.UI.Row({ fillMaxWidth: true, paddingHorizontal: 12, paddingVertical: 8, spacing: 8, verticalAlignment: "center" }, [
      ui.iconButton("memory-workspace-back", text("close"), "ArrowBack", close), ctx.UI.Column({ weight: 1 }, [ctx.UI.Text({ text: text("memoryGraph"), fontSize: 18, fontWeight: "600" }), ctx.UI.Text({ text: target.name, fontSize: 12, color: ctx.MaterialTheme.colorScheme.onSurfaceVariant, maxLines: 1, overflow: "ellipsis" })]),
      ui.menu("memory-more", text("moreActions"), "MoreVert", [
        { key: "memory-settings-open", label: text("memorySettings"), name: "Tune", action: () => open({ type: "settings" }) },
        { key: "memory-refresh", label: text("refresh"), name: "Refresh", enabled: data !== null, action: () => act(() => refresh(0)) },
        { key: "memory-import", label: text("importMemoryJson"), name: "Upload", enabled: data !== null, action: () => open({ type: "import", strategy: "SKIP", content: "" }) },
        { key: "memory-export", label: text("exportMemoryJson"), name: "Download", enabled: data !== null, action: () => act(async () => { const result = await uiRequest({ action: "exportMemory", ownerKey }); if (alive.current) open({ type: "export", name: "memory-backup.json", content: result.content }); }) },
      ], true),
    ]);
    let body: ComposeNode;
    if (data === null || projection === null) body = ui.list("memory-loading", [...messages, ui.text(state.busy ? (text("loadingMemoryGraph2")) : (text("memoryGraphFailedToLoadEditingIsDisabled"))), ui.button("memory-load-retry", text("retry"), () => act(() => refresh(0)))]);
    else {
      const folders = [...new Set(["", ...state.folders])].sort();
      const filters = ctx.UI.Column({ fillMaxWidth: true, paddingHorizontal: 12, paddingBottom: 10, spacing: 8 }, [
        ctx.UI.Row({ fillMaxWidth: true, height: 40, verticalAlignment: "center", spacing: 4, modifier: ctx.Modifier.clip({ cornerRadius: 12 }).background(ctx.MaterialTheme.colorScheme.surfaceContainerHigh) }, [ui.iconButton("memory-search", text("search"), "Search", search), ctx.UI.TextField({ key: "memory-search-query", placeholder: text("searchMemories"), decoration: { borderless: true, isDense: true, contentPadding: { horizontal: 4, vertical: 8 } }, style: { fontSize: 14 }, value: state.query, readOnly: state.busy, singleLine: true, imeAction: "search", weight: 1, onValueChange: query => update({ query }), onSubmitted: query => { if (live.current.busy) return; update({ query }); return search(); } }), ui.iconButton("memory-search-clear", text("clearSearch"), "Close", () => { update({ query: "" }); return search(); })]),
        ctx.UI.FlowRow({ fillMaxWidth: true, itemVerticalAlignment: "center", spacing: 8, runSpacing: 4 }, [
          ui.choose("memory-folder-filter", text("folder"), state.folder, [{ id: "*", label: text("allFolders") }, ...folders.map(folder => ({ id: folder, label: folder === "" ? text("rootFolder") : folder }))], folder => { update({ folder }); return search(); }, true),
          ctx.UI.FilterChip({ key: "memory-forced-filter", selected: state.forcedOnly, enabled: !state.busy, label: ctx.UI.Text({ text: text("filterAlwaysInject") }), onClick: () => {
            update({ forcedOnly: !live.current.forcedOnly, linking: false, linkSource: null }); return search();
          } }),
          ctx.UI.FilterChip({ key: "memory-graph-link-mode", selected: state.linking, enabled: !state.busy && data.items.length > 1, label: ctx.UI.Text({ text: text("link") }), onClick: () => update({ linking: !live.current.linking, linkSource: null }) }),
        ]),
        ...(state.searchResult ? [ctx.UI.Text({ text: format("simulatedChatRetrievalThresholdMemoryInjectionCountLimitApplied", state.searchResult.relevanceThreshold), fontSize: 12, color: ctx.MaterialTheme.colorScheme.onSurfaceVariant })] : []),
        ...(state.linking ? [ui.text(state.linkSource === null ? (text("selectTwoMemoriesToLinkSelectTheSourceMemory")) : (text("selectTheTargetMemory")))] : []),
        ...(state.panel === null ? messages : []),
      ]);
      const details: ComposeNode[] = [];
      if (selected !== undefined) {
        details.push(ui.text(text("memoryDetails")), ui.text((selected.alwaysInject ? "★ " : "") + selected.title, true), ui.text(format("memoryEntryMeta", selected.contentType === "text/plain" ? text("contentTypePlainText") : selected.contentType, selected.source === "manual" ? text("sourceManualEntry") : selected.source, selected.credibility.toFixed(2), selected.importance.toFixed(2))), ...(selected.alwaysInject ? [ui.text(text("alwaysInjected"))] : []), ui.text(selected.content), ui.actions([ui.button("memory-edit-selected", text("edit"), () => editMemory(selected)), ui.button("memory-delete-selected", text("delete"), () => open({ type: "delete-memory", title: selected.title }))]));
        for (const relation of data.graph.edges.filter(item => item.sourceId === selected.uuid || item.targetId === selected.uuid)) details.push(ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center" }, [ctx.UI.Text({ text: `${relation.label ?? ""} · ${relation.weight.toFixed(2)}`, weight: 1 }), ui.iconButton("link-delete:" + relation.id, text("deleteLink"), "DeleteOutline", () => open({ type: "delete-link", id: relation.id }))]));
      } else if (edge !== undefined) details.push(ui.text(text("linkDetails")), ui.text(text("memoryLink"), true), ui.text(edge.label ?? ""), ui.text((text("strength")) + edge.weight.toFixed(2)), ui.text(String(edge.metadata.description ?? "")), ui.actions([ui.button("link-edit-selected", text("editLink"), () => editLink(edge.id)), ui.button("link-delete-selected", text("deleteLink"), () => open({ type: "delete-link", id: edge.id }))]));
      const scores = new Map(state.searchResult?.candidates.map(hit => [hit.memory.uuid, hit]) ?? []);
      const items = projection.items.map((item, index) => {
        const hit = scores.get(item.uuid);
        return ctx.UI.Row({ key: "memory-select:" + item.uuid, fillMaxWidth: true, verticalAlignment: "center", spacing: 10, padding: 10, backgroundShape: { cornerRadius: 10 }, background: selected?.uuid === item.uuid ? ctx.MaterialTheme.colorScheme.primary.copy({ alpha: 0.10 }) : ctx.MaterialTheme.colorScheme.surface, onClick: () => select("memory", item.uuid) }, [ctx.UI.Icon({ name: selected?.uuid === item.uuid ? "Check" : "PsychologyOutlined", size: 22 }), ctx.UI.Column({ weight: 1 }, [ctx.UI.Text({ text: (hit ? `${index + 1}. ` : "") + (item.alwaysInject ? "★ " : "") + item.title, fontSize: 13, fontWeight: "500" }), ...(item.alwaysInject ? [ctx.UI.Text({ text: text("alwaysInjected"), fontSize: 11, color: ctx.MaterialTheme.colorScheme.primary })] : []), ctx.UI.Text({ text: item.content.slice(0, 160), fontSize: 12, color: ctx.MaterialTheme.colorScheme.onSurfaceVariant, maxLines: 2, overflow: "ellipsis" }), ...(hit ? [ctx.UI.Text({ text: format("relevanceKeywordTagSemanticLink", hit.score.toFixed(4), hit.keywordScore.toFixed(4), hit.tagScore.toFixed(4), hit.vectorScore.toFixed(4), hit.edgeScore.toFixed(4)), fontSize: 11, color: ctx.MaterialTheme.colorScheme.onSurfaceVariant })] : [])])]);
      });
      const total = data.total, pages = Math.max(1, Math.ceil(total / MEMORY_GRAPH_PAGE_SIZE));
      async function changePage(next: number): Promise<void> { await act(() => refresh(next)); }
      const inspector = ctx.UI.Column({ key: "memory-inspector", weight: 2, fillMaxWidth: true, modifier: ctx.Modifier.background(ctx.MaterialTheme.colorScheme.surfaceContainer) }, [
        ctx.UI.Row({ fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 6, verticalAlignment: "center", spacing: 6 }, [ctx.UI.Text({ text: state.searchResult ? (format("searchResultsSortedByRelevance", total)) : (format("memories", total)), fontSize: 14, fontWeight: "600", weight: 1 }), ...(pages > 1 ? [ui.button("memory-page-previous", text("previous"), () => changePage(page - 1), page > 0), ui.text(`${page + 1}/${pages}`), ui.button("memory-page-next", text("next"), () => changePage(page + 1), page + 1 < pages)] : [])]),
        ...(total > MEMORY_GRAPH_PAGE_SIZE ? [ctx.UI.Text({ text: format("graphAndListShowItemsChangePagesToSeeMoreMemories", page * MEMORY_GRAPH_PAGE_SIZE + 1, Math.min(total, (page + 1) * MEMORY_GRAPH_PAGE_SIZE)), fontSize: 12, paddingHorizontal: 16 })] : []),
        ...(projection.graph.edges.length === MEMORY_GRAPH_EDGE_LIMIT ? [ui.text(format("thisPageShowsAtMostLinksOnlyLinksWithinTheCurrentPageAreShown", MEMORY_GRAPH_EDGE_LIMIT))] : []),
        ui.list("memory-inspector-list", [...details, ...items, ...(items.length === 0 ? [ui.text(state.searchResult ? (text("noMemoriesMetTheChatRetrievalThreshold")) : (text("noMatchingMemories")))] : [])]),
      ]);
      const canvas = ctx.UI.Box({ key: "memory-canvas", weight: 3, fillMaxWidth: true }, [
        ...(state.panel === null ? [renderMemoryGraph(ctx, key + ":canvas", { data: projection, selected: state.linkSource ?? state.selected, selectedEdge: state.selectedEdge, theme: ctx.Theme.getCurrent() }, {
          loading: text("loadingMemoryGraph"), zoomIn: text("zoomIn"),
          zoomOut: text("zoomOut"), fit: text("fitToCanvas"),
        }, select, () => update({ error: text("memoryGraphFailedToLoadEditingIsDisabled") }))] : []),
        ctx.UI.Box({ modifier: ctx.Modifier.align("bottomEnd"), padding: 16 }, ctx.UI.FloatingActionButton({ key: "memory-create", shape: { cornerRadius: 16 }, icon: "Add", text: text("newMemory"), onClick: () => editMemory(null) })),
      ]);
      body = ctx.UI.Column({ fillMaxSize: true }, [filters, ...(state.busy ? [ctx.UI.LinearProgressIndicator({ fillMaxWidth: true })] : []), canvas, inspector]);
    }
    layers.push(ctx.UI.Surface({ key: "memory-graph-page", fillMaxSize: true, color: ctx.MaterialTheme.colorScheme.surface }, ctx.UI.Column({ fillMaxSize: true }, [header, ctx.UI.Box({ weight: 1, fillMaxWidth: true }, body)])));

  }
  if (state.panel?.type === "settings") layers.push(renderMemorySettings(ctx, target, back, key + ":settings:" + state.panelSequence));
  else if (state.panel !== null) {
    const panel = state.panel, fields = panelBody(panel), titleNode = fields.shift();
    const submit = fields.pop()!;
    const title = panel.type === "memory" ? panel.draft.originalTitle === null ? (text("newMemory")) : (text("editMemory")) : panel.type === "link" ? panel.draft.id === null ? (text("newMemoryLink")) : (text("editMemoryLink")) : panel.type === "profile" ? (text("userProfileUserMd")) : panel.type === "import" ? (text("importMemoryJson")) : panel.type === "export" ? (text("exportJson")) : panel.type === "delete-memory" ? (text("deleteMemory")) : (text("deleteLink"));
    const confirmation = panel.type === "delete-memory" || panel.type === "delete-link";
    const formBody = panel.type === "profile" && panel.loaded
      ? ctx.UI.Column({ key: "memory-profile-body", fillMaxSize: true, paddingHorizontal: 18, paddingBottom: 8, spacing: 8 }, [
        ...messages,
        ctx.UI.TextField({ key: "memory-profile", label: text("userProfile"), value: panel.content, readOnly: state.busy, singleLine: false, fillMaxSize: true, weight: 1,
          decoration: ui.decoration,
          onValueChange: content => { const current = live.current.panel; if (!live.current.busy && current?.type === "profile") update({ panel: { ...current, content } }); },
        }),
      ])
      : ui.list("memory-native-form", [...messages, ...(confirmation && titleNode ? [titleNode] : []), ...fields]);
    layers.push(ui.dialog("memory-form-dialog", title, formBody, [ui.button("memory-form-cancel", text("cancel"), back), submit], back, panel.type === "memory" || panel.type === "profile" || panel.type === "export" ? "large" : confirmation || panel.type === "import" ? "compact" : "normal", undefined, panel.type === "import" ? 360 : panel.type === "memory" ? (panel.advanced ? 850 : 440) : undefined,
      confirmation ? "DeleteOutline" : panel.type === "profile" ? "AccountBoxOutlined" : panel.type === "link" ? "Link" : "EditOutlined"));
  }
  return ctx.UI.Box({ key: "memory-workspace-root", fillMaxSize: true, onLoad: load }, layers);
}
