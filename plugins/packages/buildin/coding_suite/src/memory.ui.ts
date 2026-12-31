import type { ComposeDslContext, ComposeNode } from "../../../../types/v200/compose-dsl";

interface MemorySummary {
    id: string;
    title: string;
    summary: string;
    whenToUse?: string;
    category: string;
    kind: string;
    tags: string[];
    importance: number;
    pinned: boolean;
    status: string;
    updatedAt: number;
    version: number;
}

interface MemoryBrowsePage {
    items: MemorySummary[];
    total: number;
    offset: number;
    nextOffset: number | null;
    legacyState: string;
}

interface MemoryDetails extends MemorySummary {
    content: string;
    sourceChatId: string;
    createdAt: number;
    historyCount: number;
}

interface MemoryDetailInput {
    record?: MemoryDetails;
}

export const MEMORY_DETAIL_ROUTE = "toolpkg:com.operit.coding_suite:ui:memory-detail";

/** Browses the memory belonging to the active chat's trusted coding workspace. */
export default function MemoryBrowser(ctx: ComposeDslContext): ComposeNode {
    const { UI, Modifier: M } = ctx;
    const colors = ctx.MaterialTheme.colorScheme;
    const [chatSidebar] = ctx.useState<{ currentChatId?: string }>("chatSidebar", {});
    const [routeChatId] = ctx.useState<string>("chatId", "");
    const activeChat = chatSidebar.currentChatId || routeChatId;
    type Scope = { owner: string; label: string; chatNames: string[]; chatCount: number; current: boolean };
    const [scopes, setScopes] = ctx.useState<Scope[]>("memory-scopes", []);
    const [scopesLoading, setScopesLoading] = ctx.useState("memory-scopes-loading", true);
    const [chatId, choose] = ctx.useState("memory-owner", "");
    const [revision, refresh] = ctx.useState("memory-revision", 0);
    const [notice, notify] = ctx.useState("memory-notice", "");
    const [confirmOwner, confirm] = ctx.useState("memory-confirm", "");
    ctx.useEffect("memory-owners", () => {
        let live = true;
        setScopesLoading(true);
        void ToolPkg.ipc.call<{ chatId: string }, Scope[]>("coding.memory.scopes", { chatId: activeChat }, { targetRuntime: "main" })
            .then(rows => {
                if (!live) return;
                setScopes(rows);
                choose(rows.find(row => row.current)?.owner ?? rows[0]?.owner ?? "");
            }).catch(reason => { if (live) notify(String(reason)); })
            .finally(() => { if (live) setScopesLoading(false); });
        return () => { live = false; };
    }, [activeChat]);

    async function transfer(mode: "append" | "replace" | "export", owner = chatId) {
        confirm("");
        try {
            const file = mode === "export" ? null : await ctx.openFilePicker({ picker: "document", allowMultiple: false, mimeTypes: ["application/json"] });
            if (file && (file.cancelled || !file.files.length)) return;
            const result = await ToolPkg.ipc.call<{ owner: string; mode: string; path?: string }, string>(
                "coding.memory.transfer", { owner, mode, ...(file ? { path: file.files[0].path } : {}) }, { targetRuntime: "main" });
            if (mode === "export") {
                const saved = await ctx.saveFile({ suggestedName: "coding-memory.json", content: result, extensions: ["json"], mimeType: "application/json" });
                if (!saved.cancelled) notify("已导出记忆");
            } else { choose(owner); notify(result); refresh(revision + 1); }
        } catch (error) { notify(String(error)); }
    }
    const [includeArchived, setIncludeArchived] = ctx.useState("memory-archived", false);
    const [page, setPage] = ctx.useState<MemoryBrowsePage | null>("memory-page", null);
    const [loading, setLoading] = ctx.useState("memory-loading", false);
    const [loadingMore, setLoadingMore] = ctx.useState("memory-loading-more", false);
    const [error, setError] = ctx.useState("memory-error", "");
    const [openingMemoryId, setOpeningMemoryId] = ctx.useState("memory-opening-record", "");
    const [openMemoryError, setOpenMemoryError] = ctx.useState("memory-opening-error", "");
    const requestGeneration = ctx.useRef("memory-request-generation", 0);

    /** Reads only the project index; opening this screen never imports or edits memory. */
    ctx.useEffect("memory-directory-load", () => {
        const generation = ++requestGeneration.current;
        let active = true;
        setPage(null);
        setLoading(true);
        setError("");
        if (chatId === "") {
            setLoading(false);
            return () => { active = false; };
        }
        void ToolPkg.ipc.call<
            { chatId: string; category: string | null; includeArchived: boolean; limit: number; offset: number },
            MemoryBrowsePage
        >("coding.memory.browse", { chatId, category: null, includeArchived, limit: 50, offset: 0 }, { targetRuntime: "main" })
            .then(result => {
                if (active && requestGeneration.current === generation) setPage(result);
            })
            .catch(reason => {
                if (active && requestGeneration.current === generation) setError(reason instanceof Error ? reason.message : String(reason));
            })
            .finally(() => {
                if (active && requestGeneration.current === generation) setLoading(false);
            });
        return () => { active = false; };
    }, [chatId, includeArchived, revision]);

    /** Loads the record in the working directory route before opening its detail screen. */
    async function openMemory(item: MemorySummary): Promise<void> {
        if (openingMemoryId !== "") return;
        setOpeningMemoryId(item.id);
        setOpenMemoryError("");
        let timeout: ReturnType<typeof setTimeout> | undefined;
        try {
            const details = await Promise.race([
                ToolPkg.ipc.call<{ chatId: string; id: string }, MemoryDetails>(
                    "coding.memory.browserRead", { chatId, id: item.id }, { targetRuntime: "main" }),
                new Promise<never>((_, reject) => {
                    timeout = setTimeout(() => reject(new Error("读取记忆超时，请重试。")), 15_000);
                }),
            ]);
            await ctx.navigate(MEMORY_DETAIL_ROUTE, { record: details });
        } catch (reason) {
            setOpenMemoryError(reason instanceof Error ? reason.message : String(reason));
        } finally {
            if (timeout !== undefined) clearTimeout(timeout);
            setOpeningMemoryId("");
        }
    }

    /** Extends the expanded project's memory list without reloading visible rows. */
    async function loadMore(): Promise<void> {
        if (page?.nextOffset === null || page === null || loadingMore || chatId === "") return;
        setLoadingMore(true);
        setError("");
        try {
            const next = await ToolPkg.ipc.call<
                { chatId: string; category: string | null; includeArchived: boolean; limit: number; offset: number },
                MemoryBrowsePage
            >("coding.memory.browse", { chatId, category: null, includeArchived, limit: 50, offset: page.nextOffset }, { targetRuntime: "main" });
            setPage({ ...next, items: [...page.items, ...next.items] });
        } catch (reason) {
            setError(reason instanceof Error ? reason.message : String(reason));
        } finally {
            setLoadingMore(false);
        }
    }

    const [collapsedCategories, setCollapsedCategories] = ctx.useState<string[]>("memory-collapsed-categories", []);
    const muted = colors.onSurfaceVariant;
    function projectTitle(scope: Scope): string {
        return scope.label.replace(/^项目\s*[·•]\s*/, "").trim() || scope.label;
    }
    function chooseProject(owner: string): void {
        if (chatId === owner) return;
        choose(owner);
        confirm("");
        notify("");
    }
    function projectMenu(scope: Scope): ComposeNode {
        return UI.MenuAnchor({
            key: "memory-project-menu:" + scope.owner,
            tooltip: "项目操作",
            itemHeight: 34,
            anchor: UI.Box({ width: 24, height: 28, contentAlignment: "center" },
                UI.Icon({ name: "more_horiz", size: 18, tint: muted })),
            onSelect: index => {
                if (index === 0) void transfer("export", scope.owner);
                else if (index === 1) void transfer("append", scope.owner);
                else if (index === 2) {
                    chooseProject(scope.owner);
                    confirm(scope.owner);
                } else if (index === 3) {
                    chooseProject(scope.owner);
                    setIncludeArchived(!includeArchived);
                }
            },
        }, [
            UI.Row({ spacing: 9, verticalAlignment: "center" }, [
                UI.Icon({ name: "download", size: 16 }),
                UI.Text({ text: "另存为 JSON", style: "bodySmall" }),
            ]),
            UI.Row({ spacing: 9, verticalAlignment: "center" }, [
                UI.Icon({ name: "upload_file", size: 16 }),
                UI.Text({ text: "导入新增", style: "bodySmall" }),
            ]),
            UI.Row({ spacing: 9, verticalAlignment: "center" }, [
                UI.Icon({ name: "file_upload", size: 16 }),
                UI.Text({ text: "导入覆盖", style: "bodySmall" }),
            ]),
            UI.Row({ spacing: 9, verticalAlignment: "center" }, [
                UI.Icon({ name: includeArchived ? "visibility_off" : "visibility", size: 16 }),
                UI.Text({ text: includeArchived ? "隐藏已归档" : "显示已归档", style: "bodySmall" }),
            ]),
        ]);
    }

    const children: ComposeNode[] = [];
    if (scopes.length === 0 && !scopesLoading) {
        children.push(UI.Text({ text: "还没有可查看的项目记忆。", style: "bodySmall", color: muted }));
    }
    if (scopesLoading && scopes.length === 0) {
        children.push(UI.Text({ text: "正在读取项目列表…", style: "bodySmall", color: muted }));
    }
    if (scopes.length === 0 && !scopesLoading && notice !== "") {
        children.push(UI.Text({ text: notice, style: "bodySmall", color: colors.error }));
    }
    for (const scope of scopes) {
        const expanded = scope.owner === chatId;
        const projectRows: ComposeNode[] = [
            UI.Row({ fillMaxWidth: true, height: 38, paddingHorizontal: 10, spacing: 4, verticalAlignment: "center" }, [
                UI.InkWell({
                    key: "memory-project:" + scope.owner,
                    weight: 1,
                    shape: { cornerRadius: 8 },
                    onClick: () => {
                        if (expanded) {
                            choose("");
                            confirm("");
                        } else chooseProject(scope.owner);
                    },
                }, UI.Row({ fillMaxWidth: true, height: 34, spacing: 8, verticalAlignment: "center" }, [
                    UI.Icon({ name: expanded ? "folder_open" : "folder_outlined", size: 16, tint: colors.primary }),
                    UI.Text({ text: projectTitle(scope), style: "titleSmall", color: colors.onSurface, maxLines: 1, overflow: "ellipsis", weight: 1 }),
                    UI.Icon({ name: expanded ? "expand_more" : "chevron_right", size: 18, tint: muted }),
                ])),
                projectMenu(scope),
            ]),
        ];
        if (expanded) {
            const directoryChildren: ComposeNode[] = [];
            if (confirmOwner === scope.owner) {
                directoryChildren.push(UI.Row({ fillMaxWidth: true, height: 36, paddingStart: 34, paddingEnd: 10, spacing: 8, verticalAlignment: "center" }, [
                    UI.Text({ text: "确认覆盖此项目记忆？", style: "bodySmall", color: colors.error, maxLines: 1, overflow: "ellipsis", weight: 1 }),
                    UI.TextButton({ compact: true, contentColor: colors.error, onClick: () => void transfer("replace", scope.owner) }, UI.Text({ text: "确认", inheritStyle: true })),
                    UI.TextButton({ compact: true, contentColor: muted, onClick: () => confirm("") }, UI.Text({ text: "取消", inheritStyle: true })),
                ]));
            }
            if (notice !== "") directoryChildren.push(UI.Text({ text: notice, style: "bodySmall", color: muted, modifier: M.padding(34, 3, 10, 3) }));
            if (openMemoryError !== "") directoryChildren.push(UI.Text({ text: openMemoryError, style: "bodySmall", color: colors.error, modifier: M.padding(34, 3, 10, 3) }));
            if (loading) directoryChildren.push(UI.Text({ text: "正在读取项目记忆…", style: "bodySmall", color: muted, modifier: M.padding(34, 3, 10, 3) }));
            if (error !== "") directoryChildren.push(UI.Text({ text: error, style: "bodySmall", color: colors.error, modifier: M.padding(34, 3, 10, 3) }));

            type DirectoryNode = { folders: Map<string, DirectoryNode>; records: MemorySummary[] };
            const directory = new Map<string, DirectoryNode>();
            for (const item of page?.items ?? []) {
                const segments = item.category.split(/[\\/]/).map(segment => segment.trim()).filter(Boolean);
                const path = segments.length > 0 ? segments : ["未分类"];
                let folders = directory;
                let node: DirectoryNode | undefined;
                for (const segment of path) {
                    node = folders.get(segment);
                    if (node === undefined) {
                        node = { folders: new Map<string, DirectoryNode>(), records: [] };
                        folders.set(segment, node);
                    }
                    folders = node.folders;
                }
                node?.records.push(item);
            }
            if (page !== null && page.items.length === 0 && !loading) {
                directoryChildren.push(UI.Text({
                    text: page.legacyState === "not_checked" ? "暂无记忆条目；旧版记忆会在助手首次搜索时导入。" : "暂无记忆条目。",
                    style: "bodySmall", color: muted, modifier: M.padding(34, 6, 10, 6),
                }));
            }
            function appendDirectoryRows(folders: Map<string, DirectoryNode>, parentPath: string[], depth: number): void {
                const entries = [...folders.entries()].sort(([left], [right]) => left.localeCompare(right));
                for (const [name, node] of entries) {
                    const path = [...parentPath, name];
                    const categoryKey = scope.owner + ":" + path.join("/");
                    const categoryExpanded = !collapsedCategories.includes(categoryKey);
                    directoryChildren.push(UI.InkWell({
                        key: "memory-directory:" + categoryKey,
                        shape: { cornerRadius: 6 },
                        onClick: () => setCollapsedCategories(categoryExpanded
                            ? [...collapsedCategories, categoryKey]
                            : collapsedCategories.filter(value => value !== categoryKey)),
                    }, UI.Row({ fillMaxWidth: true, height: 32, paddingStart: 30 + depth * 18, paddingEnd: 10, spacing: 7, verticalAlignment: "center" }, [
                        UI.Icon({ name: categoryExpanded ? "expand_more" : "chevron_right", size: 16, tint: muted }),
                        UI.Icon({ name: categoryExpanded ? "folder_open" : "folder_outlined", size: 15, tint: colors.primary }),
                        UI.Text({ text: name, style: "bodySmall", color: colors.onSurface, maxLines: 1, overflow: "ellipsis", weight: 1 }),
                    ])));
                    if (!categoryExpanded) continue;
                    const records = node.records.slice().sort((left, right) => left.title.localeCompare(right.title));
                    for (const item of records) {
                        directoryChildren.push(UI.InkWell({
                            key: "memory-record:" + item.id,
                            shape: { cornerRadius: 6 },
                            onClick: () => openMemory(item),
                        }, UI.Row({
                            fillMaxWidth: true,
                            height: 32,
                            paddingStart: 56 + depth * 18,
                            paddingEnd: 10,
                            spacing: 7,
                            verticalAlignment: "center",
                            modifier: M.clip({ cornerRadius: 6 }),
                        }, [
                            UI.Icon({ name: "description", size: 14, tint: muted }),
                            UI.Text({ text: openingMemoryId === item.id ? "正在读取记忆…" : item.title, style: "bodySmall", color: colors.onSurface, maxLines: 1, overflow: "ellipsis", weight: 1 }),
                        ])));
                    }
                    appendDirectoryRows(node.folders, path, depth + 1);
                }
            }
            appendDirectoryRows(directory, [], 0);
            if (page?.nextOffset !== null && page !== null) {
                directoryChildren.push(UI.Row({ fillMaxWidth: true, height: 32, paddingStart: 56, paddingEnd: 10, spacing: 7, verticalAlignment: "center", onClick: () => { void loadMore(); } }, [
                    UI.Icon({ name: loadingMore ? "hourglass_top" : "expand_more", size: 16, tint: muted }),
                    UI.Text({ text: loadingMore ? "正在加载…" : "加载更多", style: "bodySmall", color: muted }),
                ]));
            }
            projectRows.push(...directoryChildren);
        }
        children.push(UI.Column({ key: "memory-project-tree:" + scope.owner, fillMaxWidth: true, spacing: 0 }, projectRows));
    }

    return UI.ScrollArea({ key: "coding-memory-browser", modifier: M.fillMaxSize(), thumbVisibility: true },
        UI.Column({ fillMaxWidth: true, modifier: M.padding(8, 8, 8, 18), spacing: 0 }, children));
}

/** Displays one memory record on its own route, separate from the directory tree. */
export function MemoryDetailScreen(ctx: ComposeDslContext): ComposeNode {
    const { UI, Modifier: M } = ctx;
    const colors = ctx.MaterialTheme.colorScheme;
    const muted = colors.onSurfaceVariant;
    const [input] = ctx.useState<MemoryDetailInput>("input", {});
    const details = input?.record ?? null;
    const title = details?.title ?? "记忆详情";
    const body: ComposeNode[] = [];
    if (details === null) {
        body.push(UI.Text({ text: "记忆详情未加载，请返回目录重试。", style: "bodySmall", color: colors.error }));
    } else {
        if (details.whenToUse) body.push(UI.Text({ text: "适用场景：" + details.whenToUse, style: "bodyMedium", color: colors.onSurface }));
        if (details.summary !== "" && details.summary !== details.content) body.push(UI.Text({ text: details.summary, style: "bodySmall", color: muted }));
        body.push(UI.Text({ text: `目录：${details.category} · ${details.kind}`, style: "labelSmall", color: muted }));
        body.push(UI.Text({ text: `重要度：${details.importance.toFixed(2)} · 版本：${details.version}${details.pinned ? " · 已置顶" : ""}`, style: "labelSmall", color: muted }));
        if (details.tags.length > 0) body.push(UI.Text({ text: "标签：" + details.tags.join("、"), style: "labelSmall", color: muted }));
        body.push(UI.Divider({ height: 1, thickness: 1, color: colors.outlineVariant }));
        body.push(UI.Text({ text: details.content, style: "bodySmall", color: colors.onSurface }));
    }

    return UI.ScrollArea({ key: "coding-memory-detail:" + (details?.id ?? "missing"), modifier: M.fillMaxSize(), thumbVisibility: true },
        UI.Column({ fillMaxWidth: true, modifier: M.padding(8, 8, 8, 18), spacing: 10 }, [
            UI.Text({ text: title, style: "titleMedium", color: colors.onSurface }),
            UI.Column({ fillMaxWidth: true, modifier: M.padding(10, 4, 10, 12), spacing: 8 }, body),
        ]));
}
