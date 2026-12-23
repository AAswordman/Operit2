import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { BindableChat, Card, Snapshot, StoreValues } from "./model";
import { renderManagedEntityScreen, type ManagedEntityRequest, type NativeEntityInput } from "./ui-entity-native";
import { initializationRecoveryUi } from "./ui-initialization-recovery";
import { nativeUi, readUiImport, uiRequest, uiState } from "./ui-controls";
import { memoryUi } from "./ui-memory-controls";
import { renderMemoryWorkspace, type MemoryTarget } from "./ui-memory-workspace";
import { groupPortrait, renderGroupAvatar } from "./group-avatar";
import { requireChatSelection } from "./chat-bindings";
import { cardDescription, text, format } from "./lang.js";

interface BindingDraft { selection: string; query: string; unbound: boolean; chats: BindableChat[]; selected: string[]; failures: Record<string, string>; completed: number; total: number }
type ManagementPanel = { type: "store"; store: StoreValues; create: boolean }
  | { type: "delete-store"; id: string; name: string }
  | { type: "import"; entity: "card" | "group"; format: "operit" | "tavern" }
  | { type: "binding"; draft: BindingDraft };
interface ManagementState { snapshot: Snapshot | null; busy: boolean; error: string; notice: string; panel: ManagementPanel | null; memory: MemoryTarget | null; navigation: number; defaultAvatar: string | null }

/** Resolves the memory owner selected in the persisted character configuration. */
export function cardMemoryTarget(card: Card): MemoryTarget {
  if (card.memoryBindingMode === "SHARED") {
    if (card.sharedMemoryId === null) throw new Error("请先为角色绑定共享记忆库");
    return { ownerKey: "shared:" + card.sharedMemoryId, name: card.name };
  }
  return { ownerKey: "character:" + card.id, name: card.name };
}

/** Names a persisted chat binding without substituting the current global role. */
export function chatBindingLabel(selection: string | null, snapshot: Snapshot): string {
  if (selection === null) return text("noCharacterBound");
  if (selection === "model:chat") return text("modelOnly");
  for (const card of snapshot.cards) if (selection === "card:" + card.id) return card.name;
  for (const group of snapshot.groups) if (selection === "group:" + group.id) return (text("group")) + group.name;
  return text("characterNoLongerAvailable");
}

/** Owns both management routes entirely in DSL, reusing the existing entity editor. */
export function renderManagement(ctx: ComposeDslContext, view: "characters" | "memory"): ComposeNode {
  const { state, live, update } = uiState<ManagementState>(ctx, "management:" + view, { snapshot: null, busy: false, error: "", notice: "", panel: null, memory: null, navigation: 0, defaultAvatar: null });
  const [managed, setManaged] = ctx.useState<ManagedEntityRequest | null>("managed-entity", null);
  const sequence = ctx.useRef("management-entity-sequence", 0);
  const recovery = initializationRecoveryUi(ctx, () => { void load(); });
  const libraryUi = view === "memory" ? memoryUi(ctx, !state.busy) : null;
  const ui = libraryUi ?? nativeUi(ctx, !state.busy);
  /** Serializes foreground operations and keeps failures visible beside their draft. */
  async function act(operation: () => Promise<void>): Promise<void> {
    if (live.current.busy) return;
    update({ busy: true, error: "", notice: "" });
    try { await operation(); } catch (error) { update({ error: String(error) }); }
    finally { update({ busy: false }); }
  }
  /** Refreshes the canonical aggregate without discarding local navigation or drafts. */
  async function refresh(): Promise<void> { update({ snapshot: await uiRequest({ action: "snapshot" }) }); }
  /** Loads management data and the packaged avatar independently of network resources. */
  async function load(): Promise<void> {
    await act(async () => { try { await refresh(); } catch (error) { recovery.reportFailure(error); throw error; } });
    try { update({ defaultAvatar: await ToolPkg.readResource("character_default_avatar", "operit-avatar.png") }); }
    catch (error) { update({ error: String(error) }); }
  }
  /** Opens the one existing native editor with a fresh request-scoped draft. */
  function entity(input: NativeEntityInput): void {
    if (live.current.busy) return;
    setManaged({ requestId: "management-" + (++sequence.current), input });
  }
  /** Refreshes list records after an entity transaction completes. */
  function finishEntity(result: { operation: "saved" | "deleted"; id: string } | null): void {
    setManaged(null); if (result !== null) void act(refresh);
  }
  /** Retains the selected owner explicitly when moving into memory management. */
  function memory(target: MemoryTarget, initial: "browse" | "profile" | "settings" = "browse"): void { update({ memory: { ...target, initial }, navigation: live.current.navigation + 1, error: "" }); }
  /** Opens a batch picker only after the canonical conversation list is available. */
  async function bindings(selection: string): Promise<void> {
    await act(async () => { update({ panel: { type: "binding", draft: { selection, query: "", unbound: false, chats: await uiRequest({ action: "listBindableChats" }), selected: [], failures: {}, completed: 0, total: 0 } } }); });
  }
  /** Applies draft changes without capturing a previously rendered batch selection. */
  function bindingChange(patch: Partial<BindingDraft>): void {
    const panel = live.current.panel; if (panel?.type !== "binding" || live.current.busy) return;
    update({ panel: { ...panel, draft: { ...panel.draft, ...patch } } });
  }
  /** Commits each chosen chat, retaining only failed selections for explicit retry. */
  async function submitBindings(): Promise<void> {
    await act(async () => {
      const panel = live.current.panel; if (panel?.type !== "binding") return;
      const draft = panel.draft, selection = draft.selection, snapshot = live.current.snapshot!;
      if (selection === "") throw new Error("请选择角色卡或群组");
      requireChatSelection(selection, snapshot.cards, snapshot.groups);
      const ids = draft.selected.filter(id => draft.chats.some(chat => chat.id === id && chat.selection !== selection));
      if (ids.length === 0) throw new Error("请选择要绑定的对话");
      const next = { ...draft, chats: draft.chats.map(chat => ({ ...chat })), failures: {} as Record<string, string>, completed: 0, total: ids.length, selected: [...ids] };
      update({ panel: { type: "binding", draft: next } });
      for (const chatId of ids) {
        try {
          const result = await uiRequest({ action: "writeChatBinding", chatId, selection });
          if (result.chatId !== chatId || result.selection !== selection) throw new Error("绑定结果与请求不一致");
          next.chats.find(chat => chat.id === chatId)!.selection = selection;
          next.selected = next.selected.filter(id => id !== chatId);
        } catch (error) { next.failures[chatId] = String(error); }
        next.completed++; update({ panel: { type: "binding", draft: { ...next } } });
      }
      if (next.selected.length === 0) update({ panel: null, notice: format("boundConversationS", ids.length) });
      else update({ error: text("someConversationsWereNotBoundTheFailedSelectionsAreKeptSoYouCanR") });
    });
  }
  /** Renders draft controls without mounting an HTML page behind them. */
  function panelBody(panel: ManagementPanel): ComposeNode[] {
    switch (panel.type) {
      case "store": return [ui.field("store-name", text("name"), panel.store.name, name => update({ panel: { ...panel, store: { ...panel.store, name } } })), ui.primary("store-save", text("save"), () => act(async () => { const current = live.current.panel; if (current?.type !== "store") return; update({ snapshot: await uiRequest({ action: "saveStore", store: current.store, create: current.create }), panel: null }); }))];
      case "delete-store": return [ui.text(format("deleteSharedMemoryLibraryThisAffectsTheLinkedCharacters", panel.name)), ui.primary("store-delete-confirm", text("delete2"), () => act(async () => update({ snapshot: await uiRequest({ action: "deleteStore", id: panel.id }), panel: null })))];
      case "import": return [...(panel.entity === "card" ? [ui.choose("import-format", text("characterFormat"), panel.format, [{ id: "operit", label: "Operit JSON" }, { id: "tavern", label: "Tavern JSON" }], format => update({ panel: { ...panel, format: format as "operit" | "tavern" } }))] : []),
        ui.text(panel.entity === "card" ? (text("chooseACharacterCardJsonFileOperitAndTavernFormatsAreSupported")) : (text("chooseAnOperitJsonFileExportedFromAGroup"))),
        ui.primary("import-submit", text("chooseJsonFileAndImport"), () => act(async () => { const current = live.current.panel; if (current?.type !== "import") return; const imported = await readUiImport(ctx, current.entity === "card" ? current.format : undefined); if (imported === null) return; update({ snapshot: await uiRequest(current.entity === "card" ? { action: "importCharacter", ...imported } : { action: "importGroup", content: imported.content }), panel: null, notice: text("importComplete") }); }))];
      case "binding": {
        const draft = panel.draft, snapshot = state.snapshot!;
        const query = draft.query.trim().toLocaleLowerCase();
        const visible = draft.chats.filter(chat => (!draft.unbound || chat.selection === null || chat.selection === "model:chat") && (query === "" || [chat.title, chatBindingLabel(chat.selection, snapshot)].some(text => text.toLocaleLowerCase().includes(query))));
        const selectable = visible.filter(chat => chat.selection !== draft.selection);
        const all = selectable.length > 0 && selectable.every(chat => draft.selected.includes(chat.id));
        return [ui.text(text("assignACharacterCardOrGroupToExistingConversations"), true), ui.text(text("afterBindingTheConversationsContinueWithTheSelectedCharacterCard")),
          ui.choose("binding-selection", text("bindToCharacterCardOrGroup"), draft.selection, [...snapshot.cards.map(card => ({ id: "card:" + card.id, label: (text("characterCard2")) + card.name })), ...snapshot.groups.map(group => ({ id: "group:" + group.id, label: (text("group")) + group.name }))], selection => bindingChange({ selection, selected: draft.selected.filter(id => draft.chats.some(chat => chat.id === id && chat.selection !== selection)), failures: {} })),
          ui.field("binding-query", text("searchConversationsOrCurrentCharacter"), draft.query, query => bindingChange({ query })), ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [ctx.UI.Box({ weight: 1 }, ui.choices("binding-filter", "", draft.unbound ? "unbound" : "all", [{ id: "all", label: text("allConversations") }, { id: "unbound", label: text("unbound2") }], value => bindingChange({ unbound: value === "unbound" }))),
          ui.button("binding-select-visible", all ? (text("clearSelection")) : (text("selectAllResults")), () => { const selected = new Set(draft.selected); for (const chat of selectable) { if (all) selected.delete(chat.id); else selected.add(chat.id); } bindingChange({ selected: [...selected] }); }, draft.selection !== "")]),
          ui.text(state.busy ? (format("binding", draft.completed, draft.total)) : (format("selectedShown", draft.selected.length, visible.length)), false, "binding-status"),
          ...visible.map(chat => ctx.UI.Row({ key: "binding-chat:" + chat.id, fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [ctx.UI.Checkbox({ key: "binding-check:" + chat.id, checked: draft.selected.includes(chat.id), enabled: !state.busy && draft.selection !== "" && chat.selection !== draft.selection, onCheckedChange: checked => bindingChange({ selected: checked ? [...new Set([...draft.selected, chat.id])] : draft.selected.filter(id => id !== chat.id) }) }), ctx.UI.Column({ weight: 1, spacing: 4 }, [ui.text(chat.title + (chat.isCurrent ? (text("currentConversation")) : ""), true), ui.text(chatBindingLabel(chat.selection, snapshot) + (format("messages", chat.messageCount))), ...(draft.failures[chat.id] ? [ui.text(draft.failures[chat.id])] : [])])])),
          ...(visible.length === 0 ? [ui.text(text("noMatchingConversations"))] : []), ui.primary("binding-submit", state.busy ? (text("binding2")) : draft.selected.length > 0 ? (format("bindConversationS", draft.selected.length)) : (text("bindConversations")), submitBindings, draft.selection !== "" && draft.selected.length > 0)];
      }
    }
  }
  if (recovery.panel !== null) return recovery.panel;

  const snapshot = state.snapshot;
  const children: ComposeNode[] = [];
  if (state.error !== "") children.push(ctx.UI.Text({ key: "management-error", text: state.error, color: ctx.MaterialTheme.colorScheme.error }));
  if (state.notice !== "") children.push(ui.text(state.notice));
  if (snapshot !== null) {
    if (view === "characters") {
      children.push(ctx.UI.Row({ key: "management-actions", fillMaxWidth: true, paddingBottom: 8, horizontalArrangement: "end", verticalAlignment: "center" }, [ui.sectionAction("bind-chats", text("bindConversations"), "ChatBubbleOutline", () => bindings(""), snapshot.cards.length + snapshot.groups.length > 0)]));
      const cards = snapshot.cards.map(card => {
        const active = "CharacterCard" in snapshot.active && snapshot.active.CharacterCard.id === card.id;
        return ui.tile("card:" + card.id, card.name, cardDescription(card.name, card.description), [card.chatModelBindingMode === "FIXED_MODEL" ? (text("fixedModel")) : (text("followGlobalModel")), card.memoryBindingMode === "SHARED" ? (text("sharedMemory")) : (text("characterMemory")), ...snapshot.tags.filter(tag => card.attachedTagIds.includes(tag.id)).map(tag => tag.name)], [
          ui.iconButton("card-bind:" + card.id, text("bindConversations"), "ChatBubbleOutline", () => bindings("card:" + card.id)),
          ui.iconButton("card-memory:" + card.id, text("openMemoryGraph"), "AccountTreeOutlined", () => act(async () => memory(cardMemoryTarget(card)))),
          ui.iconButton("card-user:" + card.id, text("editUserProfile"), "AccountBoxOutlined", () => act(async () => memory(cardMemoryTarget(card), "profile"))),
          active ? ui.activePill() : ui.sectionAction("card-activate:" + card.id, text("use"), "", () => act(async () => update({ snapshot: await uiRequest({ action: "activate", type: "card", id: card.id }) }))),
        ], active, () => entity({ mode: "edit", entity: "card", id: card.id }), card.avatarUri ?? state.defaultAvatar);
      });
      children.push(ui.section("character-section", text("characterCards"), "BadgeOutlined", [ui.menu("add-card", text("add"), "Add", [{ key: "create-card", label: text("newCharacterCard"), name: "Add", action: () => entity({ mode: "create", entity: "card", id: "" }) }, { key: "import-card", label: text("importCharacterCard"), name: "Upload", action: () => update({ panel: { type: "import", entity: "card", format: "operit" } }) }])], cards.length === 0 ? [ui.text(text("noCharacterCardsYetTapCreateToAddOne"))] : cards));
      const groups = snapshot.groups.map(group => {
        const active = "CharacterGroup" in snapshot.active && snapshot.active.CharacterGroup.id === group.id;
        return ui.tile("group:" + group.id, group.name, group.members.map(member => snapshot.cards.find(card => card.id === member.characterCardId)?.name ?? (text("deletedCharacter"))).join(text("label")), [format("characterS", group.members.length)], [ui.iconButton("group-bind:" + group.id, text("bindConversations"), "ChatBubbleOutline", () => bindings("group:" + group.id)), active ? ui.activePill() : ui.sectionAction("group-activate:" + group.id, text("use"), "", () => act(async () => update({ snapshot: await uiRequest({ action: "activate", type: "group", id: group.id }) })))], active, () => entity({ mode: "edit", entity: "group", id: group.id }), null, "GroupsOutlined", renderGroupAvatar(ctx, groupPortrait(group, snapshot.cards), state.defaultAvatar, 32, "management-avatar:" + group.id));
      });
      children.push(ui.section("group-section", text("groups"), "GroupsOutlined", [ui.menu("add-group", text("add"), "Add", [{ key: "create-group", label: text("newGroup"), name: "Add", action: () => entity({ mode: "create", entity: "group", id: "" }) }, { key: "import-group", label: text("importGroup"), name: "Upload", action: () => update({ panel: { type: "import", entity: "group", format: "operit" } }) }])], groups.length === 0 ? [ui.text(text("noGroupsYetTapAddToCreateOrImportAGroup"))] : groups));
    } else if (libraryUi !== null) {
      const colors = ctx.MaterialTheme.colorScheme;
      /** Opens the graph from the row and keeps profile and settings one tap away. */
      function library(key: string, title: string, subtitle: string, leading: ComposeNode, target: MemoryTarget | null,
          controls: ComposeNode[], scope = ""): ComposeNode {
        if (target === null) return libraryUi!.actionTile(key, leading, title, subtitle, controls);
        const id = target.ownerKey + scope;
        const ready = snapshot!.memoryOwnerKeys.includes(target.ownerKey);
        const actions = ready ? [
          ui.iconButton("library-user:" + id, text("userProfile"), "AccountBoxOutlined", () => memory(target, "profile")),
          ui.iconButton("library-settings:" + id, text("memorySettings"), "Tune", () => memory(target, "settings")),
        ] : [ui.iconButton("library-create:" + id, text("create"), "Add", () => act(async () => {
          update({ snapshot: await uiRequest({ action: "createMemoryLibrary", ownerKey: target.ownerKey }) });
        }))];
        const trailing = ctx.UI.Row({ verticalAlignment: "center" }, [...actions, ...controls]);
        return ctx.UI.Box({ key, fillMaxWidth: true }, libraryUi!.actionTile(ready ? "library-open:" + id : key + "-row",
          leading, title, subtitle, [trailing], ready ? () => memory(target) : undefined));
      }
      const global = ([
        ["userDescriptionEnabled", text("provideUserProfileToModels"), text("suppliesTheUserProfileWhileChatsRunTurningThisOffDoesNotDeleteUs")],
        ["autoUpdateEnabled", text("autoOrganize"), text("allowsAutomaticCandidateQueuingAndScheduledExtractionTurningThis")],
      ] as const).map(([key, label, hint]) => libraryUi.toggle("memory-preference:" + key, label, snapshot.memoryPreferences[key],
        value => act(async () => {
          const memoryPreferences = await uiRequest({ action: "writeGlobalMemoryPreference", key, value });
          update({ snapshot: { ...live.current.snapshot!, memoryPreferences } });
        }), hint, key === "userDescriptionEnabled" ? "AssignmentIndOutlined" : "AutoAwesome"));
      children.push(libraryUi.section("global-memory-section", text("globalMemorySettings"), "Tune", [], global));
      const stores = snapshot.stores.map(store => library("store:" + store.id, store.name,
        format("characterSBound", snapshot.cards.filter(card => card.memoryBindingMode === "SHARED" && card.sharedMemoryId === store.id).length),
        libraryUi.badge("HubOutlined", 28), { ownerKey: "shared:" + store.id, name: store.name }, [
          ui.iconButton("store-edit:" + store.id, text("editSharedMemoryLibrary"), "EditOutlined", () => update({ panel: { type: "store", create: false, store: { id: store.id, name: store.name } } })),
          ui.iconButton("store-delete:" + store.id, text("deleteSharedMemoryLibrary"), "DeleteOutline", () => update({ panel: { type: "delete-store", id: store.id, name: store.name } })),
        ]));
      const create = ctx.UI.Row({ key: "create-store", height: 26, paddingHorizontal: 8, spacing: 3,
        verticalAlignment: "center", background: colors.surfaceContainerHigh, backgroundShape: { cornerRadius: 13 },
        modifier: ctx.Modifier.border(0.8, colors.outlineVariant.copy({ alpha: 0.45 }), { cornerRadius: 13 }),
        ...(!state.busy ? { onClick: () => update({ panel: { type: "store", create: true, store: { id: "", name: "" } } }) } : {}) }, [
        ctx.UI.Icon({ name: "Add", size: 13, tint: colors.primary }), ctx.UI.Text({ text: text("create"), fontSize: 12 }),
      ]);
      const shared = libraryUi.section("shared-memory-section", text("sharedMemoryLibraries"), "HubOutlined", [create], stores.length ? stores : [
        ctx.UI.Text({ text: text("noSharedMemoryLibrariesYetCreateOneToShareItAcrossCharacterCards"), fontSize: 12, color: colors.onSurfaceVariant }),
      ]);
      const cards = snapshot.cards.map(card => {
        const missing = card.memoryBindingMode === "SHARED" && !snapshot.stores.some(store => store.id === card.sharedMemoryId);
        const target = missing ? null : cardMemoryTarget(card);
        const active = "CharacterCard" in snapshot.active && snapshot.active.CharacterCard.id === card.id;
        const avatar = card.avatarUri ?? state.defaultAvatar;
        const details = [card.memoryBindingMode === "SHARED" ? text("sharedMemory") : text("characterMemory")];
        if (missing) details.push(text("memoryLibraryNeedsRebinding"));
        else if (target !== null && !snapshot.memoryOwnerKeys.includes(target.ownerKey)) details.push(text("noMemoryLibraryForThisCharacter"));
        if (active) details.push(text("inUse"));
        const portrait = avatar
          ? ctx.UI.Image({ uri: avatar, width: 28, height: 28, contentScale: "crop", modifier: ctx.Modifier.clip({ type: "circle" }) })
          : libraryUi.badge("PersonOutline", 28);
        const controls = missing ? [ui.iconButton("memory-rebind:" + card.id, text("rebindMemoryLibrary"), "EditOutlined",
          () => entity({ mode: "edit", entity: "card", id: card.id }))] : [];
        return library("memory-card:" + card.id, card.name, details.join(" · "), portrait, target, controls,
          card.memoryBindingMode === "SHARED" ? ":card:" + card.id : "");
      });
      children.push(libraryUi.section("character-memory-section", text("characterMemoryLibraries"), "BadgeOutlined", [], cards), shared);
    }
  } else children.push(ui.text(state.busy ? (text("loading")) : (text("couldNotLoadPleaseTryAgain"))));
  const overlays: ComposeNode[] = [];
  if (state.panel !== null) {
    const panel = state.panel, fields = panelBody(panel), submit = fields.pop()!;
    const close = (): void => { if (!live.current.busy) update({ panel: null, error: "" }); };
    const title = panel.type === "binding" ? (text("bindConversationsInBulk")) : panel.type === "import" ? panel.entity === "card" ? (text("importCharacterCard")) : (text("importGroup")) : panel.type === "delete-store" ? (text("deleteSharedMemoryLibrary")) : panel.create ? (text("createSharedMemoryLibrary")) : (text("editSharedMemoryLibrary"));
    const messages = state.error === "" ? [] : [ctx.UI.Text({ text: state.error, color: ctx.MaterialTheme.colorScheme.error })];
    const body = panel.type === "binding" ? ctx.UI.Column({ fillMaxSize: true }, [
      ctx.UI.Column({ fillMaxWidth: true, paddingHorizontal: 18, spacing: 6 }, fields.filter(node => !String(node.props?.key ?? "").startsWith("binding-chat:") && node.props?.key !== "binding-status")),
      ui.list("binding-chat-list", [...messages, ...fields.filter(node => String(node.props?.key ?? "").startsWith("binding-chat:"))]),
    ]) : ui.list("management-form", [...messages, ...fields]);
    const cancel = ui.button("management-back", text("cancel"), close);
    const status = fields.find(node => node.props?.key === "binding-status");
    const footer = panel.type !== "binding" ? [cancel, submit] : [ui.size.width <= 600
      ? ctx.UI.Column({ fillMaxWidth: true, spacing: 8 }, [status!, ctx.UI.Row({ fillMaxWidth: true, horizontalArrangement: "end", verticalAlignment: "center", spacing: 8 }, [cancel, submit])])
      : ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [ctx.UI.Box({ weight: 1 }, status!), cancel, submit])];
    overlays.push(ui.dialog("management-dialog", title, body, footer, close, panel.type === "binding" || panel.type === "import" ? "large" : "compact"));
  }
  if (state.memory !== null) {
    const workspace = renderMemoryWorkspace(ctx, state.memory, () => update({ memory: null }), "management-memory:" + state.navigation);
    if (state.memory.initial === "browse") return ctx.UI.Box({ key: "management-memory-page", fillMaxSize: true, modifier: ui.measure }, workspace);
    overlays.push(workspace);
  }
  if (managed !== null) overlays.push(renderManagedEntityScreen(ctx, managed, finishEntity));
  return ctx.UI.Box({ key: "management-root", fillMaxSize: true, modifier: ui.measure, onLoad: load }, [ctx.UI.Column({ fillMaxSize: true }, [ctx.UI.LazyColumn({ key: "management-list", weight: 1, fillMaxWidth: true, paddingHorizontal: ui.size.width <= 600 ? 12 : 16, paddingTop: 12, paddingBottom: 20 }, children)]), ...overlays]);
}
