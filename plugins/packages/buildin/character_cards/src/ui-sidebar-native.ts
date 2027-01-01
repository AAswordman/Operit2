import { InputError, uiFeedback } from "./ui-feedback";
import type { ComposeDslContext, ComposeLazyItems, ComposeNode } from "../../../../types/v201/compose-dsl";
import { reconcileSidebarCatalog, parseCurrentSidebar, preparedSidebar, sidebarCatalogKey, type CurrentSidebar, type SidebarCatalog, type SidebarSnapshot, type ConversationSidebarGroup, type ConversationSidebarScope } from "./ui-sidebar";
import { callMainDomain, encodeSelection } from "./ui-contributions";
import { parseChatSelection } from "./chat-bindings";
import { createChatInput } from "./chat-lifecycle";
import { nativeSidebarItems } from "./ui-sidebar-native-layout";
import { deleteConversationGroupMembers, type SidebarDeletionProgress } from "./sidebar-group-delete";
import { traceCharacterLoad } from "./diagnostics";
import { text, format } from "./lang.js";

/** Native local state, with no browser controller, resource, or DOM lifecycle. */
interface SidebarState {
  data: SidebarCatalog | null; defaultAvatar: string | null; context: string; loading: boolean; busy: boolean; error: string;
  query: string; search: boolean; collapsed: string[]; expandedGroups: string[]; previewExtras: Record<string, number>;
  dialog: { kind: "create" | "rename" | "delete" | "renameChat" | "deleteChat" | "chatActions" | "renameUngrouped" | "deleteUngrouped"; id: string; name: string; progress: SidebarDeletionProgress | null } | null;
}

/** Renders host chat metadata through native rows and resolves business data only through main-runtime IPC. */
export function renderSidebarScreen(ctx: ComposeDslContext): ComposeNode {
  const [input] = ctx.useState<CurrentSidebar["input"] | null>("input", null);
  const [chatSidebar] = ctx.useState<CurrentSidebar["chatSidebar"] | null>("chatSidebar", null);
  const [capabilities] = ctx.useState<{ openInWindow?: boolean } | null>("chatSidebarCapabilities", null);
  // Host snapshots only change on input updates. A viewport action should not
  // revalidate and clone the entire history or change every lazy dependency.
  const parsed = ctx.useMemo('native-sidebar-inputs', () => parseCurrentSidebar({ input, chatSidebar }), [input, chatSidebar]);
  const current = ctx.useRef<CurrentSidebar>("native-sidebar-current", parsed);
  current.current = parsed;
  const catalogKey = sidebarCatalogKey;
  const [warmData] = ctx.useState<unknown>("chatSidebarPrepared", null);
  const prepared = ctx.useMemo('native-sidebar-prepared', () => preparedSidebar(warmData, parsed),
    [warmData, parsed.input, parsed.chatSidebar.chats]);
  const identity = ctx.useMemo('native-sidebar-identity', () => catalogKey(parsed),
    [parsed.input, parsed.chatSidebar.chats]), colors = ctx.MaterialTheme.colorScheme;
  const [state, setState] = ctx.useState<SidebarState>("native-sidebar-state", {
    data: prepared?.data ?? null, defaultAvatar: prepared?.defaultAvatar ?? null, context: prepared?.context ?? "", loading: prepared === null, busy: false, error: "", query: "", search: false,
    collapsed: prepared === null ? [] : prepared.data.collapsed, expandedGroups: [], previewExtras: {}, dialog: null,
  });
  const latest = ctx.useRef("native-sidebar-state-ref", state); latest.current = state;
  const pending = ctx.useRef<{ key: string; promise: Promise<void> } | null>("native-sidebar-pending", null);
  const avatarResource = ctx.useRef<Promise<string> | null>("native-sidebar-avatar-resource", null);
  /** Publishes only local state, preserving any changes made while an asynchronous read was pending. */
  function update(change: Partial<SidebarState>): void {
    const previous = latest.current;
    const keys = Object.keys(change) as (keyof SidebarState)[];
    if (keys.every(key => Object.is(previous[key], change[key]))) return;
    const next = { ...previous, ...change };
    latest.current = next;
    setState(next);
  }
  /** Rejects stale callbacks before changing any chat or group in a different supplied host context. */
  function assertCurrent(): void { if (catalogKey(current.current) !== identity) throw new Error("The sidebar context changed; refresh before using this action"); }
  /** Loads the exact native context and discards superseded responses, never publishing a guessed empty catalog. */
  async function refresh(): Promise<void> {
    const request = current.current, key = catalogKey(request);
    const initialFolds = latest.current.collapsed;
    const active = pending.current;
    if (active?.key === key && typeof active.promise?.then === "function") return active.promise;
    const promise = load();
    pending.current = { key, promise };
    try { await promise; } finally { if (pending.current?.promise === promise) pending.current = null; }
    async function load(): Promise<void> {
    update({ loading: latest.current.data === null || latest.current.data.view !== request.input.view, error: "" });
    try {
      const data = await traceCharacterLoad(3, "ipc.sidebar.catalog",
        () => ToolPkg.ipc.call<CurrentSidebar, SidebarSnapshot>("character-sidebar.catalog", request, { targetRuntime: "main" }));
      if (catalogKey(current.current) === key) {
        if (data.view !== request.input.view) throw new Error("The sidebar catalog belongs to another view");
        // A tap during preloading takes precedence over an older snapshot.
        update({ data, context: key, loading: false,
          ...(latest.current.collapsed === initialFolds ? { collapsed: data.collapsed } : {}) });
        if ((data.view === "characters" ? data.sections : data.scopes).some(section => section.kind === "card" && section.avatarUri === null) && latest.current.defaultAvatar === null) {
          const resource = avatarResource.current ?? ToolPkg.readResource("character_default_avatar", "operit-avatar.png");
          avatarResource.current = resource;
          // The catalog is already visible; image lookup cannot hold up onLoad.
          void resource.then(path => {
            if (path.trim() === "") throw new Error("Declared default avatar resource is missing");
            if (catalogKey(current.current) === key) update({ defaultAvatar: path });
          }).catch(() => {
            if (avatarResource.current === resource) avatarResource.current = null;
          });
        }
      }
    } catch (failure) {
      if (catalogKey(current.current) === key) update({ loading: false, context: key, error: uiFeedback(failure) });
    }
    }
  }
  /** Selection/streaming updates need a rerender, not another authoritative directory read. */
  async function refreshInputs(): Promise<void> {
    if (latest.current.data !== null && latest.current.error === "" && latest.current.context === catalogKey(current.current)) return;
    await refresh();
  }
  /** Serializes real mutations and keeps backend failures visible without selecting a replacement owner. */
  async function run<T>(action: () => Promise<T>): Promise<T | null> {
    assertCurrent(); if (latest.current.busy) throw new Error("A sidebar operation is already running");
    update({ busy: true, error: "" });
    try { return await action(); } catch (failure) { update({ error: uiFeedback(failure) }); return null; }
    finally { update({ busy: false }); }
  }
  /** Returns the existing generic action; native navigation remains entirely in the host. */
  function activate(chatId: string): { type: string; chatId: string } {
    assertCurrent();
    if (!current.current.chatSidebar.chats.some(chat => chat.id === chatId)) throw new Error("The conversation is absent from the supplied sidebar history");
    return { type: "toolpkg.chat.activate", chatId };
  }
  /** Resolves one exact scope from the loaded plugin projection, not from a title or native business field. */
  function scopeFor(id: string): ConversationSidebarScope {
    const data = visibleCatalog();
    if (data === null) throw new Error("Conversation groups are not loaded");
    const scopes = data.view !== "characters" ? data.scopes : data.sections.map(section => ({ id: section.id, title: section.title,
      ownerSelection: section.selection, groups: section.conversationGroups ?? [], ungrouped: section.ungroupedChats ?? section.chats }));
    const scope = scopes.find(owner => owner.id === id || owner.groups.some(group => group.id === id));
    if (scope === undefined) throw new Error("The conversation-group scope no longer exists");
    return scope;
  }
  function readGroup(id: string): ConversationSidebarGroup {
    const group = scopeFor(id).groups.find(group => group.id === id);
    if (group === undefined) throw new Error("The native folder no longer exists");
    return group;
  }
  type ChatSource = { sourceChatId: string | null } | { selection: string | null };

  /** Creates through the native lifecycle and persists native folder membership before activation. */
  async function createChat(source: ChatSource, groupId: string | null): Promise<{ type: string; chatId: string } | null> {
    assertCurrent(); if (latest.current.busy) return null;
    update({ busy: true, error: "" });
    try {
      const created = await Tools.Chat.createNew({
        setAsCurrentChat: false,
        sourceChatId: "sourceChatId" in source ? source.sourceChatId : null,
        input: "selection" in source && source.selection !== null ? createChatInput(source.selection) : null,
      });
      await Tools.Chat.updateGroup([created.chatId], groupId === null ? null : readGroup(groupId).name);
      return { type: "toolpkg.chat.activate", chatId: created.chatId };
    } catch (failure) { update({ error: uiFeedback(failure) }); return null; }
    finally { update({ busy: false }); }
  }
  /** Opens only staged native dialog state; it never mutates a group while the dialog is shown. */
  function dialog(kind: NonNullable<SidebarState["dialog"]>["kind"], id: string, name = ""): void {
    assertCurrent(); update({ dialog: { kind, id, name, progress: null } });
  }
  /** Applies one explicit confirmation, retaining original partial deletion evidence rather than pretending rollback. */
  async function submit(): Promise<{ type: string; chatId: string } | null> {
    const staged = latest.current.dialog;
    if (staged === null) throw new Error("No sidebar dialog is open");
    switch (staged.kind) {
      case "chatActions": throw new Error("Choose a conversation action");
      case "renameChat": await Tools.Chat.updateTitle(staged.id, staged.name); break;
      case "deleteChat": await deleteUnlockedChat(staged.id); break;
      case "create": {
        const name = staged.name.trim(); if (name === "") throw new InputError(format("requiredField", text("name")));
        const selection = scopeFor(staged.id).ownerSelection;
        const created = await Tools.Chat.createNew({ setAsCurrentChat: false, input: selection === null ? null : createChatInput(selection) });
        await Tools.Chat.updateGroup([created.chatId], name);
        update({ dialog: null }); await refresh();
        return { type: "toolpkg.chat.activate", chatId: created.chatId };
      }
      case "renameUngrouped": {
        await Tools.Chat.updateGroup(scopeFor(staged.id).ungrouped.map(chat => chat.id), staged.name.trim());
        break;
      }
      case "deleteUngrouped": {
        const progress: SidebarDeletionProgress = {deletedChatIds: [], failedChatIds: [], };
        for (const chat of scopeFor(staged.id).ungrouped) {
          try { await Tools.Chat.deleteChat(chat.id); progress.deletedChatIds.push(chat.id); }
          catch (error) { progress.failedChatIds.push({chatId: chat.id, error: String(error)}); }
        }
        update({dialog: {...staged, progress}}); await refresh(); return null;
      }
      case "rename": await Tools.Chat.updateGroup(readGroup(staged.id).chats.map(chat => chat.id), staged.name.trim()); break;
      case "delete": {
        if (staged.progress !== null) throw new Error("This confirmed deletion has already been attempted");
        const group = readGroup(staged.id);
        const progress = await deleteConversationGroupMembers(group.chats.map(chat => chat.id), id => Tools.Chat.deleteChat(id));
        update({ dialog: { ...staged, progress } }); await refresh(); return null;
      }
    }
    update({ dialog: null }); await refresh();
    return null;
  }
  /** Uses native anchored popup menus, rather than turning a three-dot click into a modal page. */
  function chatFor(id: string) {
    const chat = current.current.chatSidebar.chats.find(value => value.id === id);
    if (chat === undefined) throw new Error("The conversation no longer exists");
    return chat;
  }
  function renameChat(id: string): void { dialog("renameChat", id, chatFor(id).title); }
  /** Stages confirmation only for a conversation deletion requested by swiping. */
  function confirmSwipeDelete(id: string): void { dialog("deleteChat", id, chatFor(id).title); }
  /** Gives a locked chat a direct action before requesting deletion. */
  async function deleteUnlockedChat(id: string): Promise<void> {
    if (chatFor(id).locked) throw new InputError(text("unlockBeforeDeleting"));
    await Tools.Chat.deleteChat(id);
  }
  /** Deletes an explicitly selected conversation without another confirmation dialog. */
  async function deleteChat(id: string): Promise<void> {
    await run(async () => {
      await deleteUnlockedChat(id);
      update({ dialog: null }); await refresh();
    });
  }
  function longPress(id: string): void { dialog("chatActions", id, chatFor(id).title); }
  /** Requests host window creation without activating or mutating the current conversation. */
  function openInWindow(id: string): { type: string; chatId: string } {
    assertCurrent(); chatFor(id);
    if (capabilities?.openInWindow !== true) throw new Error("Detached chat windows are not available");
    update({ dialog: null });
    return { type: "toolpkg.chat.openInWindow", chatId: id };
  }
  /** Lets the host activate the exact chat before opening its shared message lookup. */
  function lookupMessages(id: string, favoritesOnly: boolean): { type: string; chatId: string } {
    assertCurrent(); chatFor(id);
    update({ dialog: null });
    return { type: favoritesOnly ? "toolpkg.chat.viewFavorites" : "toolpkg.chat.searchMessages", chatId: id };
  }
  async function changeFlag(id: string, pinned: boolean): Promise<void> {
    await run(async () => {
      const chat = chatFor(id);
      if (pinned) await Tools.Chat.updatePinned(id, !chat.pinned);
      else await Tools.Chat.updateLocked(id, !chat.locked);
      update({ dialog: null }); await refresh();
    });
  }
  /** Detaches the exact conversation and refreshes the native parent projection. */
  async function promoteToRoot(id: string): Promise<void> {
    await run(async () => {
      chatFor(id);
      await Tools.Chat.promoteToRoot(id);
      update({ dialog: null }); await refresh();
    });
  }
  async function reorder(chatId: string, targetId: string): Promise<void> {
    const ids = current.current.chatSidebar.chats.map(chat => chat.id);
    const from = ids.indexOf(chatId), to = ids.indexOf(targetId);
    if (from < 0 || to < 0) throw new Error("The reordered conversation no longer exists");
    if (from === to) return;
    ids.splice(to, 0, ids.splice(from, 1)[0]!);
    await Tools.Chat.reorder(ids);
  }
  function orderNeighbours(id: string): string[] {
    const data = visibleCatalog();
    if (data === null) return [];
    const scopes = data.view !== "characters" ? data.scopes : data.sections.map(section => ({ groups: section.conversationGroups ?? [], ungrouped: section.ungroupedChats ?? section.chats }));
    for (const scope of scopes) {
      const values = scope.groups.find(group => group.chats.some(chat => chat.id === id))?.chats ?? scope.ungrouped;
      if (values.some(chat => chat.id === id)) return values.map(chat => chat.id);
    }
    return [];
  }
  async function moveRelative(id: string, delta: number): Promise<void> {
    const ids = orderNeighbours(id), index = ids.indexOf(id), target = ids[index + delta];
    if (index < 0 || target === undefined) return;
    await run(async () => { await reorder(id, target); update({ dialog: null }); await refresh(); });
  }
  function menu(kind: "group" | "chat" | "ungrouped", id: string): ComposeNode {
    if (kind === "chat") {
      const chat = chatFor(id);
      return ctx.UI.PopupMenu({ key: "sidebar-chat-menu-" + id, width: 22, height: 22, tooltip: text("conversationActions"), enabled: !state.busy,
        items: [ { label: text("searchMessages"), icon: "Search" },
          { label: text("viewFavorites"), icon: "StarBorder" },
          { label: text("rename"), icon: "Edit" },
          { label: chat.pinned ? (text("unpin")) : (text("pin")), icon: "PushPin" },
          { label: chat.locked ? (text("unlock")) : (text("lock")), icon: chat.locked ? "LockOpen" : "Lock" },
          ...(chat.parentChatId !== null ? [{ label: text("promoteToRootConversation"), icon: "VerticalAlignTop" }] : []),
          { label: text("delete"), icon: "DeleteOutline", danger: true } ],
        onSelected: async (index: number) => {
          if (index === 0) return lookupMessages(id, false);
          else if (index === 1) return lookupMessages(id, true);
          else if (index === 2) renameChat(id);
          else if (index === 3) await changeFlag(id, true);
          else if (index === 4) await changeFlag(id, false);
          else if (index === 5 && chat.parentChatId !== null) await promoteToRoot(id);
          else if (index === (chat.parentChatId !== null ? 6 : 5)) await deleteChat(id);
          return null;
        },
      }, ctx.UI.Icon({ name: "MoreHoriz", size: 16, tint: colors.onSurfaceVariant.copy({ alpha: 0.78 }) }));
    }
    if (kind === "ungrouped") {
      const scope = scopeFor(id);
      const pinned = scope.ungrouped.length > 0 && scope.ungrouped.every(chat => chat.pinned);
      return ctx.UI.PopupMenu({ key: "sidebar-ungrouped-menu-" + id, width: 22, height: 22,
        menuMaxWidth: 138, tooltip: text("groupActions"), enabled: !state.busy && state.data !== null,
        items: [{label: text("newConversation"),icon:"AddCommentOutlined"}, {label: text("rename"),icon:"EditOutlined"},
          {label:pinned ? (text("unpin")) : (text("pin")),icon:pinned ? "PushPinOutlined" : "PushPinRounded"},
          {label: text("delete"),icon:"DeleteOutlineRounded",danger:true,dividerBefore:true}],
        onSelected: async (index: number) => {
          if (index === 0) return createChat({ selection: scope.ownerSelection }, null);
          if (index === 1) dialog("renameUngrouped", id, text("ungrouped"));
          if (index === 2) await run(async () => {
            for (const chat of scope.ungrouped) await Tools.Chat.updatePinned(chat.id, !pinned);
            await refresh();
          });
          if (index === 3) dialog("deleteUngrouped", id, text("ungrouped"));
          return null;
        },
      }, ctx.UI.Icon({name:"MoreHorizRounded",size:16,tint:colors.onSurfaceVariant.copy({alpha:.78})}));
    }
    const group = scopeFor(id).groups.find(value => value.id === id)!;
    const items = [
      { label: text("newConversation"), icon: "AddCommentOutlined" }, { label: text("rename"), icon: "EditOutlined" },
      { label: group.pinned ? (text("unpin")) : (text("pin")), icon: group.pinned ? "PushPinOutlined" : "PushPinRounded" },
      { label: text("delete"), icon: "DeleteOutlineRounded", danger: true, dividerBefore: true },
    ];
    return ctx.UI.PopupMenu({ key: "sidebar-group-menu-" + id, width: 22, height: 22,
      menuMaxWidth: 138,
      tooltip: text("groupActions"), items, enabled: !state.busy,
      onSelected: async (index: number) => {
        if (index === 0) {
          const owner = scopeFor(id).ownerSelection;
          return createChat({ selection: owner }, id);
        } else if (index === 1) dialog("rename", id, group.name);
        else if (index === 2) await run(async () => {
          for (const chat of group.chats) await Tools.Chat.updatePinned(chat.id, !group.pinned); await refresh();
        });
        else if (index === 3) dialog("delete", id, group.name);
        return null;
      },
    }, ctx.UI.Icon({ name: "MoreHorizRounded", size: 16, tint: colors.onSurfaceVariant.copy({ alpha: 0.78 }) }));
  }
  /** Native drag payloads are IDs; only this plugin reads and commits membership. */
  async function drop(chatId: string, scopeId: string, groupId: string | null, targetId?: string): Promise<void> {
    assertCurrent();
    if (latest.current.busy) throw new Error("A sidebar operation is already running");
    const scope = scopeFor(scopeId);
    if (!scope.ungrouped.some(chat => chat.id === chatId) && !scope.groups.some(group => group.chats.some(chat => chat.id === chatId)))
      throw new Error("The conversation no longer belongs to the target scope");
    if (groupId !== null && !scope.groups.some(group => group.id === groupId))
      throw new Error("The target conversation group no longer exists");
    const existing = scope.groups.find(group => group.chats.some(chat => chat.id === chatId))?.id ?? null;
    if (existing === groupId && targetId === undefined) return;
    update({ busy: true, error: "" });
    try {
      if (existing !== groupId) await Tools.Chat.updateGroup([chatId], groupId === null ? null : readGroup(groupId).name);
      if (targetId !== undefined) await reorder(chatId, targetId);
      await refresh();
    } catch (failure) { update({ error: uiFeedback(failure) }); throw failure; }
    finally { update({ busy: false }); }
  }
  /** Reorders role-card sections by their persisted selections, leaving groups in their member-driven order. */
  async function dropSection(sourceSectionId: string, targetSectionId: string): Promise<void> {
    await run(async () => {
      const data = visibleCatalog();
      if (data === null || data.view !== "characters") throw new Error("The role directory is not available for reordering");
      const source = parseChatSelection(sourceSectionId), target = parseChatSelection(targetSectionId);
      if (source.kind !== "card" || target.kind !== "card") throw new Error("Only role-card sections can be reordered");
      const ids = data.sections.filter(section => section.kind === "card").map(section => {
        const selection = parseChatSelection(section.id);
        if (selection.kind !== "card") throw new Error("A role-card section has an invalid selection");
        return selection.id;
      });
      const from = ids.indexOf(source.id), to = ids.indexOf(target.id);
      if (from < 0 || to < 0) throw new Error("The reordered role card is no longer in the directory");
      if (from === to) return;
      ids.splice(to, 0, ids.splice(from, 1)[0]!);
      await callMainDomain("character.reorder", { ids });
      await refresh();
    });
  }
  function visibleCatalog(): SidebarCatalog | null {
    const data = latest.current.data;
    return data === null || data.view !== current.current.input.view ? null
      : latest.current.context === catalogKey(current.current) ? data : reconcileSidebarCatalog(data, current.current);
  }
  const data = ctx.useMemo('native-sidebar-visible-catalog', visibleCatalog, [state.data, state.context, identity]);
  /** Persists heading clicks independently of preview pages and child chats. */
  async function toggleSection(id: string): Promise<void> {
    const collapsed = !latest.current.collapsed.includes(id);
    try {
      await ToolPkg.ipc.call("character-sidebar.collapse", { id, collapsed }, { targetRuntime: "main" });
      const folds = new Set(latest.current.collapsed);
      if (collapsed) folds.add(id); else folds.delete(id);
      update({ collapsed: [...folds] });
    } catch (failure) { update({ error: uiFeedback(failure) }); }
  }
  const toggleGroup = (id: string): void => update({ expandedGroups: state.expandedGroups.includes(id)
    ? state.expandedGroups.filter(key => key !== id) : [...state.expandedGroups, id] });
  /** Tracks additional visible chats separately for each directory. */
  const setPreviewExtra = (id: string, count: number): void =>
    update({ previewExtras: { ...state.previewExtras, [id]: count } });
  const searchActive = state.search || state.query.trim() !== "";
  const rows: ComposeNode[] = [ctx.UI.Row({ key: "sidebar-toolbar", fillMaxWidth: true,
    verticalAlignment: "center", spacing: 8, paddingStart: 14, paddingEnd: 12, paddingBottom: 8 }, [
    ctx.UI.Card({ key: "sidebar-create-bar", weight: 1, height: 34, themeSurface: "sidebarButton",
      containerColor: colors.primaryContainer, contentColor: colors.onPrimaryContainer, shape: { cornerRadius: 17 } },
      ctx.UI.Row({ fillMaxSize: true, verticalAlignment: "center" }, [
      ctx.UI.Row({ key: "sidebar-new-chat", weight: 1, height: 34, verticalAlignment: "center", horizontalArrangement: "center",
        onClick: () => createChat({ sourceChatId: current.current.chatSidebar.currentChatId }, null), spacing: 6 }, [ctx.UI.Icon({ name: "AddRounded", size: 17, tint: colors.onPrimaryContainer }),
        ctx.UI.Text({ text: text("newConversation"), fontSize: 13, fontWeight: "600", color: colors.onPrimaryContainer, ...{ letterSpacing: -0.1 } })]),
      ctx.UI.Box({ width: 1, height: 16, background: colors.onPrimaryContainer.copy({ alpha: 0.16 }) }),
      ctx.UI.Row({ key: "sidebar-new-group", width: 38, height: 34, verticalAlignment: "center", horizontalArrangement: "center",
        onClick: async () => {
          const active = await callMainDomain("activePrompt.get", {});
          const selection = encodeSelection(active);
          const catalog = visibleCatalog();
          if (catalog === null) throw new Error("Sidebar has not loaded");
          const scope = catalog.view === "characters" ? catalog.sections.find(section => section.selection === selection)
            : catalog.scopes.find(scope => scope.ownerSelection === selection);
          if (scope === undefined) throw new Error("The active owner is absent from the actual sidebar catalog");
          dialog("create", scope.id);
        } }, ctx.UI.Icon({ name: "CreateNewFolderOutlined", size: 16, tint: colors.onPrimaryContainer, contentDescription: text("newGroup2") })),
    ])),
    ctx.UI.Row({ key: "sidebar-search-toggle", width: 34, height: 34, verticalAlignment: "center", horizontalArrangement: "center",
      onClick: () => update({ search: !state.search }), modifier: ctx.Modifier.clip({ cornerRadius: 6 }),
      background: searchActive ? colors.secondaryContainer.copy({ alpha: 0.35 }) : colors.surface.copy({ alpha: 0 }) },
      ctx.UI.Icon({ name: state.search ? "SearchOffRounded" : "SearchRounded", size: 17, tint: searchActive ? colors.primary : colors.onSurfaceVariant.copy({ alpha: 0.78 }), contentDescription: state.search ? (text("hideSearch")) : (text("searchConversations")) })),
  ])];
  rows.push(ctx.UI.Box({ key: "sidebar-search-container", fillMaxWidth: true,
    animation: { durationMillis: 180, curve: "easeOutCubic", animateContentSize: true } },
    state.search ? ctx.UI.Column({ fillMaxWidth: true, paddingHorizontal: 12, paddingBottom: 12 },
      ctx.UI.Card({ key: "sidebar-search-surface", fillMaxWidth: true, themeSurface: "sidebarButton",
        containerColor: colors.surfaceContainerLow.copy({ alpha: 0.72 }), shape: { cornerRadius: 14 } },
      ctx.UI.TextField({ key: "sidebar-search", value: state.query,
        onValueChange: query => update({ query }), placeholder: text("searchConversations"), singleLine: true, fillMaxWidth: true,
        style: { color: colors.onSurface },
        leadingIcon: ctx.UI.Icon({ name: "Search", size: 20, tint: colors.onSurfaceVariant.copy({ alpha: 0.72 }) }),
        decoration: { isDense: true, filled: false,
          cornerRadius: 14, focusedBorderColor: colors.primary,
          hintStyle: { color: colors.onSurfaceVariant.copy({ alpha: 0.62 }) },
          contentPadding: { horizontal: 12, vertical: 10 } } }))) : ctx.UI.Spacer({ height: 0 })));
  if (state.error !== "") rows.push(ctx.UI.Text({ key: "sidebar-error", text: state.error, fontSize: 11, color: colors.error, paddingHorizontal: 20, paddingVertical: 6 }));
  let items: ComposeLazyItems | null = null;
  if (data !== null) {
    const actions = { activate, toggleSection, toggleGroup, setPreviewExtra, menu, longPress,
      rename: renameChat, confirmSwipeDelete, drop, dropSection };
    // Retained row callbacks read the actions from the latest render.
    const layoutActions = ctx.useRef("native-sidebar-layout-actions", actions);
    Object.assign(layoutActions.current, actions);
    items = nativeSidebarItems(ctx, current.current, { data, query: state.query,
      collapsed: state.collapsed, expandedGroups: state.expandedGroups, previewExtras: state.previewExtras, busy: state.busy },
      layoutActions.current, state.defaultAvatar);
  }
  else if (state.loading) rows.push(ctx.UI.Box({ fillMaxWidth: true, height: 80, contentAlignment: "center" },
    ctx.UI.LoadingIndicator({ size: 24 })));
  const content: ComposeNode[] = [...rows, ...(items?.content ?? [])];
  if (state.dialog !== null) {
    const staged = state.dialog, body: ComposeNode[] = [ctx.UI.Text({ text: ({ create: text("newGroup2"), rename: text("renameGroup"), delete: text("deleteGroupAndItsConversations"), renameUngrouped: text("renameGroup"), deleteUngrouped: text("deleteGroupAndItsConversations"), renameChat: text("renameConversation"), deleteChat: text("deleteConversation"), chatActions: text("chatHistory") })[staged.kind], fontSize: 16, fontWeight: "600" })];
    if (staged.kind === "create" || staged.kind === "rename" || staged.kind === "renameUngrouped" || staged.kind === "renameChat") body.push(ctx.UI.TextField({ key: "sidebar-group-name", value: staged.name, label: staged.kind === "renameChat" ? (text("conversationName")) : (text("groupName2")), onValueChange: name => update({ dialog: { ...staged, name } }), enabled: !state.busy }));
    if (staged.kind === "delete" || staged.kind === "deleteUngrouped" || staged.kind === "deleteChat") body.push(ctx.UI.Text({ text: staged.kind === "deleteChat" ? (format("deleteConversationThisCannotBeUndone", staged.name)) : (format("deleteAndAllItsConversationsThisCannotBeUndone", staged.name)), fontSize: 12 }));
    if (staged.kind === "chatActions") {
      const chat = chatFor(staged.id), ids = orderNeighbours(staged.id), index = ids.indexOf(staged.id);
      body.push(ctx.UI.Text({ text: chat.title, fillMaxWidth: true, maxLines: 2, style: "titleMedium", color: colors.onSurfaceVariant }));
      const tile = (label: string, icon: string, callback: () => void, enabled = true, danger = false): ComposeNode =>
        ctx.UI.Surface({ fillMaxWidth: true, onClick: enabled ? callback : undefined, shape: { cornerRadius: 12 }, color: colors.surface },
          ctx.UI.Row({ fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 10, verticalAlignment: "center", spacing: 12 }, [
            ctx.UI.Icon({ name: icon, size: 20, tint: danger ? colors.error : colors.onSurfaceVariant }),
            ctx.UI.Text({ text: label, weight: 1, fontSize: 14, color: danger ? colors.error : colors.onSurface }),
          ]));
      body.push(tile(text("searchMessages"), "Search", () => lookupMessages(chat.id, false)),
        tile(text("viewFavorites"), "StarBorder", () => lookupMessages(chat.id, true)));
      if (capabilities?.openInWindow === true) body.push(tile(text("openInNewWindow"), "OpenInNew", () => openInWindow(chat.id)));
      body.push(tile(text("rename"), "Edit", () => renameChat(chat.id)),
        tile(text("moveUp"), "KeyboardArrowUp", () => moveRelative(chat.id, -1), index > 0),
        tile(text("moveDown"), "KeyboardArrowDown", () => moveRelative(chat.id, 1), index >= 0 && index < ids.length - 1),
        tile(chat.pinned ? (text("unpin")) : (text("pin")), "PushPin", () => changeFlag(chat.id, true)),
        tile(chat.locked ? (text("unlock")) : (text("lock")), chat.locked ? "LockOpen" : "Lock", () => changeFlag(chat.id, false)));
      if (chat.parentChatId !== null) body.push(tile(text("promoteToRootConversation"), "VerticalAlignTop", () => promoteToRoot(chat.id)));
      body.push(tile(text("delete"), "DeleteOutline", () => deleteChat(chat.id), true, true));
    }
    if (staged.progress) {
      const { deletedChatIds, failedChatIds } = staged.progress;
      const result = format("deletedConversationS", deletedChatIds.length);
      body.push(ctx.UI.Text({ key: "sidebar-delete-result", fontSize: 11,
        text: failedChatIds.length ? result + format("chatsNotDeleted", failedChatIds.length) : result.trim(),
        color: failedChatIds.length ? colors.error : colors.onSurface }));
    }
    if (state.error !== "") body.push(ctx.UI.Text({ text: state.error, color: colors.error, fontSize: 11 }));
    body.push(ctx.UI.Row({ spacing: 8 }, [ctx.UI.TextButton({ text: text("cancel"), enabled: !state.busy, onClick: () => update({ dialog: null }) }),
      ...(staged.progress === null && staged.kind !== "chatActions" ? [ctx.UI.Button({ text: text("confirm"), enabled: !state.busy, onClick: () => run(submit) })] : [])]));
    const dialogBody = ctx.UI.Column({ padding: 20, spacing: 12, width: 320 }, body);
    content.push(ctx.UI.Dialog({ key: "sidebar-edit-dialog", closeOnDismissRequest: !state.busy, onDismissRequest: () => { if (!state.busy) update({ dialog: null }); } },
      staged.kind === "chatActions" ? ctx.UI.ScrollArea({ key: "sidebar-chat-actions-scroll" }, dialogBody) : dialogBody));
  }
  // Prepared data already makes the first tree usable. Refresh it in the
  // background so the initial lifecycle command does not wait on catalog IPC;
  // an authoritative response still replaces the projection when it arrives.
  const onLoad = prepared === null ? refresh : () => { void Promise.resolve().then(refresh).catch(() => {}); };
  return ctx.UI.LazyColumn({ key: "native-character-sidebar", fillMaxWidth: true, paddingBottom: 16, spacing: 0,
    ...(items === null ? {} : { viewport: { ...items.viewport, staticItemCount: rows.length } }),
    onLoad, onInputsChanged: refreshInputs, content });
}
