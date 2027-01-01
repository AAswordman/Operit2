import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { BindableChat, Card, Snapshot, StoreValues } from "./model";
import { renderManagedEntityScreen, type ManagedEntityRequest, type NativeEntityInput } from "./ui-entity-native";
import { initializationRecoveryUi } from "./ui-initialization-recovery";
import { nativeUi, readUiImport, uiRequest, uiState } from "./ui-controls";
import { InputError, uiFeedback } from "./ui-feedback";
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
    if (card.sharedMemoryId === null) throw new InputError(text("selectASharedMemoryStore"));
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
  const [pageWidth, setPageWidth] = ctx.useState("management-width", 0);
  const [managed, setManaged] = ctx.useState<ManagedEntityRequest | null>("managed-entity", null);
  const sequence = ctx.useRef("management-entity-sequence", 0);
  const recovery = initializationRecoveryUi(ctx, () => { void load(); });
  const ui = nativeUi(ctx, !state.busy);
  /** Serializes foreground operations and keeps failures visible beside their draft. */
  async function act(operation: () => Promise<void>): Promise<void> {
    if (live.current.busy) return;
    update({ busy: true, error: "", notice: "" });
    try { await operation(); } catch (error) { update({ error: uiFeedback(error, live.current.panel?.type === "import" ? "importFileFailed" : "actionFailed") }); }
    finally { update({ busy: false }); }
  }
  /** Refreshes the canonical aggregate without discarding local navigation or drafts. */
  async function refresh(): Promise<void> { update({ snapshot: await uiRequest({ action: "snapshot" }) }); }
  /** Loads management data and the packaged avatar independently of network resources. */
  async function load(): Promise<void> {
    await act(async () => { try { await refresh(); } catch { recovery.reportFailure(); } });
    try { update({ defaultAvatar: await ToolPkg.readResource("character_default_avatar", "operit-avatar.png") }); }
    catch { /* The icon plate already represents cards without an avatar. */ }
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
      if (selection === "") throw new InputError(text("bindToCharacterCardOrGroup"));
      requireChatSelection(selection, snapshot.cards, snapshot.groups);
      const ids = draft.selected.filter(id => draft.chats.some(chat => chat.id === id && chat.selection !== selection));
      if (ids.length === 0) throw new InputError(text("bindConversations"));
      const next = { ...draft, chats: draft.chats.map(chat => ({ ...chat })), failures: {} as Record<string, string>, completed: 0, total: ids.length, selected: [...ids] };
      update({ panel: { type: "binding", draft: next } });
      for (const chatId of ids) {
        try {
          const result = await uiRequest({ action: "assignChatBinding", chatId, selection });
          if (result.chatId !== chatId || result.selection !== selection) throw new Error("绑定结果与请求不一致");
          next.chats.find(chat => chat.id === chatId)!.selection = selection;
          next.selected = next.selected.filter(id => id !== chatId);
        } catch (error) { next.failures[chatId] = uiFeedback(error, "characterSwitchFailed"); }
        next.completed++; update({ panel: { type: "binding", draft: { ...next } } });
      }
      if (next.selected.length === 0) update({ panel: null, notice: format("boundConversationS", ids.length) });
      else update({ error: text("someConversationsWereNotBoundTheFailedSelectionsAreKeptSoYouCanR") });
    });
  }
  /** Closes the current form only after its foreground work finishes. */
  function closePanel(): void {
    if (!live.current.busy) update({ panel: null, error: "" });
  }
  /** Saves the current store draft with its stable identity. */
  async function saveStore(): Promise<void> {
    const panel = live.current.panel;
    if (panel?.type !== "store") return;
    if (!panel.store.name.trim()) throw new InputError(format("requiredField", text("name")));
    const snapshot = await uiRequest({ action: "saveStore", store: panel.store, create: panel.create });
    update({ snapshot, panel: null });
  }
  /** Reads the selected file once and dispatches the corresponding import operation. */
  async function importEntity(): Promise<void> {
    const panel = live.current.panel;
    if (panel?.type !== "import") return;
    const imported = await readUiImport(ctx, panel.entity === "card" ? panel.format : undefined);
    if (!imported) return;
    const snapshot = await uiRequest(panel.entity === "card"
      ? { action: "importCharacter", ...imported }
      : { action: "importGroup", content: imported.content });
    update({ snapshot, panel: null, notice: text("importComplete") });
  }
  /** Uses the same portrait in the management list and the selected binding target. */
  function cardPortrait(card: Card): ComposeNode {
    const avatar = card.avatarUri ?? state.defaultAvatar;
    return avatar ? ctx.UI.Image({ uri: avatar, width: 32, height: 32, contentScale: "crop",
      modifier: ctx.Modifier.clip({ type: "circle" }) }) : ui.badge("PersonOutline", 32);
  }
  /** Lets the whole target row open the native role menu. */
  function bindingTarget(draft: BindingDraft, snapshot: Snapshot): ComposeNode {
    const colors = ctx.MaterialTheme.colorScheme;
    const targets = [
      ...snapshot.cards.map(card => ({ id: "card:" + card.id, name: card.name, icon: "BadgeOutlined",
        label: text("characterCard2") + card.name,
        portrait: () => cardPortrait(card) })),
      ...snapshot.groups.map(group => ({ id: "group:" + group.id, name: group.name, icon: "GroupsOutlined",
        label: text("group") + group.name,
        portrait: () => renderGroupAvatar(ctx, groupPortrait(group, snapshot.cards), state.defaultAvatar, 32, "binding-avatar") })),
    ];
    const current = targets.find(target => target.id === draft.selection);
    const prompt = text("bindToCharacterCardOrGroup");
    const frame = ui.rowStyle(false);
    const dialogWidth = Math.min(560, pageWidth - 32);
    const anchor = ctx.UI.Row({ ...frame, modifier: frame.modifier.width(Math.max(0, dialogWidth - 32)),
      paddingHorizontal: 12, paddingVertical: 8, verticalAlignment: "center", spacing: 9 }, [
      current ? current.portrait() : ui.badge("BadgeOutlined", 32),
      ...(current ? [ui.text(text("bindingTarget"))] : []),
      ctx.UI.Text({ text: current ? current.name : prompt, weight: 1, maxLines: 1, overflow: "ellipsis",
        fontSize: 13.5, fontWeight: "600", color: colors.onSurface }),
      ctx.UI.Icon({ name: "KeyboardArrowDown", size: 18, tint: colors.onSurfaceVariant }),
    ]);
    if (state.busy) return anchor;
    return ctx.UI.MenuAnchor({ key: "binding-selection", tooltip: prompt, anchor, itemHeight: 42,
      onSelect: index => {
        const selection = targets[index].id;
        if (selection === draft.selection) return;
        const selected = new Set(draft.selected);
        for (const chat of draft.chats) if (chat.selection === selection) selected.delete(chat.id);
        bindingChange({ selection, selected: [...selected], failures: {} });
      },
    }, targets.map(target => ctx.UI.Row({ spacing: 9, verticalAlignment: "center" }, [
      ctx.UI.Icon({ name: target === current ? "Check" : target.icon, size: 17,
        tint: target === current ? colors.primary : colors.onSurfaceVariant }),
      ctx.UI.Text({ text: target.label, fontSize: 13, maxLines: 1, overflow: "ellipsis",
        color: target === current ? colors.primary : colors.onSurface }),
    ])));
  }
  /** Marks existing character and group bindings separately from model-only chats. */
  function hasRole(chat: BindableChat): boolean {
    return chat.selection !== null && chat.selection !== "model:chat";
  }
  /** Keeps filters and the action bar fixed while conversations scroll between them. */
  function bindingPanel(draft: BindingDraft, snapshot: Snapshot, messages: ComposeNode[], cancel: ComposeNode): ComposeNode {
    const colors = ctx.MaterialTheme.colorScheme;
    const selected = new Set(draft.selected);
    const query = draft.query.trim().toLocaleLowerCase();
    const visible = draft.chats.filter(chat => {
      if (draft.unbound && hasRole(chat)) return false;
      return !query || [chat.title, chatBindingLabel(chat.selection, snapshot)].some(label => label.toLocaleLowerCase().includes(query));
    });
    const selectable = visible.filter(chat => chat.selection !== draft.selection);
    const all = selectable.length > 0 && selectable.every(chat => selected.has(chat.id));
    const enabled = !state.busy && draft.selection !== "";
    /** Keeps other search results selected when this visible set changes. */
    function chooseChats(chats: BindableChat[], checked: boolean): void {
      const next = new Set(selected);
      for (const chat of chats) {
        if (checked) next.add(chat.id); else next.delete(chat.id);
      }
      bindingChange({ selected: [...next] });
    }
    /** Makes the whole row selectable and keeps the current-chat marker separate from its title. */
    function chatRow(chat: BindableChat): ComposeNode {
      const bound = chat.selection === draft.selection;
      const checked = selected.has(chat.id);
      const canSelect = enabled && !bound;
      const checkbox = ctx.UI.Checkbox({ key: "binding-check:" + chat.id, checked: checked || bound, enabled: canSelect,
        width: 22, height: 22, onCheckedChange: value => chooseChats([chat], value) });
      const status = bound ? text("alreadyBound") : chatBindingLabel(chat.selection, snapshot);
      const current = chat.isCurrent ? [ctx.UI.Text({ text: text("currentConversation"), fontSize: 10.5, fontWeight: "500",
        color: colors.primary, background: colors.primary.copy({ alpha: 0.10 }), backgroundShape: { cornerRadius: 6 },
        paddingHorizontal: 7, paddingVertical: 3 })] : [];
      const row = ui.actionTile("binding-chat:" + chat.id, checkbox, chat.title, status + format("messages", chat.messageCount),
        current, canSelect ? () => chooseChats([chat], !checked) : undefined, checked);
      const failure = draft.failures[chat.id];
      return failure ? ctx.UI.Column({ spacing: 4 }, [row, ctx.UI.Text({ text: failure, color: colors.error, fontSize: 12 })]) : row;
    }
    const search = ctx.UI.TextField({ key: "binding-query", placeholder: text("searchConversationsOrCurrentCharacter"),
      value: draft.query, singleLine: true, readOnly: state.busy, fillMaxWidth: true, decoration: ui.decoration,
      style: { fontSize: 13 }, leadingIcon: ctx.UI.Icon({ name: "Search", size: 18, tint: colors.onSurfaceVariant }),
      onValueChange: query => bindingChange({ query }) });
    const canSelectAll = enabled && selectable.length > 0;
    const filters = ctx.UI.Row({ fillMaxWidth: true, paddingEnd: 16, verticalAlignment: "center" }, [
      ctx.UI.Box({ weight: 1 }, ui.tabs("binding-filter", [
        { id: "all", label: text("allConversations") }, { id: "unbound", label: text("unbound2") },
      ], draft.unbound ? "unbound" : "all", value => bindingChange({ unbound: value === "unbound" }))),
      ctx.UI.TextButton({ key: "binding-select-visible", height: 36, enabled: canSelectAll,
        contentPadding: { horizontal: 8, vertical: 4 }, onClick: () => chooseChats(selectable, !all) },
        ctx.UI.Text({ text: text(all ? "clearSelection" : "selectAllResults"), fontSize: 12, fontWeight: "600",
          color: canSelectAll ? colors.primary : colors.onSurface.copy({ alpha: 0.38 }) })),
    ]);
    const rows = visible.length ? visible.map(chatRow) : [ui.text(text("noMatchingConversations"))];
    const body = ctx.UI.Column({ fillMaxSize: true }, [
      ctx.UI.Column({ fillMaxWidth: true, paddingHorizontal: 16, paddingTop: 6, spacing: 8 }, [bindingTarget(draft, snapshot), search]),
      filters,
      ctx.UI.LazyColumn({ key: "binding-chat-list", weight: 1, fillMaxWidth: true, paddingHorizontal: 16, spacing: 6 },
        [...messages, ...rows]),
    ]);
    const replacements = draft.chats.filter(chat => selected.has(chat.id) && hasRole(chat)).length;
    const status = state.busy ? format("binding", draft.completed, draft.total)
      : replacements ? format("bindingReplacements", replacements) : format("bindingShown", visible.length);
    const label = state.busy ? text("binding2") : selected.size ? format("bindConversationS", selected.size) : text("bindConversations");
    const footer = ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [
      ctx.UI.Box({ weight: 1 }, ui.text(status, false, "binding-status")), cancel,
      ui.primary("binding-submit", label, submitBindings, enabled && selected.size > 0),
    ]);
    // Size against the original list so the dialog stays still while filtering.
    const height = Math.min(640, 300 + Math.max(1, draft.chats.length) * 62);
    return ui.dialog("management-dialog", text("bindConversationsInBulk"), body, [footer], closePanel, "large", undefined, height, "ChatBubbleOutline");
  }
  /** Keeps each management form's title, input controls and submit action together. */
  function managementDialog(panel: ManagementPanel): ComposeNode {
    const cancel = ui.button("management-back", text("cancel"), closePanel);
    const fields = state.error ? [ctx.UI.Text({ text: state.error, color: ctx.MaterialTheme.colorScheme.error })] : [];
    if (panel.type === "binding") return bindingPanel(panel.draft, state.snapshot!, fields, cancel);
    let title: string, submit: ComposeNode;
    switch (panel.type) {
      case "store":
        title = text(panel.create ? "createSharedMemoryLibrary" : "editSharedMemoryLibrary");
        fields.push(ui.field("store-name", text("name"), panel.store.name,
          name => update({ panel: { ...panel, store: { ...panel.store, name } } })));
        submit = ui.primary("store-save", text("save"), () => act(saveStore));
        break;
      case "delete-store":
        title = text("deleteSharedMemoryLibrary");
        fields.push(ui.text(format("deleteSharedMemoryLibraryThisAffectsTheLinkedCharacters", panel.name)));
        submit = ui.primary("store-delete-confirm", text("delete2"), () => act(async () => {
          const snapshot = await uiRequest({ action: "deleteStore", id: panel.id });
          update({ snapshot, panel: null });
        }));
        break;
      case "import":
        title = text(panel.entity === "card" ? "importCharacterCard" : "importGroup");
        if (panel.entity === "card") fields.push(ui.choose("import-format", text("characterFormat"), panel.format, [
          { id: "operit", label: "Operit JSON" }, { id: "tavern", label: "Tavern JSON" },
        ], format => update({ panel: { ...panel, format: format as "operit" | "tavern" } })));
        fields.push(ui.text(text(panel.entity === "card" ? "chooseACharacterCardJsonFileOperitAndTavernFormatsAreSupported"
          : "chooseAnOperitJsonFileExportedFromAGroup")));
        submit = ui.primary("import-submit", text("chooseJsonFileAndImport"), () => act(importEntity));
        break;
    }
    return ui.dialog("management-dialog", title, ui.list("management-form", fields), [cancel, submit], closePanel,
      "compact", undefined, panel.type === "import" ? 320 : 240, panel.type === "import" ? "Upload" : "HubOutlined");
  }
  /** Keeps the activation state visible and lets the content open the editor. */
  function entityRow(kind: "card" | "group", id: string, name: string, description: string, details: string,
      portrait: ComposeNode, active: boolean, extra: ComposeNode[] = []): ComposeNode {
    const key = kind + ":" + id;
    const colors = ctx.MaterialTheme.colorScheme;
    const activation = active
      ? ctx.UI.Text({ text: text("inUse"), fontSize: 11, fontWeight: "600", color: colors.primary, paddingHorizontal: 5 })
      : ui.sectionAction(kind + "-activate:" + id, text("use"), "", () => act(async () => {
          update({ snapshot: await uiRequest({ action: "activate", type: kind, id }) });
        }));
    return ctx.UI.Row({ key, fillMaxWidth: true, paddingStart: 10, paddingEnd: 6, paddingVertical: 8,
      spacing: 4, verticalAlignment: "center", ...ui.rowStyle(active) }, [
      ctx.UI.Row({ key: key + "-open", weight: 1, spacing: 8, verticalAlignment: "center",
        onClick: () => entity({ mode: "edit", entity: kind, id }) }, [
        portrait,
        ctx.UI.Column({ weight: 1, spacing: 2 }, [
          ctx.UI.Text({ text: name, fontWeight: "600", fontSize: 13, maxLines: 1, overflow: "ellipsis",
            color: active ? colors.primary : colors.onSurface }),
          ...(description ? [ctx.UI.Text({ text: description, fontSize: 11.5, maxLines: 1,
            color: colors.onSurfaceVariant, overflow: "ellipsis" })] : []),
          ctx.UI.Text({ text: details, fontSize: 10.5, maxLines: 1, color: colors.onSurfaceVariant, overflow: "ellipsis" }),
        ]),
      ]),
      ctx.UI.Row({ verticalAlignment: "center" }, [
        ui.iconButton(kind + "-bind:" + id, text("bindConversations"), "ChatBubbleOutline", () => bindings(key)),
        ...extra, activation,
      ]),
    ]);
  }
  /** Uses the same create and import menu for both entity kinds. */
  function addMenu(kind: "card" | "group"): ComposeNode {
    return ui.menu("add-" + kind, text("add"), "Add", [
      { key: "create-" + kind, label: text(kind === "card" ? "newCharacterCard" : "newGroup"),
        name: "Add", action: () => entity({ mode: "create", entity: kind, id: "" }) },
      { key: "import-" + kind, label: text(kind === "card" ? "importCharacterCard" : "importGroup"),
        name: "Upload", action: () => update({ panel: { type: "import", entity: kind, format: "operit" } }) },
    ]);
  }
  if (recovery.panel !== null) return recovery.panel;

  const snapshot = state.snapshot;
  const children: ComposeNode[] = [];
  if (!state.panel && state.error !== "") children.push(ctx.UI.Text({ key: "management-error", text: state.error, color: ctx.MaterialTheme.colorScheme.error }));
  if (state.notice !== "") children.push(ui.text(state.notice));
  if (snapshot !== null) {
    if (view === "characters") {
      const cards = snapshot.cards.map(card => {
        const active = "CharacterCard" in snapshot.active && snapshot.active.CharacterCard.id === card.id;
        const portrait = cardPortrait(card);
        const details = [
          text(card.chatModelBindingMode === "FIXED_MODEL" ? "fixedModel" : "followGlobalModel"),
          text(card.memoryBindingMode === "SHARED" ? "sharedMemory" : "characterMemory"),
          ...snapshot.tags.filter(tag => card.attachedTagIds.includes(tag.id)).map(tag => tag.name),
        ];
        const shortcuts = ui.menu("card-more:" + card.id, text("moreActions"), "MoreVert", [
          { key: "card-memory:" + card.id, label: text("openMemoryGraph"), name: "AccountTreeOutlined",
            action: () => act(async () => memory(cardMemoryTarget(card))) },
          { key: "card-user:" + card.id, label: text("editUserProfile"), name: "AccountBoxOutlined",
            action: () => act(async () => memory(cardMemoryTarget(card), "profile")) },
        ], true);
        return entityRow("card", card.id, card.name, cardDescription(card.name, card.description),
          details.join(" · "), portrait, active, [shortcuts]);
      });
      const bind = ui.iconButton("bind-chats", text("bindConversations"), "ChatBubbleOutline",
        () => bindings(""), snapshot.cards.length + snapshot.groups.length > 0);
      children.push(ui.section("character-section", text("characterCards"), "BadgeOutlined", [bind, addMenu("card")],
        cards.length ? cards : [ui.text(text("noCharacterCardsYetTapCreateToAddOne"))]));

      const names = new Map(snapshot.cards.map(card => [card.id, card.name]));
      const groups = snapshot.groups.map(group => {
        const active = "CharacterGroup" in snapshot.active && snapshot.active.CharacterGroup.id === group.id;
        const members = group.members.map(member => names.get(member.characterCardId) ?? text("deletedCharacter"));
        const portrait = renderGroupAvatar(ctx, groupPortrait(group, snapshot.cards), state.defaultAvatar, 32, "management-avatar:" + group.id);
        return entityRow("group", group.id, group.name, members.join(text("label")),
          format("characterS", members.length), portrait, active);
      });
      children.push(ui.section("group-section", text("groups"), "GroupsOutlined", [addMenu("group")],
        groups.length ? groups : [ui.text(text("noGroupsYetTapAddToCreateOrImportAGroup"))]));
    } else {
      const colors = ctx.MaterialTheme.colorScheme;
      /** Opens the graph from the row and keeps profile and settings one tap away. */
      function library(key: string, title: string, subtitle: string, leading: ComposeNode, target: MemoryTarget | null,
          controls: ComposeNode[], scope = ""): ComposeNode {
        if (target === null) return ui.actionTile(key, leading, title, subtitle, controls);
        const id = target.ownerKey + scope;
        const ready = snapshot!.memoryOwnerKeys.includes(target.ownerKey);
        const actions = ready ? [
          ui.iconButton("library-user:" + id, text("userProfile"), "AccountBoxOutlined", () => memory(target, "profile")),
          ui.iconButton("library-settings:" + id, text("memorySettings"), "Tune", () => memory(target, "settings")),
        ] : [ui.iconButton("library-create:" + id, text("create"), "Add", () => act(async () => {
          update({ snapshot: await uiRequest({ action: "createMemoryLibrary", ownerKey: target.ownerKey }) });
        }))];
        const trailing = ctx.UI.Row({ verticalAlignment: "center" }, [...actions, ...controls]);
        return ctx.UI.Box({ key, fillMaxWidth: true }, ui.actionTile(ready ? "library-open:" + id : key + "-row",
          leading, title, subtitle, [trailing], ready ? () => memory(target) : undefined));
      }
      const global = ([
        ["userDescriptionEnabled", text("provideUserProfileToModels"), text("suppliesTheUserProfileWhileChatsRunTurningThisOffDoesNotDeleteUs")],
        ["autoUpdateEnabled", text("autoOrganize"), text("allowsAutomaticCandidateQueuingAndScheduledExtractionTurningThis")],
      ] as const).map(([key, label, hint]) => ui.toggle("memory-preference:" + key, label, snapshot.memoryPreferences[key],
        value => act(async () => {
          const memoryPreferences = await uiRequest({ action: "writeGlobalMemoryPreference", key, value });
          update({ snapshot: { ...live.current.snapshot!, memoryPreferences } });
        }), hint, key === "userDescriptionEnabled" ? "AssignmentIndOutlined" : "AutoAwesome"));
      children.push(ui.section("global-memory-section", text("globalMemorySettings"), "Tune", [], global));
      const stores = snapshot.stores.map(store => library("store:" + store.id, store.name,
        format("characterSBound", snapshot.cards.filter(card => card.memoryBindingMode === "SHARED" && card.sharedMemoryId === store.id).length),
        ui.badge("HubOutlined", 28), { ownerKey: "shared:" + store.id, name: store.name }, [
          ui.iconButton("store-edit:" + store.id, text("editSharedMemoryLibrary"), "EditOutlined", () => update({ panel: { type: "store", create: false, store: { id: store.id, name: store.name } } })),
          ui.iconButton("store-delete:" + store.id, text("deleteSharedMemoryLibrary"), "DeleteOutline", () => update({ panel: { type: "delete-store", id: store.id, name: store.name } })),
        ]));
      const create = ctx.UI.Row({ key: "create-store", height: 26, paddingHorizontal: 8, spacing: 3,
        verticalAlignment: "center", background: colors.surfaceContainerHigh, backgroundShape: { cornerRadius: 13 },
        modifier: ctx.Modifier.border(0.8, colors.outlineVariant.copy({ alpha: 0.45 }), { cornerRadius: 13 }),
        ...(!state.busy ? { onClick: () => update({ panel: { type: "store", create: true, store: { id: "", name: "" } } }) } : {}) }, [
        ctx.UI.Icon({ name: "Add", size: 13, tint: colors.primary }), ctx.UI.Text({ text: text("create"), fontSize: 12 }),
      ]);
      const shared = ui.section("shared-memory-section", text("sharedMemoryLibraries"), "HubOutlined", [create], stores.length ? stores : [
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
          : ui.badge("PersonOutline", 28);
        const controls = missing ? [ui.iconButton("memory-rebind:" + card.id, text("rebindMemoryLibrary"), "EditOutlined",
          () => entity({ mode: "edit", entity: "card", id: card.id }))] : [];
        return library("memory-card:" + card.id, card.name, details.join(" · "), portrait, target, controls,
          card.memoryBindingMode === "SHARED" ? ":card:" + card.id : "");
      });
      children.push(ui.section("character-memory-section", text("characterMemoryLibraries"), "BadgeOutlined", [], cards), shared);
    }
  } else children.push(ui.text(state.busy ? (text("loading")) : (text("couldNotLoadPleaseTryAgain"))));
  const overlays: ComposeNode[] = [];
  if (state.panel) overlays.push(managementDialog(state.panel));
  if (state.memory !== null) {
    const workspace = renderMemoryWorkspace(ctx, state.memory, () => update({ memory: null }), "management-memory:" + state.navigation);
    if (state.memory.initial === "browse") return ctx.UI.Box({ key: "management-memory-page", fillMaxSize: true }, workspace);
    overlays.push(workspace);
  }
  if (managed !== null) overlays.push(renderManagedEntityScreen(ctx, managed, finishEntity));
  const measureWidth = ctx.Modifier.onSizeChanged(({ width }) => { if (width !== pageWidth) setPageWidth(width); });
  return ctx.UI.Box({ key: "management-root", fillMaxSize: true, modifier: measureWidth, onLoad: load }, [
    ctx.UI.Column({ fillMaxSize: true }, [ctx.UI.LazyColumn({ key: "management-list", weight: 1, fillMaxWidth: true,
      paddingHorizontal: pageWidth <= 600 ? 12 : 16, paddingTop: 12, paddingBottom: 20 }, children)]), ...overlays,
  ]);
}
