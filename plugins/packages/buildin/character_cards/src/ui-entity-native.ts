import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { ToolPkg as ToolPkgTypes } from "../../../../types/v201/toolpkg";
import type { Card, Group, Snapshot, ToolAccessConfig, TagEdit, TagChanges } from "./model";
import type { ThemeChoice } from "./selection-application";
import type { UiPresentation, UiScreenSession } from "./ui-contributions";
import { createUiScreenSession } from "./ui-contributions";
import { createCharacterDraft, createGroupDraft, defaultFrameTransform } from "./drafts";
import { MAX_AVATAR_BYTES, readAvatarImport, saveAvatar } from "./image-source";
import { avatarFrames, avatarSource } from "./character-avatar";
import { renderEntityPreview, sharedMemoryDescription } from "./ui-entity-preview";
import { uiRequest as request, uiState } from "./ui-controls";
import { InputError, uiFeedback } from "./ui-feedback";
import { satinControls, satinSlider } from "./ui-satin";
import { characterModelBindingMode, characterModelBindingStatus, sameCharacterModelBinding } from "./model-binding";
import { groupPortrait, renderGroupAvatar } from "./group-avatar";
import { text, format } from "./lang.js";

interface ExpandedField { key: string; label: string; value: string; apply: (value: string) => void }
interface NativePicker { title: string; key: string; value: string | null; choices: readonly { id: string; label: string; subtitle?: string }[]; apply: (id: string | null) => void; query: string }
interface EntityState {
  snapshot: Snapshot | null; card: Card | null; group: Group | null;
  editing: boolean; tab: number; previewConfigurationExpanded: boolean; loading: boolean; busy: boolean; error: string;
  fullscreen: boolean; deleting: boolean; finished: boolean;
  tags: TagEdit[]; tagChanges: TagChanges; tagDraft: TagEdit | null; tagDeleting: boolean; nextTag: number;
  expanded: ExpandedField | null; picker: NativePicker | null; tagManaging: boolean; toolDraft: ToolAccessConfig | null; toolTab: number; toolQuery: string; exporting: boolean; exportContent: string; exportName: string;
  avatar: string | null; framePaths: Record<string, string>; themes: ThemeChoice[] | null; themeError: string;
}
/** Copies complete persisted records without introducing another storage contract. */
function copy<T>(value: T): T { return JSON.parse(JSON.stringify(value)) as T; }
/** Returns the generic host JSON contract, not a browser completion acknowledgement. */
function resultJson(value: ReturnType<UiScreenSession["cancelScreen"]> | Awaited<ReturnType<UiScreenSession["completeScreen"]>>): ToolPkgTypes.JsonValue { return JSON.parse(JSON.stringify(value)) as ToolPkgTypes.JsonValue; }
export type NativeEntityInput = { mode: "preview" | "edit"; entity: "card" | "group"; id: string } | { mode: "create"; entity: "card" | "group"; id: "" };
export interface ManagedEntityRequest { requestId: string; input: NativeEntityInput }
interface EntityLifecycle {
  assertOwner(): void;
  complete(operation?: "saved" | "deleted", id?: string): Promise<ToolPkgTypes.JsonValue>;
  cancel(): ToolPkgTypes.JsonValue;
}
/** External presentations and management share this one plugin-owned renderer. */
export function renderEntityScreen(ctx: ComposeDslContext, presentation: UiPresentation): ComposeNode {
  const owner = ctx.useRef("entity-presentation-owner", JSON.stringify(presentation));
  const session = ctx.useRef<UiScreenSession | null>("entity-presentation-session", null);
  if (session.current === null) session.current = createUiScreenSession(presentation);
  const current = session.current.currentScreen(), screenSession = session.current;
  if (current.input.mode !== "preview" && current.input.mode !== "edit") throw new Error("Native entity screen requires a preview or edit presentation");
  const input = current.input;
  return renderNativeEntity(ctx, input, {
    assertOwner() {
      const [actual] = ctx.useState<UiPresentation | null>("presentation", null);
      if (owner.current !== JSON.stringify(actual)) throw new Error("Native entity presentation cannot change its owning request");
    },
    async complete(operation) {
      return resultJson(input.mode === "preview"
        ? await screenSession.completeScreen({ mode: "preview", entity: input.entity, id: input.id })
        : await screenSession.completeScreen({ mode: "edit", entity: input.entity, id: input.id, operation: operation! }));
    },
    cancel: () => resultJson(screenSession.cancelScreen()),
  });
}
/** Local management dialogs do not fabricate a host presentation request/result. */
export function renderManagedEntityScreen(ctx: ComposeDslContext, pending: ManagedEntityRequest, finish: (result: { operation: "saved" | "deleted"; id: string } | null) => void): ComposeNode {
  const assertOwner = (): void => {
    const [active] = ctx.useState<ManagedEntityRequest | null>("managed-entity", null);
    if (active?.requestId !== pending.requestId) throw new Error("Native management entity request is no longer active");
  };
  return renderNativeEntity(ctx, pending.input, {
    assertOwner,
    async complete(operation, id) { assertOwner(); finish(operation === undefined ? null : { operation, id: id ?? pending.input.id }); return null; },
    cancel() { assertOwner(); finish(null); return null; },
  }, "managed-entity:" + pending.requestId + ":");
}
/** No HTML resource, WebView, or browser-owned character dialog. */
function renderNativeEntity(ctx: ComposeDslContext, input: NativeEntityInput, lifecycle: EntityLifecycle, statePrefix = ""): ComposeNode {
  const { state, live, update } = uiState<EntityState>(ctx, statePrefix + "native-entity-state", {
    snapshot: null, card: null, group: null, editing: input.mode !== "preview", tab: 0,
    previewConfigurationExpanded: false, loading: true, busy: false, error: "", fullscreen: false, deleting: false, finished: false,
    tags: [], tagChanges: { created: [], updated: [], deleted: [] }, tagDraft: null, tagDeleting: false, nextTag: 0,
    expanded: null, picker: null, tagManaging: false, toolDraft: null, toolTab: 0, toolQuery: "", exporting: false, exportContent: "", exportName: "",
    avatar: null, framePaths: {}, themes: null, themeError: "",
  });
  const assertOwner = lifecycle.assertOwner;
  assertOwner();
  /** Serializes mutations and retains failures in the same native surface. */
  async function act(operation: () => Promise<ToolPkgTypes.JsonValue | void>, hint: "actionFailed" | "avatarFileFailed" | "avatarFrameFileFailed" = "actionFailed"): Promise<ToolPkgTypes.JsonValue> {
    assertOwner(); if (live.current.busy || live.current.finished) return null;
    update({ busy: true, error: "" });
    try { const value = await operation(); if (!live.current.finished) assertOwner(); return value ?? null; }
    catch (error) { assertOwner(); update({ error: uiFeedback(error, hint) }); }
    finally { update({ busy: false }); }
    return null;
  }
  /** Returns the live character draft during editing. */
  function card(): Card { if (live.current.card === null) throw new Error("角色卡尚未加载"); return live.current.card; }
  /** Returns the live group draft during editing. */
  function group(): Group { if (live.current.group === null) throw new Error("群组尚未加载"); return live.current.group; }
  /** Applies a character edit only while the owning form is interactive. */
  function changeCard(patch: Partial<Card>): void { assertOwner(); if (!live.current.busy) update({ card: { ...card(), ...patch } }); }
  /** Applies a group edit only while the owning form is interactive. */
  function changeGroup(patch: Partial<Group>): void { assertOwner(); if (!live.current.busy) update({ group: { ...group(), ...patch } }); }
  /** Reads independent theme names on demand without blocking cancellation. */
  async function loadThemes(): Promise<void> {
    try {
      const themes = await request({ action: "listThemeChoices" });
      if (live.current.finished) return;
      assertOwner();
      const picker = live.current.picker;
      update({ themes, themeError: "", ...(picker !== null && (picker.key === "theme" || picker.key === "entity-theme-picker") ? { picker: { ...picker, choices: themes } } : {}) });
    } catch (error) {
      if (live.current.finished) return;
      try { assertOwner(); } catch { return; }
      update({ themeError: text("themeNameIsTemporarilyUnavailable") });
    }
  }
  /** Updates the avatar after entity content is usable; failures retain its placeholder. */
  async function loadDefaultAvatar(): Promise<void> {
    try {
      const avatar = await ToolPkg.readResource("character_default_avatar", "operit-avatar.png");
      if (avatar.trim() === "" || live.current.finished) return;
      assertOwner(); update({ avatar });
    } catch { /* Image lookup must not prevent entity editing or cancellation. */ }
  }
  /** Loads the frame gallery once per card editor and keeps local paths out of the draft. */
  async function loadEditorAssets(): Promise<void> {
    if (live.current.themes === null) void loadThemes();
    if (input.entity !== "card" || Object.keys(live.current.framePaths).length) return;
    const paths = await Promise.all(avatarFrames.map(async frame => [frame.uri, await frame.open()] as const));
    assertOwner(); update({ framePaths: Object.fromEntries(paths) });
  }
  /** Resolves exactly the requested saved entity; never substitutes the active/default role. */
  async function load(): Promise<void> {
    await act(async () => {
      const [snapshot] = await Promise.all([
        request({ action: "snapshot" }), live.current.editing && loadEditorAssets(),
      ]);
      assertOwner();
      const record = input.mode === "create"
        ? input.entity === "card" ? createCharacterDraft() : createGroupDraft()
        : input.entity === "card" ? snapshot.cards.find(value => value.id === input.id) : snapshot.groups.find(value => value.id === input.id);
      if (record === undefined) throw new Error("预览实体不存在：" + input.id);
      assertOwner(); update({ snapshot, tags: copy(snapshot.tags), card: input.entity === "card" ? copy(record as Card) : null, group: input.entity === "group" ? copy(record as Group) : null, loading: false });
      if (input.entity === "group" || avatarSource(record as Card) === null) void loadDefaultAvatar();
    });
    if (live.current.loading) update({ loading: false });
  }
  /** Native close/back cancels a nested draft first, and terminates only its actual root request. */
  async function close(): Promise<ToolPkgTypes.JsonValue> {
    assertOwner(); if (live.current.busy || live.current.finished) return null;
    if (live.current.expanded !== null) { update({ expanded: null, fullscreen: false }); return null; }
    if (live.current.picker !== null) { update({ picker: null }); return null; }
    if (live.current.toolDraft !== null) { update({ toolDraft: null }); return null; }
    if (live.current.exporting) { update({ exporting: false, exportContent: "" }); return null; }
    if (live.current.tagManaging && live.current.tagDraft === null) { update({ tagManaging: false }); return null; }
    if (live.current.tagDraft !== null) { update({ tagDraft: null, tagDeleting: false }); return null; }
    if (live.current.deleting) { update({ deleting: false }); return null; }
    if (input.mode === "preview" && live.current.editing) {
      const snapshot = live.current.snapshot;
      if (snapshot === null) throw new Error("预览数据尚未加载");
      update({ editing: false, tab: 0, error: "", tags: copy(snapshot.tags), tagChanges: { created: [], updated: [], deleted: [] }, card: input.entity === "card" ? copy(snapshot.cards.find(value => value.id === input.id) ?? card()) : null,
        group: input.entity === "group" ? copy(snapshot.groups.find(value => value.id === input.id) ?? group()) : null }); return null;
    }
    update({ finished: true });
    return input.mode === "preview" ? lifecycle.complete() : lifecycle.cancel();
  }
  /** Opens the same editor from a read-only presentation. */
  async function edit(): Promise<void> {
    await act(async () => {
      await loadEditorAssets();
      assertOwner(); update({ editing: true, tab: 0 });
    });
  }
  /** Expands readonly bindings without mutating records or blocking dismissal. */
  function togglePreviewConfiguration(): void {
    assertOwner();
    const expanded = !live.current.previewConfigurationExpanded;
    update({ previewConfigurationExpanded: expanded });
    if (expanded && (live.current.card ?? live.current.group)?.themeConfigId != null && live.current.themes === null) void loadThemes();
  }
  /** Writes the complete draft through the authoritative plugin service before completing. */
  async function save(): Promise<ToolPkgTypes.JsonValue> {
    return act(async () => {
      let snapshot: Snapshot;
      if (input.entity === "card") {
        const draft = card(); if (draft.name.trim() === "") throw new InputError(format("requiredField", text("characterName")));
        let bindingChanged = input.mode === "create";
        let memoryBindingChanged = input.mode === "create";
        if (input.mode !== "create") {
          const original = live.current.snapshot!.cards.find(value => value.id === input.id);
          if (original === undefined) throw new Error("角色卡已不存在");
          bindingChanged = !sameCharacterModelBinding(original, draft);
          memoryBindingChanged = original.memoryBindingMode !== draft.memoryBindingMode || original.sharedMemoryId !== draft.sharedMemoryId;
        }
        const bindingStatus = characterModelBindingStatus(draft, live.current.snapshot!.models);
        if (bindingChanged && bindingStatus.needsRebind) throw new InputError(bindingStatus.label);
        if (memoryBindingChanged && draft.memoryBindingMode === "SHARED" && !live.current.snapshot?.stores.some(store => store.id === draft.sharedMemoryId)) throw new InputError(text("selectASharedMemoryStore"));
        snapshot = await request({ action: "saveCharacter", card: copy(draft), create: input.mode === "create", tagChanges: copy(live.current.tagChanges) });
      } else {
        const draft = group(); if (draft.name.trim() === "") throw new InputError(format("requiredField", text("groupName")));
        snapshot = await request({ action: "saveGroup", group: copy(draft), create: input.mode === "create" });
      }
      const previousSnapshot = live.current.snapshot!;
      assertOwner(); update({ snapshot, editing: false, tab: 0, tags: copy(snapshot.tags), tagChanges: { created: [], updated: [], deleted: [] },
        card: input.entity === "card" ? copy(snapshot.cards.find(value => value.id === input.id) ?? card()) : null,
        group: input.entity === "group" ? copy(snapshot.groups.find(value => value.id === input.id) ?? group()) : null });
      if (input.mode !== "preview") {
        const before = previousSnapshot;
        const saved = input.mode === "create"
          ? (input.entity === "card" ? snapshot.cards.find(value => !before.cards.some(old => old.id === value.id)) : snapshot.groups.find(value => !before.groups.some(old => old.id === value.id)))
          : input.entity === "card" ? snapshot.cards.find(value => value.id === input.id) : snapshot.groups.find(value => value.id === input.id);
        if (saved === undefined) throw new Error("保存结果缺少实体标识");
        update({ finished: true }); return lifecycle.complete("saved", saved.id);
      }
      return null;
    });
  }
  /** Stages label changes with the card transaction; cancelling never writes shared tags. */
  async function stageTag(): Promise<ToolPkgTypes.JsonValue> {
    return act(async () => {
      const draft = live.current.tagDraft; if (draft === null) throw new Error("没有标签草稿");
      const changes = copy(live.current.tagChanges);
      let tags = copy(live.current.tags), attachedTagIds = [...card().attachedTagIds];
      if (live.current.tagDeleting) {
        tags = tags.filter(tag => tag.id !== draft.id); attachedTagIds = attachedTagIds.filter(id => id !== draft.id);
        if (changes.created.some(tag => tag.draftId === draft.id)) changes.created = changes.created.filter(tag => tag.draftId !== draft.id);
        else { changes.updated = changes.updated.filter(tag => tag.id !== draft.id); changes.deleted.push(draft.id); }
      } else {
        if (draft.name.trim() === "") throw new InputError(format("requiredField", text("tagName")));
        const id = draft.id === "" ? "draft_prompt_tag_" + (live.current.nextTag + 1) : draft.id;
        const tag = { ...draft, id, name: draft.name.trim(), description: draft.description.trim() };
        const { id: _id, ...values } = tag;
        if (draft.id === "") { tags.push(tag); attachedTagIds.push(id); changes.created.push({ draftId: id, values }); }
        else {
          tags = tags.map(value => value.id === id ? tag : value);
          const created = changes.created.find(value => value.draftId === id);
          if (created !== undefined) created.values = values;
          else { changes.updated = changes.updated.filter(value => value.id !== id); changes.updated.push(tag); }
        }
      }
      update({ tags, tagChanges: changes, card: { ...card(), attachedTagIds }, tagDraft: null, tagDeleting: false, nextTag: live.current.nextTag + 1 });
    });
  }
  async function remove(): Promise<ToolPkgTypes.JsonValue> {
    return act(async () => {
      await request(input.entity === "card" ? { action: "deleteCharacter", id: input.id } : { action: "deleteGroup", id: input.id }); assertOwner();
      update({ finished: true });
      return lifecycle.complete(input.mode === "preview" ? undefined : "deleted");
    });
  }
  /** Applies photo and frame edits only to the selected portrait. */
  function portraitPatch(user: boolean, patch: Partial<Card["userAvatar"]>): Partial<Card> {
    return user ? { userAvatar: { ...card().userAvatar, ...patch } } : patch;
  }
  /** Uses the existing host picker and file service; the selected asset remains plugin-owned. */
  async function chooseAvatar(layer: "avatar" | "avatar-frame", user = false): Promise<void> {
    await act(async () => {
      const selected = await ctx.openFilePicker({ picker: "image", allowMultiple: false, mimeTypes: ["image/*"], maxContentBytes: MAX_AVATAR_BYTES }); assertOwner();
      if (selected.cancelled) return;
      if (selected.files.length !== 1) throw new Error("请选择一个头像文件");
      const contentBase64 = readAvatarImport(selected.files[0], layer); assertOwner();
      const uri = await saveAvatar(contentBase64); assertOwner();
      if (input.entity === "card") {
        const patch = layer === "avatar-frame" ? { avatarFrameUri: uri, avatarFrameTransform: { ...defaultFrameTransform } } : { avatarUri: uri };
        update({ card: { ...card(), ...portraitPatch(user, patch) } });
      }
      else update({ group: { ...group(), avatarUri: uri } });
    }, layer === "avatar-frame" ? "avatarFrameFileFailed" : "avatarFileFailed");
  }
  const colors = ctx.MaterialTheme.colorScheme;
  const enabled = !state.busy && !state.finished;
  const ui = satinControls(ctx, enabled);

  /** Renders selectable text and short secondary notes. */
  function paragraph(value: string): ComposeNode {
    return ctx.UI.Text({ text: value, fillMaxWidth: true, fontSize: 13 });
  }
  /** Keeps secondary labels visually distinct from the editable value. */
  function caption(value: string): ComposeNode {
    return ctx.UI.Text({ text: value, fillMaxWidth: true, fontSize: 11.5, color: colors.onSurfaceVariant });
  }
  /** Groups read-only content with its label. */
  function section(title: string, value: string): ComposeNode {
    return ctx.UI.Column({ fillMaxWidth: true, paddingBottom: 8, spacing: 4 }, [
      caption(title), ctx.UI.SelectionContainer({}, paragraph(value)),
    ]);
  }
  /** Shares the settings field decoration while retaining the full-screen editor for long text. */
  function field(key: string, label: string, value: string, apply: (value: string) => void, lines = 1): ComposeNode {
    const expand = ctx.UI.IconButton({ key: "entity-expand-" + key, width: 28, height: 28, enabled,
      contentPadding: { horizontal: 0, vertical: 0 },
      onClick: () => {
        assertOwner();
        update({ expanded: { key, label, value, apply }, fullscreen: true });
      },
    }, ctx.UI.Icon({ name: "Fullscreen", size: 17 }));
    return ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 9 }, ctx.UI.TextField({
      key: "entity-field-" + key, label, value, fillMaxWidth: true, readOnly: !enabled,
      singleLine: lines === 1, minLines: lines, maxLines: lines,
      decoration: ui.decoration, style: { fontSize: 13 }, onValueChange: apply,
      ...(lines > 1 ? { suffixIconWidth: 36, suffixIconHeight: 36,
        trailingIcon: ctx.UI.Box({ width: 36, height: 36, contentAlignment: "center" }, expand) } : {}),
    }));
  }
  /** Keeps tag and tool labels aligned with their native checkbox. */
  function check(key: string, label: string, checked: boolean, apply: (checked: boolean) => void): ComposeNode {
    return ctx.UI.Row({ key, fillMaxWidth: true, verticalAlignment: "center", spacing: 6 }, [
      ctx.UI.Checkbox({ checked, enabled, onCheckedChange: apply }),
      ctx.UI.Text({ text: label, weight: 1, fontSize: 12.5 }),
    ]);
  }
  /** Displays the selected configuration as a compact navigable row. */
  function configure(key: string, label: string, value: string, apply: () => void): ComposeNode {
    return ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 8 }, ui.actionTile(key, ui.badge("Tune"), label, value,
      [ctx.UI.Icon({ name: "ChevronRight", size: 17, tint: colors.onSurfaceVariant })], apply));
  }
  /** Opens a selection draft without changing the bound configuration until the user chooses. */
  function select(key: string, label: string, value: string | null, choices: NativePicker["choices"],
      apply: NativePicker["apply"], empty = text("unbound")): ComposeNode {
    const selected = choices.find(option => option.id === value);
    const valueLabel = selected?.label ?? (value === null ? empty : format("boundConfigurationNotFound", value));
    return configure(key, label, valueLabel, () => {
      assertOwner();
      update({ picker: { title: format("select", label), key, value, choices, apply, query: "" } });
    });
  }
  /** Uses compact switches with explanatory text and only shows relevant controls. */
  function binding(key: string, icon: string, title: string, subtitle: string, checked: boolean,
      apply: (checked: boolean) => void, detail?: ComposeNode, editable = true): ComposeNode {
    const toggle = ctx.UI.Switch({ key: key + "-switch", checked, enabled: enabled && editable,
      width: 36, height: 24, onCheckedChange: apply });
    const row = ui.actionTile(key, ctx.UI.Icon({ name: icon, size: 15, tint: checked ? colors.primary : colors.onSurfaceVariant }),
      title, subtitle, [toggle], editable ? () => apply(!checked) : undefined, checked);
    return ctx.UI.Column({ fillMaxWidth: true, paddingBottom: 8, spacing: 5 }, [
      row, ...(detail && (checked || !editable) ? [detail] : []),
    ]);
  }
  /** Keeps field labels inside the scrolling clip with stable item identities. */
  function body(key: string, children: ComposeNode[], padding = { paddingStart: 16, paddingTop: 6, paddingEnd: 16, paddingBottom: 6 }): ComposeNode {
    return ctx.UI.LazyColumn({ key, fillMaxWidth: true }, children.map((child, index) =>
      ctx.UI.Box({ key: key + "-item-" + String(child.props?.key ?? index), fillMaxWidth: true,
        paddingStart: padding.paddingStart, paddingEnd: padding.paddingEnd,
        paddingTop: index === 0 ? padding.paddingTop : 0,
        paddingBottom: index === children.length - 1 ? padding.paddingBottom : 0,
      }, child)));
  }
  /** Links the shared segmented control to the editor's pager. */
  function tabs(key: string, labels: string[], selected: number, apply: (tab: number) => void): ComposeNode {
    const items = labels.map((label, index) => ({ id: String(index), key: key + "-" + index, label }));
    return ui.tabs(key, items, String(selected), id => { assertOwner(); apply(Number(id)); });
  }
  /** Keeps dialog actions available while the body scrolls. */
  function standardButton(key: string, label: string,
      action: () => Promise<ToolPkgTypes.JsonValue> | Promise<void> | ToolPkgTypes.JsonValue | void, filled = false): ComposeNode {
    const props = { key, text: label, enabled, height: 36, onClick: action };
    return filled ? ctx.UI.Button(props) : ctx.UI.TextButton(props);
  }
  /** Uses the same icon plate, dividers and surface as the memory settings dialog. */
  function shell(title: string, child: ComposeNode, actions: ComposeNode[], width = 560, height = 640, plainBody = false): ComposeNode {
    const bounds = state.fullscreen ? { fillMaxSize: true } : { width: Math.min(560, width), height };
    return ctx.UI.Column({ key: "native-entity-panel", ...bounds }, [
      ctx.UI.Row({ key: "entity-header", fillMaxWidth: true, spacing: 10, verticalAlignment: "center",
        paddingStart: 18, paddingTop: 13, paddingEnd: 14, paddingBottom: 11 }, [
        ui.badge(input.entity === "card" ? "BadgeOutlined" : "GroupsOutlined", 28),
        ctx.UI.Text({ text: title, fontSize: 15, fontWeight: "700", maxLines: 2, overflow: "ellipsis", weight: 1 }),
        ctx.UI.IconButton({ key: "entity-close", tooltip: text("close"), enabled, width: 30, height: 30,
          contentPadding: { horizontal: 7, vertical: 7 }, onClick: close },
          ctx.UI.Icon({ name: "Close", size: 16, tint: colors.onSurfaceVariant })),
      ]),
      ui.divider(),
      ...(state.busy ? [ctx.UI.LinearProgressIndicator({ fillMaxWidth: true })] : []),
      ...(state.error ? [ctx.UI.Text({ key: "entity-error", text: state.error, color: colors.error, fontSize: 12,
        fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 6 })] : []),
      ctx.UI.Box({ key: "entity-content", weight: 1, fillMaxWidth: true,
        ...(plainBody ? {} : { paddingHorizontal: 16, paddingVertical: 12 }) }, child),
      ui.divider(),
      ctx.UI.FlowRow({ key: "entity-footer", fillMaxWidth: true, paddingStart: 16, paddingTop: 10, paddingEnd: 16,
        paddingBottom: 12, horizontalArrangement: "end", spacing: 8, runSpacing: 8 }, actions),
    ]);
  }
  /** Keeps each layer independently selectable and removable beside the live preview. */
  function imageControl(layer: "avatar" | "avatar-frame", label: string, clear?: () => void): ComposeNode {
    const frame = layer === "avatar-frame";
    const tooltip = frame ? "clearAvatarFrame" : input.entity === "group" ? "useTheMemberCollage" : "clear";
    return ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center" }, [
      ctx.UI.Text({ text: label, weight: 1, fontSize: 12, maxLines: 2, overflow: "ellipsis" }),
      standardButton("entity-choose-" + layer, text(frame ? "avatarFrameUpload" : "choose"), () => chooseAvatar(layer)),
      ...(clear ? [ctx.UI.IconButton({ key: "entity-clear-" + layer, enabled, width: 30, height: 30,
        tooltip: text(tooltip), onClick: clear, contentPadding: { horizontal: 6, vertical: 6 } },
        ctx.UI.Icon({ name: "Close", size: 16, tint: colors.onSurfaceVariant }))] : []),
    ]);
  }
  /** Stages one built-in frame without writing a file or changing the portrait. */
  function frameGallery(current: string | null, user = false): ComposeNode {
    const prefix = user ? "entity-user-frame-" : "entity-frame-";
    return ctx.UI.Row({ key: prefix + "gallery", fillMaxWidth: true, spacing: 4 }, avatarFrames.map(({ id, label, uri }) => {
      const selected = current === uri;
      return ctx.UI.Column({ key: prefix + id, weight: 1, horizontalAlignment: "center", paddingVertical: 4, spacing: 2,
        ...(selected ? ui.rowStyle(true) : {}),
        ...(enabled ? { onClick: () => changeCard(portraitPatch(user, { avatarFrameUri: uri, avatarFrameTransform: { ...defaultFrameTransform } })) } : {}),
      }, [
        ctx.UI.Image({ path: state.framePaths[uri], width: 38, height: 38, contentScale: "fit" }),
        ctx.UI.Text({ text: text(label), fontSize: 10.5, maxLines: 1, overflow: "ellipsis",
          fontWeight: selected ? "600" : "500", color: selected ? colors.primary : colors.onSurfaceVariant }),
      ]);
    }));
  }
  /** Adjusts only the custom artwork, in percentages of the fixed canvas. */
  function frameControls(draft: Card["userAvatar"], user = false): ComposeNode[] {
    const { avatarFrameUri, avatarFrameTransform } = draft;
    if (!avatarFrameUri || avatarFrames.some(frame => frame.uri === avatarFrameUri)) return [];
    /** Reads the live transform so consecutive slider events preserve the other axes. */
    function slider(field: keyof Card["avatarFrameTransform"], label: string, min: number, max: number): ComposeNode {
      return satinSlider(ctx, (user ? "entity-user-frame-" : "entity-frame-") + field, label, "Tune", String(avatarFrameTransform[field]),
        value => {
          const current = user ? card().userAvatar : card();
          changeCard(portraitPatch(user, { avatarFrameTransform: { ...current.avatarFrameTransform, [field]: Number(value) } }));
        },
        { min, max, enabled });
    }
    return [slider("scale", text("frameScale"), 50, 200), slider("offsetX", text("frameOffsetX"), -50, 50),
      slider("offsetY", text("frameOffsetY"), -50, 50)];
  }
  /** Shares one compact image panel between cards and groups. */
  function avatarRow(image: ComposeNode, custom: boolean, clear: () => void): ComposeNode {
    const layers = state.card;
    const label = custom ? "customAvatar" : state.card ? "characterAvatar" : "autoComposedFromMembersInOrderUpTo9";
    const controls = [imageControl("avatar", text(label), custom ? clear : undefined)];
    if (layers) controls.push(ui.divider(), imageControl("avatar-frame", text("avatarFrame"),
      layers.avatarFrameUri ? () => changeCard({ avatarFrameUri: null, avatarFrameTransform: { ...defaultFrameTransform } }) : undefined));
    return ctx.UI.Box({ paddingBottom: 9, fillMaxWidth: true },
      ctx.UI.Column({ fillMaxWidth: true, paddingHorizontal: 10, paddingVertical: 7, spacing: 5, ...ui.rowStyle(false) }, [
        ctx.UI.Row({ key: "entity-avatar-row", fillMaxWidth: true, spacing: 10, verticalAlignment: "center" }, [
          image, ctx.UI.Column({ weight: 1, spacing: 3 }, controls),
        ]),
        ...(layers ? [...frameControls(layers), ui.divider(), frameGallery(layers.avatarFrameUri)] : []),
      ]));
  }

  /** Renders saved member images and the original portrait of the current draft. */
  function portrait({ name, avatarUri }: Pick<Card, "name" | "avatarUri">, size: number, key?: string): ComposeNode {
    return ctx.UI.Image({ key, width: size, height: size, contentDescription: name, contentScale: "crop",
      ...(avatarUri === null ? { path: state.avatar ?? undefined } : { uri: avatarUri }),
      modifier: ctx.Modifier.clip({ type: "circle" }) });
  }

  /** Renders the selected source and frame without committing either layer. */
  function portraitPreview(draft: Card, user: boolean, source: string | null): ComposeNode {
    const layers = user ? draft.userAvatar : draft;
    const image = { name: user ? draft.userName : draft.name, avatarUri: source };
    const key = user ? "entity-user-preview" : "entity-edit-avatar", size = user ? 84 : 60;
    if (user && !source) {
      return ctx.UI.Box({ key, width: size, height: size, contentAlignment: "center",
        background: colors.primary.copy({ alpha: 0.09 }), backgroundShape: { cornerRadius: size / 2 } },
        ctx.UI.Icon({ name: "PersonOutline", size: 42, tint: colors.primary }));
    }
    const preset = avatarFrames.find(frame => frame.uri === layers.avatarFrameUri);
    const frame = preset ? state.framePaths[preset.uri] : layers.avatarFrameUri;
    const { scale, offsetX, offsetY } = layers.avatarFrameTransform;
    return frame
      ? ctx.UI.Box({ key, width: size, height: size, contentAlignment: "center", modifier: ctx.Modifier.clipToBounds() }, [
          portrait(image, size * 4 / 5),
          ctx.UI.Image({ uri: frame, width: size, height: size, contentScale: "fit",
            modifier: ctx.Modifier.offset(size * offsetX / 100, size * offsetY / 100).scale(scale / 100) }),
        ])
      : portrait(image, size, key);
  }

  /** Edits only the character portrait on the first page. */
  function avatarEditor(draft: Card): ComposeNode {
    const saved = state.snapshot!.cards.find(item => item.id === draft.id);
    const source = avatarSource(saved, draft.avatarUri);
    return avatarRow(portraitPreview(draft, false, source), source !== null, () => {
      changeCard({ avatarUri: null });
      if (live.current.avatar === null) void loadDefaultAvatar();
    });
  }

  /** Keeps personal display overrides separate from the character's identity and prompts. */
  function userAppearance(draft: Card): ComposeNode[] {
    const layers = draft.userAvatar;
    const saved = state.snapshot!.cards.find(item => item.id === draft.id);
    const source = avatarSource(saved?.userAvatar, layers.avatarUri);
    const custom = source !== null;
    const scope = draft.name.trim() ? format("chatLookScope", draft.name.trim()) : text("newCardLookScope");
    return [
      ctx.UI.Column({ key: "entity-user-profile", fillMaxWidth: true, spacing: 9, paddingBottom: 14 }, [
        ctx.UI.Text({ text: scope, fontSize: 12.5, color: colors.onSurfaceVariant, fillMaxWidth: true }),
        ctx.UI.Column({ fillMaxWidth: true, horizontalAlignment: "center", paddingTop: 8, paddingBottom: 4 }, [
          portraitPreview(draft, true, source),
          ctx.UI.FlowRow({ fillMaxWidth: true, horizontalArrangement: "center", spacing: 6 }, [
            standardButton("entity-user-choose-avatar", text(custom ? "changeMyAvatar" : "chooseMyAvatar"), () => chooseAvatar("avatar", true)),
            ...(custom ? [standardButton("entity-user-clear-avatar", text("defaultMyAvatar"), () =>
              changeCard({ userAvatar: { avatarUri: null, avatarSourceUri: null, avatarFrameUri: null, avatarFrameTransform: { ...defaultFrameTransform } } }))] : []),
          ]),
        ]),
        ui.field("entity-field-userName", text("myChatName"), draft.userName, userName => changeCard({ userName })),
        caption(text("myChatNameHint")),
      ]),
      ui.section("entity-user-frames", text("avatarFrame"), "AccountBoxOutlined", custom ? [
        ...(layers.avatarFrameUri ? [standardButton("entity-user-clear-avatar-frame", text("removeMyFrame"), () =>
          changeCard(portraitPatch(true, { avatarFrameUri: null, avatarFrameTransform: { ...defaultFrameTransform } })))] : []),
        standardButton("entity-user-choose-avatar-frame", text("uploadMyFrame"), () => chooseAvatar("avatar-frame", true)),
      ] : [], custom ? [frameGallery(layers.avatarFrameUri, true), ...frameControls(layers, true)] : [caption(text("choosePhotoFirst"))]),
    ];
  }

  /** Updates only the tag selection in the live card draft. */
  function changeTag(id: string, selected: boolean): void {
    const ids = new Set(card().attachedTagIds);
    if (selected) ids.add(id); else ids.delete(id);
    changeCard({ attachedTagIds: [...ids] });
  }

  /** Groups identity, prompt and tags in the first editor page. */
  function cardBasics(draft: Card): ComposeNode[] {
    const tags = state.tags.map(tag => {
      const selected = draft.attachedTagIds.includes(tag.id);
      return ctx.UI.FilterChip({ key: "entity-tag-" + tag.id, selected, enabled,
        label: ctx.UI.Text({ text: tag.name, fontSize: 12, maxLines: 1, overflow: "ellipsis",
          modifier: ctx.Modifier.widthIn({ maxWidth: 160 }) }),
        onClick: () => changeTag(tag.id, !selected),
      });
    });
    return [
      field("name", text("characterName"), draft.name, name => changeCard({ name })),
      field("description", text("description"), draft.description, description => changeCard({ description })),
      avatarEditor(draft),
      field("characterSetting", text("characterSetting"), draft.characterSetting, characterSetting => changeCard({ characterSetting }), 4),
      field("openingStatement", text("openingStatement"), draft.openingStatement, openingStatement => changeCard({ openingStatement }), 2),
      ui.section("entity-tags", text("tags"), "LabelOutlined", [
        standardButton("entity-tags-manage", text("manageTags"), () => { assertOwner(); update({ tagManaging: true }); }),
      ], [tags.length ? ctx.UI.FlowRow({ spacing: 6, runSpacing: 4 }, tags) : caption(text("noPromptTagsYet"))]),
    ];
  }

  /** Lists the long-form fields in their existing order with full-screen editing available. */
  function cardContent(draft: Card): ComposeNode[] {
    const fields = [
      ["otherContentChat", "additionalChatContent"], ["otherContentVoice", "additionalVoiceContent"],
      ["advancedCustomPrompt", "customAdvancedPrompt"], ["marks", "notes"],
    ] as const;
    return fields.map(([key, label]) => field(key, text(label), draft[key], value => changeCard({ [key]: value }), 3));
  }

  /** Selects a concrete theme or voice when turning on the corresponding override. */
  function overridePicker(key: "theme" | "tts", checked: boolean, choices: NativePicker["choices"], apply: NativePicker["apply"]): void {
    assertOwner();
    if (!checked) { apply(null); return; }
    const title = text(key === "theme" ? "selectThemeConfiguration" : "selectTtsConfiguration");
    update({ picker: { title, key, value: null, choices, apply, query: "" } });
  }

  /** Presents binding switches, their picker actions and any required corrective choices. */
  function cardBindings(draft: Card, snapshot: Snapshot): ComposeNode[] {
    const rows: ComposeNode[] = [];
    const modelStatus = characterModelBindingStatus(draft, snapshot.models);
    const fixed = characterModelBindingMode(draft.chatModelBindingMode) === "FIXED_MODEL";
    const modelOptions = snapshot.models.map(model => ({
      id: JSON.stringify([model.providerId, model.modelId]), label: model.modelId, subtitle: model.providerName,
    }));
    const selected = draft.chatProviderId && draft.chatModelId ? JSON.stringify([draft.chatProviderId, draft.chatModelId]) : null;
    /** Clears both parts of the fixed binding together when returning to global settings. */
    function useGlobalModel(): void {
      changeCard({ chatModelBindingMode: "FOLLOW_GLOBAL", chatProviderId: null, chatModelId: null });
    }
    /** Resolves the exact model identity offered by the current catalog. */
    function chooseModel(id: string | null): void {
      if (id === null) return useGlobalModel();
      const model = snapshot.models[modelOptions.findIndex(item => item.id === id)];
      if (!model) throw new InputError(text("selectAChatModel"));
      changeCard({ chatModelBindingMode: "FIXED_MODEL", chatProviderId: model.providerId, chatModelId: model.modelId });
    }
    if (modelStatus.needsRebind) rows.push(
      ctx.UI.Text({ key: "entity-model-binding-error", text: modelStatus.label, color: colors.error, fontSize: 12 }),
      standardButton("entity-model-follow-global", text("followGlobalModel"), useGlobalModel),
    );
    rows.push(binding("entity-model", "SmartToy", text("chatModel"), fixed ? text("useAFixedModelConfiguration") : modelStatus.label,
      fixed, checked => checked ? changeCard({ chatModelBindingMode: "FIXED_MODEL" }) : useGlobalModel(),
      select("entity-model-picker", text("chatModelConfiguration"), selected, modelOptions, chooseModel, text("selectAChatModel"))));

    const themes = state.themes ?? [];
    const voices = snapshot.ttsConfigs.map(config => ({ id: config.id, label: config.name,
      subtitle: config.providerType + " · " + config.voice }));
    /** Applies a selected theme to this card. */
    const theme = (themeConfigId: string | null) => changeCard({ themeConfigId });
    /** Applies a selected voice to this card. */
    const voice = (ttsConfigId: string | null) => changeCard({ ttsConfigId });
    rows.push(
      binding("entity-theme", "PaletteOutlined", text("themeConfiguration"),
        text(draft.themeConfigId ? "useTheCardSThemeConfiguration" : "keepTheCurrentStandaloneTheme"),
        draft.themeConfigId !== null, checked => overridePicker("theme", checked, themes, theme),
        select("entity-theme-picker", text("themeConfiguration"), draft.themeConfigId, themes, theme)),
      binding("entity-tts", "VolumeUp", text("ttsConfiguration"),
        text(draft.ttsConfigId ? "useTheCardSTtsConfiguration" : "followGlobalTtsConfiguration"),
        draft.ttsConfigId !== null, checked => overridePicker("tts", checked, voices, voice),
        select("entity-tts-picker", text("ttsConfiguration"), draft.ttsConfigId, voices, voice, text("selectATtsConfiguration"))),
    );
    const shared = draft.memoryBindingMode === "SHARED";
    const stores = snapshot.stores.map(store => ({ id: store.id, label: store.name }));
    const storePicker = stores.length ? select("entity-store-picker", text("sharedMemoryStore"), draft.sharedMemoryId, stores,
      sharedMemoryId => changeCard({ sharedMemoryId }), text("selectASharedMemoryStore")) : caption(text("noSharedMemoryStoreYet"));
    rows.push(
      binding("entity-memory", "HubOutlined", text("memoryBinding"), text(shared ? "useSharedMemory" : "useCharacterMemory"), shared,
        checked => changeCard({ memoryBindingMode: checked ? "SHARED" : "CHARACTER", sharedMemoryId: checked ? card().sharedMemoryId : null }),
        storePicker, stores.length > 0 || shared),
      binding("entity-memory-recall", "AutoAwesome", text("memoryAutoRecall"),
        text(draft.memoryRecallEnabled ? "memoryAutoRecallOn" : "memoryAutoRecallOff"), draft.memoryRecallEnabled,
        memoryRecallEnabled => changeCard({ memoryRecallEnabled })),
    );
    const policy = draft.toolAccessConfig;
    const count = policy.allowedBuiltinTools.length + policy.allowedPackages.length + policy.allowedSkills.length + policy.allowedMcpServers.length;
    const tools = configure("entity-tool-configure", text("configureAllowedTools"), format("configuredToolSources", count), () => {
      assertOwner();
      update({ toolDraft: copy(card().toolAccessConfig), toolTab: 0, toolQuery: "" });
    });
    rows.push(binding("entity-tool", "Tune", text("toolAccess"),
      text(policy.enabled ? "chooseWhichToolsAreAllowed" : "followGlobalToolConfiguration"), policy.enabled,
      enabled => changeCard({ toolAccessConfig: { ...card().toolAccessConfig, enabled } }), tools));
    if (draft.sharedMemoryMounts.length) rows.push(section(text("sharedMemoryMounts"), sharedMemoryDescription(draft, snapshot)));
    if (state.themeError) rows.push(caption(state.themeError), standardButton("entity-theme-retry", text("reloadThemes"), () => act(loadThemes)));
    return rows;
  }

  /** Retains member order and recomputes the live group portrait after each selection. */
  function groupFields(draft: Group, snapshot: Snapshot): ComposeNode[] {
    const image = renderGroupAvatar(ctx, groupPortrait(draft, snapshot.cards), state.avatar, 36, "entity-edit-avatar");
    const fields = [
      field("name", text("groupName"), draft.name, name => changeGroup({ name })),
      field("description", text("description"), draft.description, description => changeGroup({ description })),
      avatarRow(image, draft.avatarUri != null, () => changeGroup({ avatarUri: null })),
      select("entity-theme-picker", text("themeConfiguration"), draft.themeConfigId, state.themes ?? [], themeConfigId => changeGroup({ themeConfigId })),
      ctx.UI.Text({ text: text("charactersInGroup"), fontSize: 13.5, fontWeight: "700", paddingTop: 4, paddingBottom: 8 }),
    ];
    for (const option of snapshot.cards) {
      const selected = draft.members.some(member => member.characterCardId === option.id);
      /** Updates the current draft instead of holding a previous member list. */
      const toggle = () => {
        const current = group().members;
        const members = selected ? current.filter(member => member.characterCardId !== option.id)
          : [...current, { characterCardId: option.id, orderIndex: current.length }];
        changeGroup({ members: members.map((member, orderIndex) => ({ ...member, orderIndex })) });
      };
      const mark = ctx.UI.Icon({ name: selected ? "CheckCircle" : "CircleOutlined", size: 18,
        tint: selected ? colors.primary : colors.onSurfaceVariant });
      fields.push(ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 6 }, ui.actionTile("entity-member-" + option.id,
        portrait(option, 28), option.name, option.description, [mark], toggle, selected)));
    }
    return fields;
  }

  let panel: ComposeNode;
  const cancel = standardButton("entity-cancel", text("cancel"), close);
  if (state.expanded !== null) {
    const expanded = state.expanded;
    panel = shell(expanded.label, ctx.UI.TextField({ key: "entity-expanded-input", label: expanded.label, decoration: ui.decoration, style: { fontSize: 13 }, value: expanded.value, fillMaxSize: true, minLines: 16, maxLines: 40, readOnly: !enabled, onValueChange: value => { assertOwner(); if (live.current.expanded !== null) update({ expanded: { ...live.current.expanded, value } }); } }), [cancel,
      standardButton("entity-primary", text("save"), () => { assertOwner(); const draft = live.current.expanded; if (draft !== null) { draft.apply(draft.value); update({ expanded: null, fullscreen: false }); } }, true),
    ], 560, 620);
  } else if (state.picker !== null) {
    const picker: NativePicker = state.picker;
    const themePending = (picker.key === "theme" || picker.key === "entity-theme-picker") && state.themes === null;
    /** Applies the picker selection to the current draft. */
    const choose = (id: string | null): void => { assertOwner(); picker.apply(id); update({ picker: null }); };
    const choices = picker.choices.filter(option => (option.label + " " + (option.subtitle ?? "")).toLowerCase().includes(picker.query.trim().toLowerCase()));
    /** Uses the same selection treatment for reset and catalog entries. */
    function optionRow(id: string | null, label: string, subtitle?: string): ComposeNode {
      const selected = picker.value === id;
      const mark = ctx.UI.Icon({ name: selected ? "CheckCircle" : "CircleOutlined", size: 17,
        tint: selected ? colors.primary : colors.onSurfaceVariant });
      return ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 6 }, ui.actionTile(
        "entity-picker-" + (id ?? "clear"), mark, label, subtitle, [], () => choose(id), selected));
    }
    panel = shell(picker.title, ctx.UI.Column({ fillMaxSize: true }, [
      field("picker-query", text("search"), picker.query, query => { assertOwner(); if (live.current.picker !== null) update({ picker: { ...live.current.picker, query } }); }),
      ...(themePending ? [state.themeError === "" ? caption(text("loadingThemeConfigurations")) : ctx.UI.Column({ fillMaxWidth: true }, [ctx.UI.Text({ text: state.themeError, color: colors.error }), standardButton("entity-picker-retry", text("reloadThemes"), loadThemes)])] : []),
      ctx.UI.LazyColumn({ key: "entity-picker-list", weight: 1, fillMaxWidth: true }, [
        optionRow(null, text("followGlobalUnbound")),
        ...choices.map(option => optionRow(option.id, option.label, option.subtitle)),
      ]),
    ]), [cancel], 480, 480);
  } else if (state.toolDraft !== null && state.snapshot !== null) {
    const draft = state.toolDraft, catalog = state.snapshot.toolCatalog;
    const names = [text("builtInTools"), text("plugins"), text("skills"), text("mcp")], keys = ["allowedBuiltinTools", "allowedPackages", "allowedSkills", "allowedMcpServers"] as const;
    const key = keys[state.toolTab], available = [catalog.builtinTools, catalog.packages, catalog.skills, catalog.mcpServers][state.toolTab];
    // Keep stored sources removable after a tool is renamed, uninstalled or disconnected.
    const options = [...available, ...[...new Set(draft[key])].filter(name => !available.some(option => option.name === name))
      .map(name => ({ name, displayName: format("sourceUnavailable", name), description: "" }))];
    const visible = options.filter(option => (option.name + " " + option.displayName + " " + option.description).toLowerCase().includes(state.toolQuery.toLowerCase()));
    const allSelected = visible.length > 0 && visible.every(option => draft[key].includes(option.name));
    /** Toggles the current search results without changing selections in other tabs. */
    const toggleAll = (): void => {
      assertOwner(); const policy = live.current.toolDraft; if (policy === null) return;
      const selected = new Set(policy[key]);
      for (const option of visible) { if (allSelected) selected.delete(option.name); else selected.add(option.name); }
      update({ toolDraft: { ...policy, [key]: [...selected] } });
    };
    const children = visible.map(option => check("entity-tool-" + key + "-" + option.name, option.displayName, draft[key].includes(option.name), checked => {
      assertOwner(); const policy = live.current.toolDraft; if (policy !== null) update({ toolDraft: { ...policy, [key]: checked ? [...policy[key], option.name] : policy[key].filter(name => name !== option.name) } });
    }));
    panel = shell(text("configureAllowedTools"), ctx.UI.Column({ fillMaxSize: true }, [tabs("entity-tool-tabs", names, state.toolTab, toolTab => update({ toolTab })),
      ctx.UI.Row({ fillMaxWidth: true, paddingHorizontal: 18, paddingTop: 10, spacing: 8, verticalAlignment: "center" }, [
        ctx.UI.Box({ weight: 1 }, field("tool-query", text("search"), state.toolQuery, toolQuery => update({ toolQuery }))),
        ctx.UI.TextButton({ key: "entity-tool-select-all", text: allSelected ? (text("deselectAll")) : (text("selectAll")), enabled: enabled && visible.length > 0, onClick: toggleAll }),
      ]),
      ctx.UI.Box({ weight: 1, fillMaxWidth: true }, body("entity-tool-list", children)),
    ]), [cancel, standardButton("entity-primary", text("ok"), () => { assertOwner(); if (live.current.toolDraft !== null) changeCard({ toolAccessConfig: copy(live.current.toolDraft) }); update({ toolDraft: null }); }, true)], 760, 620, true);
  } else if (state.exporting) {
    /** Serializes saved entity data and suggests a portable export file name. */
    const exportFile = async (format: "operit" | "tavern"): Promise<void> => { await act(async () => {
      const content = input.entity === "card" ? await request({ action: "exportCharacter", id: input.id, format }) : await request({ action: "exportGroup", id: input.id });
      assertOwner();
      const name = input.entity === "card" ? card().name : group().name;
      update({ exportContent: content, exportName: name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_") + "-" + format + ".json" });
    }); };
    /** Opens the host save selector and retains the export preview on cancellation or error. */
    const writeExport = async (): Promise<void> => { await act(async () => {
      const result = await ctx.saveFile({ suggestedName: live.current.exportName, content: live.current.exportContent, mimeType: "application/json", extensions: ["json"] });
      assertOwner();
      if (result.cancelled) return;
      update({ exporting: false, exportContent: "", exportName: "" });
    }); };
    panel = shell(text("export"), state.exportContent === "" ? ctx.UI.Column({ fillMaxWidth: true, spacing: 8 }, [standardButton("entity-export-json", text("exportJson"), () => exportFile("operit")), ...(input.entity === "card" ? [standardButton("entity-export-tavern", text("exportTavernJson"), () => exportFile("tavern"))] : [])]) : body("entity-export-body", [caption(text("clickSaveFileToChooseWhereToStoreIt")), section("JSON", state.exportContent)]), [cancel, ...(state.exportContent === "" ? [] : [standardButton("entity-export-save", text("saveFile"), writeExport, true)])], state.exportContent === "" ? 420 : 760, state.exportContent === "" ? 240 : 620);
  } else if (state.tagDraft !== null) {
    const draft = state.tagDraft;
    const children = state.tagDeleting ? [paragraph(format("deleteTag", draft.name))] : ([ ["name", text("tagName"), 1], ["description", text("description"), 1], ["promptContent", text("promptContent"), 6] ] as const).map(([key, label, lines]) => field("tag-" + key, label, draft[key], value => { assertOwner(); if (live.current.tagDraft !== null) update({ tagDraft: { ...live.current.tagDraft, [key]: value } }); }, lines));
    // The first outline field's floating label paints above its border; keep it inside the lazy viewport.
    panel = shell(state.tagDeleting ? (text("deleteTag2")) : draft.id === "" ? (text("createTag")) : (text("editTag")), body("entity-tag-body", children, { paddingStart: 0, paddingTop: state.tagDeleting ? 0 : 16, paddingEnd: 0, paddingBottom: 0 }), [
      ...(draft.id === "" || state.tagDeleting ? [] : [standardButton("entity-tag-delete", text("delete"), () => { assertOwner(); update({ tagDeleting: true }); })]), cancel, standardButton("entity-primary", state.tagDeleting ? (text("delete")) : (text("save")), stageTag, true),
    ], 620, state.tagDeleting ? 240 : 520);
  } else if (state.tagManaging) {
    panel = shell(text("manageTags"), body("entity-tag-manager", state.tags.map(tag => ctx.UI.Row({ key: "entity-tag-row-" + tag.id, fillMaxWidth: true, verticalAlignment: "center" }, [
      ctx.UI.Box({ weight: 1 }, check("entity-tag-" + tag.id, tag.name, state.card?.attachedTagIds.includes(tag.id) ?? false, checked => changeTag(tag.id, checked))),
      standardButton("entity-tag-edit-" + tag.id, text("edit"), () => { assertOwner(); update({ tagDraft: copy(tag) }); }),
      standardButton("entity-tag-remove-" + tag.id, text("delete"), () => { assertOwner(); update({ tagDraft: copy(tag), tagDeleting: true }); }),
    ])), { paddingStart: 0, paddingTop: 0, paddingEnd: 0, paddingBottom: 0 }), [standardButton("entity-tag-create", text("createTag"), () => { assertOwner(); update({ tagDraft: { id: "", name: "", description: "", promptContent: "", tagType: "CUSTOM" } }); }), standardButton("entity-cancel", text("done"), close)], 480, Math.min(540, 200 + 48 * state.tags.length));
  } else if (state.deleting) {
    const name = state.card?.name ?? state.group?.name;
    panel = shell(text("confirmDeletion"), paragraph(format("deleteChatsBoundToItWillBeUnboundThisCannotBeUndone", name ?? "")), [standardButton("entity-cancel", text("cancel"), close), standardButton("entity-primary", text("delete"), remove, true)], 560, 240);
  } else {
    const isCard = input.entity === "card";
    let page: ComposeNode;
    if (state.loading) {
      page = ctx.UI.Box({ fillMaxSize: true, contentAlignment: "center" }, ctx.UI.LoadingIndicator({ size: 32 }));
    } else if (!state.snapshot) {
      page = standardButton("entity-retry", text("reload"), load);
    } else if (!state.editing) {
      const preview = renderEntityPreview(ctx, {
        card: state.card, group: state.group, snapshot: state.snapshot, tags: state.tags, avatar: state.avatar,
        themes: state.themes, themeError: state.themeError, configurationExpanded: state.previewConfigurationExpanded,
        onToggleConfiguration: togglePreviewConfiguration,
      });
      page = body("entity-preview-body", preview, { paddingStart: 16, paddingTop: 14, paddingEnd: 16, paddingBottom: 12 });
    } else if (state.card) {
      const draft = state.card;
      const pages = [cardBasics(draft), cardContent(draft), cardBindings(draft, state.snapshot), userAppearance(draft)];
      page = ctx.UI.Column({ fillMaxSize: true }, [
        tabs("entity-tab", [text("basics"), text("content"), text("bindings"), text("myProfile")], state.tab, tab => update({ tab })),
        ctx.UI.HorizontalPager({ key: "entity-pager", weight: 1, fillMaxWidth: true, currentPage: state.tab,
          onPageChanged: tab => { assertOwner(); if (tab >= 0 && tab < pages.length) update({ tab }); },
        }, pages.map((children, index) => body("entity-body-" + index, children))),
      ]);
    } else {
      page = body("entity-body", groupFields(group(), state.snapshot));
    }
    const title = !state.editing ? text(isCard ? "characterCard" : "characterGroup")
      : input.mode === "create" ? text(isCard ? "createCharacterCard" : "createGroup")
      : text(isCard ? "editCharacterCard" : "editGroup");
    panel = shell(title, page, [
      ...(state.editing && input.mode !== "create" && !(isCard && state.tab === 3) ? [
        standardButton("entity-delete", text("delete"), () => { assertOwner(); update({ deleting: true }); }),
        standardButton("entity-export", text("export"), () => { assertOwner(); update({ exporting: true }); }),
      ] : []),
      standardButton("entity-cancel", state.editing ? (text("cancel")) : (text("close")), close),
      ...(state.snapshot === null || state.finished ? [] : [standardButton("entity-primary", state.editing ? (text("save")) : (text("edit")), state.editing ? save : edit, true)]),
    ], 560, state.editing ? 650 : 600, true);
  }
  return ctx.UI.Dialog({ key: "character-presentation", onLoad: load, closeOnDismissRequest: false, onDismissRequest: close,
    containerColor: ui.surface, shape: { cornerRadius: state.fullscreen ? 0 : 20 },
    properties: { fullscreen: state.fullscreen, usePlatformDefaultWidth: false, dismissOnClickOutside: false },
  }, panel);
}
