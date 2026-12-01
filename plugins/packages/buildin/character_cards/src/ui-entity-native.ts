import type { ComposeDslContext, ComposeNode } from "../../../../types/compose-dsl";
import type { ToolPkg as ToolPkgTypes } from "../../../../types/toolpkg";
import type { Card, Group, Snapshot, Request, RequestOutput, ToolAccessConfig, TagEdit, TagChanges } from "./model";
import type { ThemeChoice } from "./selection-application";
import type { UiPresentation, UiScreenSession } from "./ui-contributions";
import { createUiScreenSession } from "./ui-contributions";
import { createCharacterDraft, createGroupDraft } from "./drafts";
import { MAX_AVATAR_BYTES, readAvatarImport } from "./image-source";
import { renderEntityPreview } from "./ui-entity-preview";
import { characterModelBindingMode, characterModelBindingStatus, sameCharacterModelBinding } from "./model-binding";
import { groupPortrait, renderGroupAvatar } from "./group-avatar";

interface ExpandedField { key: string; label: string; value: string; apply: (value: string) => void }
interface NativePicker { title: string; key: string; value: string | null; choices: readonly { id: string; label: string; subtitle?: string }[]; apply: (id: string | null) => void; query: string }
interface EntityState {
  snapshot: Snapshot | null; card: Card | null; group: Group | null;
  editing: boolean; tab: number; previewConfigurationExpanded: boolean; loading: boolean; busy: boolean; error: string;
  fullscreen: boolean; deleting: boolean; finished: boolean;
  tags: TagEdit[]; tagChanges: TagChanges; tagDraft: TagEdit | null; tagDeleting: boolean; nextTag: number;
  expanded: ExpandedField | null; picker: NativePicker | null; tagManaging: boolean; toolDraft: ToolAccessConfig | null; toolTab: number; toolQuery: string; exporting: boolean; exportContent: string; exportName: string;
  avatar: string | null; themes: ThemeChoice[] | null; themeError: string;
}
/** Copies complete persisted records without introducing another storage contract. */
function copy<T>(value: T): T { return JSON.parse(JSON.stringify(value)) as T; }
/** Returns the generic host JSON contract, not a browser completion acknowledgement. */
function resultJson(value: ReturnType<UiScreenSession["cancelScreen"]> | Awaited<ReturnType<UiScreenSession["completeScreen"]>>): ToolPkgTypes.JsonValue { return JSON.parse(JSON.stringify(value)) as ToolPkgTypes.JsonValue; }
/** Dispatches the same finite request handler used by the management editor. */
function request<R extends Request>(input: R): Promise<RequestOutput<R>> { return ToolPkg.ipc.call<R, RequestOutput<R>>("character-memory.request", input, { targetRuntime: "main" }); }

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
  const [locale] = ctx.useState("locale", getLang());
  const en = locale.startsWith("en");
  const [state, setState] = ctx.useState<EntityState>(statePrefix + "native-entity-state", {
    snapshot: null, card: null, group: null, editing: input.mode !== "preview", tab: 0,
    previewConfigurationExpanded: false, loading: true, busy: false, error: "", fullscreen: false, deleting: false, finished: false,
    tags: [], tagChanges: { created: [], updated: [], deleted: [] }, tagDraft: null, tagDeleting: false, nextTag: 0,
    expanded: null, picker: null, tagManaging: false, toolDraft: null, toolTab: 0, toolQuery: "", exporting: false, exportContent: "", exportName: "",
    avatar: null, themes: null, themeError: "",
  });
  const live = ctx.useRef(statePrefix + "native-entity-live", state); live.current = state;
  const assertOwner = lifecycle.assertOwner;
  assertOwner();
  function update(patch: Partial<EntityState>): void { live.current = { ...live.current, ...patch }; setState(live.current); }
  /** Serializes mutations and retains failures in the same native surface. */
  async function act(operation: () => Promise<ToolPkgTypes.JsonValue | void>): Promise<ToolPkgTypes.JsonValue> {
    assertOwner(); if (live.current.busy || live.current.finished) return null;
    update({ busy: true, error: "" });
    try { const value = await operation(); if (!live.current.finished) assertOwner(); return value ?? null; }
    catch (error) { assertOwner(); update({ error: String(error) }); }
    finally { update({ busy: false }); }
    return null;
  }
  function card(): Card { if (live.current.card === null) throw new Error("角色卡尚未加载"); return live.current.card; }
  function group(): Group { if (live.current.group === null) throw new Error("群组尚未加载"); return live.current.group; }
  function changeCard(patch: Partial<Card>): void { assertOwner(); if (!live.current.busy) update({ card: { ...card(), ...patch } }); }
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
      update({ themeError: String(error) });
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
  /** Resolves exactly the requested saved entity; never substitutes the active/default role. */
  async function load(): Promise<void> {
    await act(async () => {
      const snapshot = await request({ action: "snapshot" }); assertOwner();
      const record = input.mode === "create"
        ? input.entity === "card" ? createCharacterDraft() : createGroupDraft()
        : input.entity === "card" ? snapshot.cards.find(value => value.id === input.id) : snapshot.groups.find(value => value.id === input.id);
      if (record === undefined) throw new Error("预览实体不存在：" + input.id);
      assertOwner(); update({ snapshot, tags: copy(snapshot.tags), card: input.entity === "card" ? copy(record as Card) : null, group: input.entity === "group" ? copy(record as Group) : null, loading: false });
      if (input.entity === "group" || (record as Card).avatarUri === null) void loadDefaultAvatar();
      if (live.current.editing) void loadThemes();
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
  async function edit(): Promise<void> { assertOwner(); update({ editing: true, tab: 0 }); if (live.current.themes === null) void loadThemes(); }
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
        const draft = card(); if (draft.name.trim() === "") throw new Error("角色名称不能为空");
        let bindingChanged = input.mode === "create";
        let memoryBindingChanged = input.mode === "create";
        if (input.mode !== "create") {
          const original = live.current.snapshot!.cards.find(value => value.id === input.id);
          if (original === undefined) throw new Error("角色卡已不存在");
          bindingChanged = !sameCharacterModelBinding(original, draft);
          memoryBindingChanged = original.memoryBindingMode !== draft.memoryBindingMode || original.sharedMemoryId !== draft.sharedMemoryId;
        }
        const bindingStatus = characterModelBindingStatus(draft, live.current.snapshot!.models);
        if (bindingChanged && bindingStatus.needsRebind) throw new Error(bindingStatus.label);
        if (memoryBindingChanged && draft.memoryBindingMode === "SHARED" && !live.current.snapshot?.stores.some(store => store.id === draft.sharedMemoryId)) throw new Error("请选择有效的共享记忆库");
        snapshot = await request({ action: "saveCharacter", card: copy(draft), create: input.mode === "create", tagChanges: copy(live.current.tagChanges) });
      } else {
        const draft = group(); if (draft.name.trim() === "") throw new Error("群组名称不能为空");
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
        if (draft.name.trim() === "") throw new Error("标签名称不能为空");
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
  /** Uses the existing host picker and file service; the selected asset remains plugin-owned. */
  async function chooseAvatar(): Promise<void> {
    await act(async () => {
      const selected = await ctx.openFilePicker({ picker: "image", allowMultiple: false, mimeTypes: ["image/*"], maxContentBytes: MAX_AVATAR_BYTES }); assertOwner();
      if (selected.cancelled) return;
      if (selected.files.length !== 1) throw new Error("请选择一个头像文件");
      const contentBase64 = readAvatarImport(selected.files[0]); assertOwner();
      const directory = ToolPkg.getSpaceDataDir().replace(/\/$/, "") + "/avatars";
      const created = await Tools.Files.mkdir(directory, true); if (!created.successful) throw new Error(created.details);
      const uri = directory + "/" + Date.now() + "-" + Math.random().toString(36).slice(2) + ".image";
      const written = await Tools.Files.writeBinary(uri, contentBase64);
      if (!written.successful) throw new Error(written.details); assertOwner();
      if (input.entity === "card") update({ card: { ...card(), avatarUri: uri } });
      else update({ group: { ...group(), avatarUri: uri } });
    });
  }
  // Geometry below follows main's OperitDialogScaffold / CharacterCardEditorDialog,
  // not a host-owned character widget: header 24/22/16/12, actions 24/0/24/20,
  // body 18/10/18/10, field bottom gap 12, radius 28, 760 x 820 bounds.
  const colors = ctx.MaterialTheme.colorScheme, enabled = !state.busy && !state.finished;
  const text = (value: string): ComposeNode => ctx.UI.Text({ text: value, fillMaxWidth: true, style: "bodyMedium" });
  const caption = (value: string): ComposeNode => ctx.UI.Text({ text: value, fillMaxWidth: true, style: "bodySmall", color: colors.onSurfaceVariant });
  const section = (title: string, value: string): ComposeNode => ctx.UI.Column({ key: "preview-" + title, fillMaxWidth: true, paddingBottom: 12, spacing: 6 }, [
    ctx.UI.Text({ text: title, style: "labelLarge", color: colors.onSurfaceVariant }),
    ctx.UI.SelectionContainer({}, text(value)),
  ]);
  /** A single native field with the same fullscreen suffix and line limits as main. */
  const field = (key: string, label: string, value: string, apply: (value: string) => void, maxLines = 1): ComposeNode =>
    ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 12 }, ctx.UI.TextField({ key: "entity-field-" + key, label, value, fillMaxWidth: true, enabled,
      singleLine: maxLines === 1, minLines: maxLines, maxLines, style: {}, onValueChange: apply,
      ...(maxLines === 1 ? {} : { suffixIconWidth: 36, suffixIconHeight: 36, trailingIcon: ctx.UI.Box({ width: 36, height: 36, contentAlignment: "center" }, ctx.UI.IconButton({ key: "entity-expand-" + key, width: 28, height: 28, contentPadding: { horizontal: 0, vertical: 0 }, enabled,
        onClick: () => { assertOwner(); update({ expanded: { key, label, value, apply }, fullscreen: true }); } }, ctx.UI.Icon({ name: "Fullscreen", size: 18 }))) }),
    }));
  const check = (key: string, label: string, checked: boolean, apply: (checked: boolean) => void): ComposeNode =>
    ctx.UI.Row({ key, fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [ctx.UI.Checkbox({ checked, enabled, onCheckedChange: apply }), ctx.UI.Text({ text: label, weight: 1 })]);
  const configure = (key: string, label: string, value: string, apply: () => void): ComposeNode => ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 12 },
    ctx.UI.Surface({ key, fillMaxWidth: true, color: "transparent", onClick: enabled ? apply : undefined },
      ctx.UI.InputDecorator({ label, enabled }, ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 12 }, [ctx.UI.Text({ text: value, weight: 1, maxLines: 1, overflow: "ellipsis", style: "bodyMedium" }), ctx.UI.Icon({ name: "Tune", size: 24 })]))));
  const select = (key: string, label: string, value: string | null, choices: readonly { id: string; label: string; subtitle?: string }[], apply: (value: string | null) => void, empty = en ? "Unbound" : "不绑定"): ComposeNode =>
    configure(key, label, choices.find(option => option.id === value)?.label ?? (value === null ? empty : (en ? "Bound configuration not found: " + value : "已绑定配置不存在：" + value)), () => {
      assertOwner(); update({ picker: { title: (en ? "Select " + label : "选择" + label), key, value, choices, apply, query: "" } });
    });
  const binding = (key: string, title: string, subtitleOff: string, subtitleOn: string, checked: boolean, apply: (checked: boolean) => void, children: ComposeNode[], switchEnabled = true): ComposeNode =>
    ctx.UI.Box({ key, fillMaxWidth: true, paddingBottom: 7 }, ctx.UI.Box({ fillMaxWidth: true, modifier: ctx.Modifier.border(1, colors.outlineVariant.copy({ alpha: 0.24 }), { cornerRadius: 12 }), paddingHorizontal: 10, paddingVertical: 6 },
      ctx.UI.Column({ fillMaxWidth: true }, [
        ctx.UI.Row({ fillMaxWidth: true, modifier: ctx.Modifier.heightIn({ minHeight: 46 }), verticalAlignment: "center", spacing: 8 }, [
          ctx.UI.Column({ weight: 1, spacing: 1 }, [ctx.UI.Text({ text: title, fontSize: 14, fontWeight: "700", color: enabled && switchEnabled ? colors.onSurface : colors.onSurface.copy({ alpha: 0.46 }) }), ctx.UI.Text({ text: checked ? subtitleOn : subtitleOff, fontSize: 12, color: enabled && switchEnabled ? colors.onSurfaceVariant : colors.onSurfaceVariant.copy({ alpha: 0.46 }) })]),
          ctx.UI.Switch({ key: key + "-switch", checked, enabled: enabled && switchEnabled, modifier: ctx.Modifier.scale(0.82), onCheckedChange: apply }),
        ]),
        ...(checked || !switchEnabled ? [ctx.UI.Spacer({ height: 6 }), ...children] : []),
      ])));
  // Keep form padding inside the scroll clip, as main's tab body does.
  // An outlined field's floating label paints above its own layout bounds.
  const body = (key: string, children: ComposeNode[], padding = { paddingStart: 18, paddingTop: 10, paddingEnd: 18, paddingBottom: 10 }): ComposeNode =>
    ctx.UI.LazyColumn({ key, fillMaxWidth: true }, children.map((child, index) =>
      ctx.UI.Box({ key: key + "-item-" + String(child.props?.key ?? index), fillMaxWidth: true,
        paddingStart: padding.paddingStart, paddingEnd: padding.paddingEnd,
        paddingTop: index === 0 ? padding.paddingTop : 0,
        paddingBottom: index === children.length - 1 ? padding.paddingBottom : 0,
      }, child)));
  const tabs = (key: string, labels: string[], selected: number, apply: (tab: number) => void): ComposeNode => ctx.UI.PrimaryTabRow({ key, fillMaxWidth: true, selectedTabIndex: selected,
    tabs: labels.map((label, tab) => ctx.UI.Tab({ key: key + "-" + tab, selected: selected === tab, enabled, onClick: () => { assertOwner(); apply(tab); } }, ctx.UI.Text({ text: label, style: "titleSmall" }))),
  });
  const standardButton = (key: string, label: string, action: () => Promise<ToolPkgTypes.JsonValue> | Promise<void> | ToolPkgTypes.JsonValue | void, filled = false): ComposeNode =>
    filled ? ctx.UI.Button({ key, text: label, enabled, onClick: action }) : ctx.UI.TextButton({ key, text: label, enabled, onClick: action });
  /** Same shared shell geometry as main, assembled exclusively from generic DSL controls. */
  function shell(title: string, child: ComposeNode, actions: ComposeNode[], width = 760, height = 820, plainBody = false, reading = false): ComposeNode {
    return ctx.UI.Column({ key: "native-entity-panel", ...(state.fullscreen ? { fillMaxSize: true } : { width, height }), modifier: ctx.Modifier.clip({ cornerRadius: state.fullscreen ? 0 : 28 }) }, [
      ctx.UI.Row({ key: "entity-header", fillMaxWidth: true, paddingStart: 24, paddingTop: reading ? 18 : 22, paddingEnd: 16, paddingBottom: reading ? 8 : 12, verticalAlignment: "center" }, [
        ctx.UI.Text({ text: title, style: reading ? "labelLarge" : "headlineSmall", fontWeight: reading ? "600" : "700", ...(reading ? { color: colors.onSurfaceVariant, fontSize: 14 } : {}), maxLines: 2, overflow: "ellipsis", weight: 1 }),
        ctx.UI.IconButton({ key: "entity-close", icon: "Close", enabled, onClick: close }),
      ]),
      ...(state.busy ? [ctx.UI.LinearProgressIndicator({ fillMaxWidth: true })] : []),
      ...(state.error === "" ? [] : [ctx.UI.Text({ key: "entity-error", text: state.error, color: colors.error, fillMaxWidth: true, paddingHorizontal: 24, paddingBottom: 12 })]),
      ctx.UI.Box({ key: "entity-content", weight: 1, fillMaxWidth: true, ...(plainBody ? {} : { paddingStart: 24, paddingTop: 16, paddingEnd: 24, paddingBottom: 20 }) }, child),
      ctx.UI.FlowRow({ key: "entity-footer", fillMaxWidth: true, paddingStart: 24, paddingTop: 0, paddingEnd: 24, paddingBottom: 20, horizontalArrangement: "end", spacing: 8, runSpacing: 8 }, actions),
    ]);
  }
  let panel: ComposeNode;
  const cancel = standardButton("entity-cancel", en ? "Cancel" : "取消", close);
  if (state.expanded !== null) {
    const expanded = state.expanded;
    panel = shell(expanded.label, ctx.UI.TextField({ key: "entity-expanded-input", label: expanded.label, value: expanded.value, fillMaxSize: true, minLines: 16, maxLines: 40, enabled, onValueChange: value => { assertOwner(); if (live.current.expanded !== null) update({ expanded: { ...live.current.expanded, value } }); } }), [cancel,
      standardButton("entity-primary", en ? "Save" : "保存", () => { assertOwner(); const draft = live.current.expanded; if (draft !== null) { draft.apply(draft.value); update({ expanded: null, fullscreen: false }); } }, true),
    ], 760, 620);
  } else if (state.picker !== null) {
    const picker = state.picker;
    const themePending = (picker.key === "theme" || picker.key === "entity-theme-picker") && state.themes === null;
    const choose = (id: string | null): void => { assertOwner(); picker.apply(id); update({ picker: null }); };
    const choices = picker.choices.filter(option => (option.label + " " + (option.subtitle ?? "")).toLowerCase().includes(picker.query.trim().toLowerCase()));
    panel = shell(picker.title, ctx.UI.Column({ fillMaxSize: true }, [
      field("picker-query", en ? "Search" : "搜索", picker.query, query => { assertOwner(); if (live.current.picker !== null) update({ picker: { ...live.current.picker, query } }); }),
      ...(themePending ? [state.themeError === "" ? caption(en ? "Loading theme configurations…" : "正在读取主题配置…") : ctx.UI.Column({ fillMaxWidth: true }, [ctx.UI.Text({ text: state.themeError, color: colors.error }), standardButton("entity-picker-retry", en ? "Reload themes" : "重新加载主题", loadThemes)])] : []),
      ctx.UI.LazyColumn({ key: "entity-picker-list", weight: 1, fillMaxWidth: true }, [
        ctx.UI.Row({ key: "entity-picker-clear", fillMaxWidth: true, paddingHorizontal: 8, paddingVertical: 9, verticalAlignment: "center", spacing: 10, onClick: () => choose(null) }, [ctx.UI.Icon({ name: picker.value === null ? "CheckCircle" : "CircleOutlined", size: 20, tint: picker.value === null ? colors.primary : colors.onSurfaceVariant }), text(en ? "Follow global / Unbound" : "跟随全局 / 不绑定")]),
        ...choices.map(option => ctx.UI.Row({ key: "entity-picker-" + option.id, fillMaxWidth: true, paddingHorizontal: 8, paddingVertical: 9, verticalAlignment: "center", spacing: 10, onClick: () => choose(option.id) }, [ctx.UI.Icon({ name: picker.value === option.id ? "CheckCircle" : "CircleOutlined", size: 20, tint: picker.value === option.id ? colors.primary : colors.onSurfaceVariant }), ctx.UI.Column({ weight: 1 }, [text(option.label), ...(option.subtitle === undefined ? [] : [caption(option.subtitle)])])])),
      ]),
    ]), [cancel], 580, 560);
  } else if (state.toolDraft !== null && state.snapshot !== null) {
    const draft = state.toolDraft, catalog = state.snapshot.toolCatalog;
    const names = en ? ["Built-in tools", "Plugins", "Skills", "MCP"] : ["内置工具", "插件", "技能", "MCP"], keys = ["allowedBuiltinTools", "allowedPackages", "allowedSkills", "allowedMcpServers"] as const;
    const key = keys[state.toolTab], available = [catalog.builtinTools, catalog.packages, catalog.skills, catalog.mcpServers][state.toolTab];
    // Keep stored sources removable after a tool is renamed, uninstalled or disconnected.
    const options = [...available, ...[...new Set(draft[key])].filter(name => !available.some(option => option.name === name))
      .map(name => ({ name, displayName: en ? name + " (source unavailable)" : name + "（来源已不可用）", description: "" }))];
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
    panel = shell(en ? "Configure allowed tools" : "配置允许使用的工具", ctx.UI.Column({ fillMaxSize: true }, [tabs("entity-tool-tabs", names, state.toolTab, toolTab => update({ toolTab })),
      ctx.UI.Row({ fillMaxWidth: true, paddingHorizontal: 18, paddingTop: 10, spacing: 8, verticalAlignment: "center" }, [
        ctx.UI.Box({ weight: 1 }, field("tool-query", en ? "Search" : "搜索", state.toolQuery, toolQuery => update({ toolQuery }))),
        ctx.UI.TextButton({ key: "entity-tool-select-all", text: allSelected ? (en ? "Deselect all" : "取消全选") : (en ? "Select all" : "全选"), enabled: enabled && visible.length > 0, onClick: toggleAll }),
      ]),
      ctx.UI.Box({ weight: 1, fillMaxWidth: true }, body("entity-tool-list", children)),
    ]), [cancel, standardButton("entity-primary", en ? "OK" : "确定", () => { assertOwner(); if (live.current.toolDraft !== null) changeCard({ toolAccessConfig: copy(live.current.toolDraft) }); update({ toolDraft: null }); }, true)], 760, 620, true);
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
    panel = shell(en ? "Export" : "导出", state.exportContent === "" ? ctx.UI.Column({ fillMaxWidth: true, spacing: 8 }, [standardButton("entity-export-json", en ? "Export JSON" : "导出 JSON", () => exportFile("operit")), ...(input.entity === "card" ? [standardButton("entity-export-tavern", en ? "Export Tavern JSON" : "导出酒馆 JSON", () => exportFile("tavern"))] : [])]) : body("entity-export-body", [caption(en ? "Click Save file to choose where to store it." : "点击保存文件选择保存位置。"), section("JSON", state.exportContent)]), [cancel, ...(state.exportContent === "" ? [] : [standardButton("entity-export-save", en ? "Save file" : "保存文件", writeExport, true)])], state.exportContent === "" ? 420 : 760, state.exportContent === "" ? 240 : 620);
  } else if (state.tagDraft !== null) {
    const draft = state.tagDraft;
    const children = state.tagDeleting ? [text(en ? `Delete tag “${draft.name}”?` : `确定删除标签“${draft.name}”？`)] : ([ ["name", en ? "Tag name" : "标签名称", 1], ["description", en ? "Description" : "描述", 1], ["promptContent", en ? "Prompt content" : "提示词内容", 6] ] as const).map(([key, label, lines]) => field("tag-" + key, label, draft[key], value => { assertOwner(); if (live.current.tagDraft !== null) update({ tagDraft: { ...live.current.tagDraft, [key]: value } }); }, lines));
    panel = shell(state.tagDeleting ? (en ? "Delete tag" : "删除标签") : draft.id === "" ? (en ? "Create tag" : "创建标签") : (en ? "Edit tag" : "编辑标签"), body("entity-tag-body", children, { paddingStart: 0, paddingTop: 0, paddingEnd: 0, paddingBottom: 0 }), [
      ...(draft.id === "" || state.tagDeleting ? [] : [standardButton("entity-tag-delete", en ? "Delete" : "删除", () => { assertOwner(); update({ tagDeleting: true }); })]), cancel, standardButton("entity-primary", state.tagDeleting ? (en ? "Delete" : "删除") : (en ? "Save" : "保存"), stageTag, true),
    ], 620, state.tagDeleting ? 240 : 520);
  } else if (state.tagManaging) {
    panel = shell(en ? "Manage tags" : "管理标签", body("entity-tag-manager", state.tags.map(tag => ctx.UI.Row({ key: "entity-tag-row-" + tag.id, fillMaxWidth: true, verticalAlignment: "center" }, [
      ctx.UI.Box({ weight: 1 }, check("entity-tag-" + tag.id, tag.name, state.card?.attachedTagIds.includes(tag.id) ?? false, checked => changeCard({ attachedTagIds: checked ? [...card().attachedTagIds, tag.id] : card().attachedTagIds.filter(id => id !== tag.id) }))),
      standardButton("entity-tag-edit-" + tag.id, en ? "Edit" : "编辑", () => { assertOwner(); update({ tagDraft: copy(tag) }); }),
      standardButton("entity-tag-remove-" + tag.id, en ? "Delete" : "删除", () => { assertOwner(); update({ tagDraft: copy(tag), tagDeleting: true }); }),
    ])), { paddingStart: 0, paddingTop: 0, paddingEnd: 0, paddingBottom: 0 }), [standardButton("entity-tag-create", en ? "Create tag" : "创建标签", () => { assertOwner(); update({ tagDraft: { id: "", name: "", description: "", promptContent: "", tagType: "CUSTOM" } }); }), standardButton("entity-cancel", en ? "Done" : "完成", close)], 620, 560);
  } else if (state.deleting) {
    const name = state.card?.name ?? state.group?.name;
    panel = shell(en ? "Confirm deletion" : "确认删除", text(en ? `Delete “${name}”? Chats bound to it will be unbound. This cannot be undone.` : `确定删除“${name}”？绑定它的聊天将解除绑定。此操作不可撤销。`), [standardButton("entity-cancel", en ? "Cancel" : "取消", close), standardButton("entity-primary", en ? "Delete" : "删除", remove, true)], 560, 240);
  } else {
    const pages: ComposeNode[][] = [[], [], []];
    if (state.loading) pages[0].push(ctx.UI.Box({ fillMaxSize: true, contentAlignment: "center" }, ctx.UI.LoadingIndicator({ size: 32 })));
    else if (state.snapshot === null) pages[0].push(standardButton("entity-retry", en ? "Reload" : "重新加载", load));
    else if (state.card !== null) {
      const draft = state.card, snapshot = state.snapshot;
      if (!state.editing) {
        pages[0].push(...renderEntityPreview(ctx, { card: draft, group: null, snapshot, tags: state.tags, avatar: state.avatar, themes: state.themes,
          themeError: state.themeError, configurationExpanded: state.previewConfigurationExpanded, onToggleConfiguration: togglePreviewConfiguration }));
      } else {
        pages[0].push(field("name", en ? "Character name" : "角色名称", draft.name, name => changeCard({ name })), field("description", en ? "Description" : "描述", draft.description, description => changeCard({ description })),
          ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 12 }, ctx.UI.InputDecorator({ label: en ? "Character avatar" : "角色头像", enabled }, ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center" }, [
            ctx.UI.Image({ key: "entity-edit-avatar", ...(draft.avatarUri === null ? { path: state.avatar ?? undefined } : { uri: draft.avatarUri }), width: 44, height: 44, contentScale: "crop", contentDescription: en ? "Character avatar" : "角色头像", modifier: ctx.Modifier.clip({ type: "circle" }) }), ctx.UI.Spacer({ width: 12 }), ctx.UI.Text({ text: draft.avatarUri ?? (en ? "Not set" : "未设置"), style: "bodyMedium", weight: 1, maxLines: 1, overflow: "ellipsis" }), ctx.UI.Spacer({ width: 8 }), standardButton("entity-choose-avatar", en ? "Choose" : "选择", chooseAvatar),
            ...(draft.avatarUri === null ? [] : [standardButton("entity-clear-avatar", en ? "Clear" : "清除", async () => { await act(async () => { assertOwner(); update({ card: { ...card(), avatarUri: null } }); if (live.current.avatar === null) void loadDefaultAvatar(); }); })]),
          ]))),
          field("characterSetting", en ? "Character setting" : "角色设定", draft.characterSetting, characterSetting => changeCard({ characterSetting }), 6), field("openingStatement", en ? "Opening statement" : "开场白", draft.openingStatement, openingStatement => changeCard({ openingStatement }), 3),
          ctx.UI.Column({ fillMaxWidth: true, paddingBottom: 12 }, [ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center" }, [ctx.UI.Text({ text: en ? "Tags" : "标签", weight: 1, fontWeight: "700" }), ctx.UI.TextButton({ key: "entity-tags-manage", enabled, onClick: () => { assertOwner(); update({ tagManaging: true }); } }, ctx.UI.Row({ spacing: 8, verticalAlignment: "center" }, [ctx.UI.Icon({ name: "Tune", size: 18 }), ctx.UI.Text({ text: en ? "Manage tags" : "管理标签" })]))]), ctx.UI.Spacer({ height: 6 }),
            state.tags.length === 0 ? caption(en ? "No prompt tags yet" : "暂无提示词标签") : ctx.UI.FlowRow({ spacing: 8, runSpacing: 8 }, state.tags.map(tag => ctx.UI.FilterChip({ key: "entity-tag-" + tag.id, selected: draft.attachedTagIds.includes(tag.id), enabled, label: ctx.UI.Text({ text: tag.name, maxLines: 1, overflow: "ellipsis", modifier: ctx.Modifier.widthIn({ maxWidth: 160 }) }), onClick: () => { assertOwner(); changeCard({ attachedTagIds: card().attachedTagIds.includes(tag.id) ? card().attachedTagIds.filter(id => id !== tag.id) : [...card().attachedTagIds, tag.id] }); } }))),
          ]),
        );
        for (const [key, label, lines] of [["otherContentChat", en ? "Additional chat content" : "聊天附加内容", 4], ["otherContentVoice", en ? "Additional voice content" : "语音附加内容", 4], ["advancedCustomPrompt", en ? "Custom advanced prompt" : "高级自定义 Prompt", 4], ["marks", en ? "Notes" : "备注", 3]] as const) pages[1].push(field(key, label, draft[key], value => changeCard({ [key]: value }), lines));
        const modelStatus = characterModelBindingStatus(draft, snapshot.models);
        const tts = snapshot.ttsConfigs.find(config => config.id === draft.ttsConfigId);
        const policy = draft.toolAccessConfig, count = policy.allowedBuiltinTools.length + policy.allowedPackages.length + policy.allowedSkills.length + policy.allowedMcpServers.length;
        pages[2].push(
          ...(modelStatus.needsRebind ? [
            ctx.UI.Text({ key: "entity-model-binding-error", text: modelStatus.label, color: colors.error, style: "bodyMedium" }),
            standardButton("entity-model-follow-global", en ? "Follow global model" : "跟随全局模型", () => changeCard({ chatModelBindingMode: "FOLLOW_GLOBAL", chatProviderId: null, chatModelId: null })),
          ] : []),
          binding("entity-model", en ? "Chat model" : "聊天模型", modelStatus.label, en ? "Use a fixed model configuration" : "使用固定模型配置", characterModelBindingMode(draft.chatModelBindingMode) === "FIXED_MODEL", checked => changeCard({ chatModelBindingMode: checked ? "FIXED_MODEL" : "FOLLOW_GLOBAL", chatModelId: checked ? card().chatModelId : null, chatProviderId: checked ? card().chatProviderId : null }), [select("entity-model-picker", en ? "Chat model configuration" : "聊天模型配置", draft.chatProviderId === null || draft.chatModelId === null ? null : JSON.stringify([draft.chatProviderId, draft.chatModelId]), snapshot.models.map(value => ({ id: JSON.stringify([value.providerId, value.modelId]), label: value.modelId, subtitle: value.providerName })), selected => { const model = snapshot.models.find(value => JSON.stringify([value.providerId, value.modelId]) === selected); if (model === undefined) throw new Error("请选择有效的提供商与模型"); changeCard({ chatModelBindingMode: "FIXED_MODEL", chatProviderId: model.providerId, chatModelId: model.modelId }); }, en ? "Select a chat model" : "请选择聊天模型")]),
          binding("entity-theme", en ? "Theme configuration" : "主题配置", en ? "Keep the current standalone theme" : "不改变当前独立主题", en ? "Use the card's theme configuration" : "使用角色卡主题配置", draft.themeConfigId !== null, checked => { if (!checked) changeCard({ themeConfigId: null }); else update({ picker: { title: en ? "Select theme configuration" : "选择主题配置", key: "theme", value: draft.themeConfigId, choices: state.themes ?? [], apply: themeConfigId => changeCard({ themeConfigId }), query: "" } }); }, [select("entity-theme-picker", en ? "Theme configuration" : "主题配置", draft.themeConfigId, state.themes ?? [], themeConfigId => changeCard({ themeConfigId }))]),
          binding("entity-tts", en ? "TTS configuration" : "TTS 配置", en ? "Follow global TTS configuration" : "跟随全局 TTS 配置", en ? "Use the card's TTS configuration" : "使用角色卡 TTS 配置", draft.ttsConfigId !== null, checked => { if (!checked) changeCard({ ttsConfigId: null }); else update({ picker: { title: en ? "Select TTS configuration" : "选择 TTS 配置", key: "tts", value: draft.ttsConfigId, choices: snapshot.ttsConfigs.map(config => ({ id: config.id, label: config.name, subtitle: config.providerType + " · " + config.voice })), apply: ttsConfigId => changeCard({ ttsConfigId }), query: "" } }); }, [select("entity-tts-picker", en ? "TTS configuration" : "TTS 配置", draft.ttsConfigId, snapshot.ttsConfigs.map(config => ({ id: config.id, label: config.name, subtitle: config.providerType + " · " + config.voice })), ttsConfigId => changeCard({ ttsConfigId }), tts?.name ?? (en ? "Select a TTS configuration" : "请选择 TTS 配置"))]),
          binding("entity-memory", en ? "Memory binding" : "记忆绑定", en ? "Use character memory" : "使用角色记忆", en ? "Use shared memory" : "使用共享记忆", draft.memoryBindingMode === "SHARED", checked => changeCard({ memoryBindingMode: checked ? "SHARED" : "CHARACTER", sharedMemoryId: checked ? card().sharedMemoryId : null }), [snapshot.stores.length === 0 ? caption(en ? "No shared memory store yet" : "还没有共享记忆库") : select("entity-store-picker", en ? "Shared memory store" : "共享记忆库", draft.sharedMemoryId, snapshot.stores.map(store => ({ id: store.id, label: store.name })), sharedMemoryId => changeCard({ sharedMemoryId }), en ? "Select a shared memory store" : "请选择共享记忆库")], snapshot.stores.length !== 0 || draft.memoryBindingMode === "SHARED"),
          binding("entity-tool", en ? "Tool access" : "工具访问", en ? "Follow global tool configuration" : "跟随全局工具配置", en ? "Choose which tools are allowed" : "自定义允许使用的工具", policy.enabled, checked => changeCard({ toolAccessConfig: { ...card().toolAccessConfig, enabled: checked } }), [configure("entity-tool-configure", en ? "Configure allowed tools" : "配置允许使用的工具", en ? "Configured " + count + " tool sources" : "已配置 " + count + " 个工具来源", () => { assertOwner(); update({ toolDraft: copy(card().toolAccessConfig), toolTab: 0, toolQuery: "" }); })]),
        );
        // References introduced by the plugin stay visible, without replacing main's sections.
        if (draft.sharedMemoryMounts.length !== 0) pages[2].push(section(en ? "Shared memory mounts" : "共享记忆挂载", JSON.stringify(draft.sharedMemoryMounts, null, 2)));
        if (state.themeError !== "") pages[2].push(ctx.UI.Text({ text: state.themeError, color: colors.error }), standardButton("entity-theme-retry", en ? "Reload themes" : "重新加载主题", async () => { await act(loadThemes); }));
      }
    } else if (state.group !== null && state.snapshot !== null) {
      const draft = state.group, snapshot = state.snapshot;
      if (!state.editing) pages[0].push(...renderEntityPreview(ctx, { card: null, group: draft, snapshot, tags: state.tags, avatar: state.avatar, themes: state.themes,
        themeError: state.themeError, configurationExpanded: state.previewConfigurationExpanded, onToggleConfiguration: togglePreviewConfiguration }));
      else {
        pages[0].push(field("name", en ? "Group name" : "群组名称", draft.name, name => changeGroup({ name })), field("description", en ? "Description" : "描述", draft.description, description => changeGroup({ description })),
          ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 12 }, ctx.UI.InputDecorator({ label: en ? "Group avatar" : "群组头像", enabled }, ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 12 }, [
            renderGroupAvatar(ctx, groupPortrait(draft, snapshot.cards), state.avatar, 44, "entity-edit-avatar"),
            ctx.UI.Text({ text: draft.avatarUri == null ? (en ? "Auto-composed from members in order (up to 9)" : "按成员顺序自动拼图（最多 9 位）") : (en ? "Custom avatar" : "自定义头像"), style: "bodyMedium", weight: 1 }),
            standardButton("entity-choose-avatar", en ? "Choose" : "选择", chooseAvatar),
            ...(draft.avatarUri == null ? [] : [standardButton("entity-clear-avatar", en ? "Use the member collage" : "使用成员拼图", () => changeGroup({ avatarUri: null }))]),
          ]))),
          select("entity-theme-picker", en ? "Theme configuration" : "主题配置", draft.themeConfigId, state.themes ?? [], themeConfigId => changeGroup({ themeConfigId })), ctx.UI.Text({ text: en ? "Characters in group" : "组内角色", style: "titleSmall", fontWeight: "700", paddingTop: 8, paddingBottom: 8 }));
        for (const option of snapshot.cards) {
          const selected = draft.members.some(member => member.characterCardId === option.id);
          pages[0].push(ctx.UI.Box({ fillMaxWidth: true, paddingBottom: 6 }, ctx.UI.Surface({ key: "entity-member-" + option.id, fillMaxWidth: true, color: selected ? colors.primaryContainer.copy({ alpha: 0.16 }) : colors.surfaceContainerHighest.copy({ alpha: 0.28 }), shape: { cornerRadius: 10 }, modifier: ctx.Modifier.border(1, selected ? colors.primary.copy({ alpha: 0.45 }) : colors.outlineVariant.copy({ alpha: 0.28 }), { cornerRadius: 10 }),
            onClick: () => { assertOwner(); const members = selected ? group().members.filter(member => member.characterCardId !== option.id) : [...group().members, { characterCardId: option.id, orderIndex: group().members.length }]; changeGroup({ members: members.map((member, orderIndex) => ({ ...member, orderIndex })) }); },
          }, ctx.UI.Row({ fillMaxWidth: true, paddingHorizontal: 12, paddingVertical: 8, spacing: 10, verticalAlignment: "center" }, [ctx.UI.Icon({ name: selected ? "CheckCircle" : "CircleOutlined", size: 18, tint: selected ? colors.primary : colors.onSurfaceVariant }), ctx.UI.Image({ width: 28, height: 28, ...(option.avatarUri === null ? { path: state.avatar ?? undefined } : { uri: option.avatarUri }), modifier: ctx.Modifier.clip({ type: "circle" }), contentScale: "crop", contentDescription: option.name }), ctx.UI.Column({ weight: 1 }, [ctx.UI.Text({ text: option.name, style: "bodyMedium", fontWeight: "700", maxLines: 1, overflow: "ellipsis" }), ...(option.description.trim() === "" ? [] : [caption(option.description)])])]))));
        }
      }
    }
    const isCard = state.card !== null;
    const reading = !state.editing;
    const page = reading ? body("entity-preview-body", pages[0], { paddingStart: 24, paddingTop: 8, paddingEnd: 24, paddingBottom: 24 }) : isCard ? ctx.UI.Column({ fillMaxSize: true }, [tabs("entity-tab", en ? ["Basics", "Content", "Bindings"] : ["基础", "内容", "绑定"], state.tab, tab => update({ tab })), ctx.UI.HorizontalPager({ key: "entity-pager", weight: 1, fillMaxWidth: true, currentPage: state.tab, onPageChanged: tab => { assertOwner(); if (tab >= 0 && tab < 3) update({ tab }); } }, pages.map((children, index) => body("entity-body-" + index, children)))]) : body("entity-body", pages[0], { paddingStart: 0, paddingTop: 0, paddingEnd: 0, paddingBottom: 0 });
    const title = state.editing ? input.mode === "create" ? input.entity === "card" ? (en ? "Create character card" : "创建角色卡") : (en ? "Create group" : "创建群组") : input.entity === "card" ? (en ? "Edit character card" : "编辑角色卡") : (en ? "Edit group" : "编辑群组") : input.entity === "card" ? (en ? "Character card" : "角色卡") : (en ? "Character group" : "角色群组");
    panel = shell(title, page, [
      ...(state.editing && input.mode !== "create" ? [
        standardButton("entity-delete", en ? "Delete" : "删除", () => { assertOwner(); update({ deleting: true }); }),
        standardButton("entity-export", en ? "Export" : "导出", () => { assertOwner(); update({ exporting: true }); }),
      ] : []),
      standardButton("entity-cancel", state.editing ? (en ? "Cancel" : "取消") : (en ? "Close" : "关闭"), close),
      ...(state.snapshot === null || state.finished ? [] : [standardButton("entity-primary", state.editing ? (en ? "Save" : "保存") : (en ? "Edit" : "编辑"), state.editing ? save : edit, true)]),
    ], reading ? isCard ? 680 : 620 : isCard ? 760 : 620, reading ? 760 : 820, reading || isCard, reading);
  }
  return ctx.UI.Dialog({ key: "character-presentation", onLoad: load, closeOnDismissRequest: false, onDismissRequest: close,
    containerColor: colors.surfaceContainerHigh, shape: { cornerRadius: state.fullscreen ? 0 : 28 },
    properties: { fullscreen: state.fullscreen, usePlatformDefaultWidth: false, dismissOnClickOutside: false },
  }, panel);
}
