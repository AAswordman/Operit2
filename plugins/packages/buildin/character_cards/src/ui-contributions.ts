import type { Card, JsonValue, ActivePrompt, Snapshot } from "./model";
import type { DomainInput, DomainOperation, DomainOutput, ChatBindingRecord } from "./api";
import { parseDomainPayload, record } from "./domain";
import { parseChatSelection, resolveChatSelection, selectionForActive as encodeSelection } from "./chat-bindings";
import { text } from "./lang.js";
export { encodeSelection };
import { type PresentationCancel, type PresentationComplete, type ScreenSession, type ScreenPresentation, type PresentedScreen, type SelectScreen, type ScreenResult, createScreenSession, parseScreenResult } from "./presentation";
import { getService } from "./service-runtime";
import { findChatBinding, bindingsForChats, chatSelection } from "./chat-storage";
import { chatUiRoutes } from "./definition";
import { characterModelBinding, characterModelBindingMode } from "./model-binding";
import type { ChatModelBinding } from "./api";
import type { CharacterCardsService } from "./service-runtime";
import { uiRequest } from "./ui-controls";
import { createChatInput } from "./chat-lifecycle";
import { traceCharacterLoad } from "./diagnostics";
import { avatarFrames, avatarSource } from "./character-avatar";
import { groupAvatarUri } from "./group-avatar-image";

/** Describes every possible sender's model without choosing a group executor. */
export interface ModelSelection { participants: { id: string; name: string; binding: ChatModelBinding; followsGlobal: boolean }[] }

/** Projects the same model binding rules used for actual requests from an explicit selection. */
export async function modelSelection(selection: string, service: Pick<CharacterCardsService, "getCharacters" | "getGroup">, global: ChatModelBinding): Promise<ModelSelection> {
  const selected = parseChatSelection(selection);
  if (selected.kind === "model") return { participants: [{ id: "model:chat", name: text("modelOnly"), binding: { ...global }, followsGlobal: true }] };
  let ids: string[];
  if (selected.kind === "card") ids = [selected.id];
  else {
    const group = await service.getGroup(selected.id);
    if (group.id !== selected.id || group.members.length === 0) throw new Error("群组不存在或没有成员：" + selected.id);
    ids = [...group.members].sort(
      /** Preserves saved sender order without planning an execution. */
      (left, right) => left.orderIndex - right.orderIndex,
    ).map(
      /** Retains the exact member identity for the role read. */
      member => member.characterCardId,
    );
    if (new Set(ids).size !== ids.length) throw new Error("群组包含重复成员");
  }
  const cards = await service.getCharacters(ids);
  if (cards.length !== ids.length) throw new Error("角色读取返回了不同数量的角色");
  const participants: ModelSelection["participants"] = [];
  for (const [index, id] of ids.entries()) {
    const card = cards[index];
    if (card.id !== id) throw new Error("角色读取返回了不同的标识：" + id);
    participants.push({ id, name: card.name, binding: characterModelBinding(card, global), followsGlobal: characterModelBindingMode(card.chatModelBindingMode) === "FOLLOW_GLOBAL" });
  }
  return { participants };
}

/** Reads a real chat's binding or the explicit draft selection without resolving voice, memory or prompts. */
export async function chatModelSelectionApi(event: ToolPkg.PublicApiEvent<{ chatId: string | null; defaultModelBinding: ChatModelBinding }>): Promise<ModelSelection> {
  requireUiCaller(event.callerPackage);
  const input = fields(event.payload, ["chatId", "defaultModelBinding"], "chat model selection");
  const chatId = nullableString(input.chatId, "chatId");
  const binding = fields(input.defaultModelBinding, ["providerId", "modelId"], "default model binding");
  const global = { providerId: chatIdentity(binding.providerId, "providerId"), modelId: chatIdentity(binding.modelId, "modelId") };
  const service = await getService();
  const selection = chatId === null ? encodeSelection(await service.dispatchDomain("activePrompt.get", {})) : await chatSelection(chatId);
  return modelSelection(selection, service, global);
}

/** Separates the actual native selector from the large Web editor route without exposing either mode to the host. */
export interface ChatUiRoutes { readonly editor: string; readonly selection: string; readonly execution: string }
/** Carries an explicitly global or existing-chat selection projection, not a persisted binding record. */
export interface ContextSelection { chatId: string | null; selection: string | null }

/** Uses the existing owner-qualified route identifier, never a package-specific host entry point. */
export interface UiAction { routeId: string; input: JsonValue }
/** Describes display-only title text and an explicitly avatar-scoped preview action. */
export interface UiIdentity { title: string; avatarUri: string | null; avatarAction: UiAction }
/** Keeps chat layers independent of the flattened image used by single-image surfaces. */
interface ChatPortrait {
  uri: string | null;
  frame: ({ uri: string } & Card["avatarFrameTransform"]) | null;
}

/** Resolves packaged artwork on this device and leaves private uploads in shared storage. */
async function chatPortrait(value: Card["userAvatar"]): Promise<ChatPortrait> {
  const uri = avatarSource(value);
  if (!value.avatarFrameUri) return { uri, frame: null };
  const preset = avatarFrames.find(frame => frame.uri === value.avatarFrameUri);
  const frameUri = preset ? await preset.open() : value.avatarFrameUri;
  return { uri, frame: { uri: frameUri, ...value.avatarFrameTransform } };
}

/** Returns only generic chat context presentation fields at the host boundary. */
export interface ContextActions {
  identity: UiIdentity | null; backgroundUri: string | null;
  avatars?: {
    userName: string | null;
    user: ChatPortrait | null;
    participants: Record<string, ChatPortrait>;
    previewParticipantId: string | null;
  };
}
/** Uses the real generic Flutter chat history summary contract without legacy domain fields. */
export interface ChatSummary {
  id: string; title: string; updatedAt: string; displayOrder: number;
  workspaceId: string | null; workspaceName: string | null; locked: boolean; pinned: boolean;
}
/** Projects chat identities into an owner-defined section with opaque selection and preview input. */
export interface ChatSection {
  id: string; title: string; avatarUri: string | null; chatIds: string[];
  selection: JsonValue; preview: UiAction;
}
/** Returns every persisted owner section, including selectable sections with no chats yet. */
export interface ListSections { sections: ChatSection[] }
/** Carries the locked generic text-attachment completion value, without domain owner information. */
export interface TextAttachment { type: "text"; name: string; content: string; mediaType: "text/plain" }

/** Carries the existing typed main-runtime domain IPC envelope used by UI and memory tools. */
export type DomainMessage<K extends DomainOperation = DomainOperation> = { [P in K]: { operation: P; input: DomainInput<P> } }[K];

/** Validates operation membership and all declared input fields using the service's actual domain parser. */
export function parseDomainMessage(value: unknown): DomainMessage {
  const envelope = record(value, "character-memory.domain"), keys = Object.keys(envelope);
  if (keys.length !== 2 || !keys.every(
    /** Rejects protocol spellings other than the established operation/input fields. */
    key => key === "operation" || key === "input",
  )) throw new Error("character-memory.domain requires exactly operation and input");
  if (typeof envelope.operation !== "string" || envelope.operation.trim() === "") throw new Error("character-memory.domain.operation must be nonblank");
  const operation = envelope.operation as DomainOperation;
  return { operation, input: parseDomainPayload(operation, envelope.input) } as DomainMessage;
}

/** Calls the same main-runtime owner rather than constructing a Compose-runtime repository. */
export function callMainDomain<K extends DomainOperation>(operation: K, input: DomainInput<K>): Promise<DomainOutput<K>> {
  const checked = parseDomainPayload(operation, input);
  return traceCharacterLoad(3, "ipc.domain." + operation,
    () => ToolPkg.ipc.call<DomainMessage<K>, DomainOutput<K>>("character-memory.domain", { operation, input: checked }, { targetRuntime: "main" }));
}

/** Requires a nonblank generic identity without normalizing or inferring another chat. */
export function chatIdentity(value: unknown, label: string): string {
  if (typeof value !== "string" || value.trim() === "") throw new Error(label + " must be a nonblank string");
  return value;
}

/** Validates exact request fields at the contribution boundary, rejecting undocumented protocol fields. */
function fields(value: unknown, expected: readonly string[], label: string): Record<string, unknown> {
  const object = record(value, label), keys = Object.keys(object);
  if (keys.length !== expected.length || keys.some(
    /** Requires each key to be one of the exact documented field names. */
    key => expected.indexOf(key) < 0,
  )) throw new Error(label + " has invalid fields");
  return object;
}

/** Requires an explicit string or null without treating empty metadata as another source. */
function nullableString(value: unknown, label: string): string | null {
  if (value === null || typeof value === "string") return value;
  throw new Error(label + " must be a string or null");
}

/** Decodes the explicitly global or current-chat context request sent by Flutter. */
export function parseChatRequest(value: unknown): { chatId: string | null } {
  const input = fields(value, ["chatId"], "chat UI request");
  return { chatId: input.chatId === null ? null : chatIdentity(input.chatId, "chatId") };
}

/** Validates the actual generic history metadata emitted by chatUiHistorySummary. */
export function parseSectionsRequest(value: unknown): { chats: ChatSummary[] } {
  const input = fields(value, ["chats"], "chat.list.sections");
  if (!Array.isArray(input.chats)) throw new Error("chat.list.sections.chats must be an array");
  const chats: ChatSummary[] = [], ids = new Set<string>();
  for (const raw of input.chats) {
    const chat = fields(raw, ["id", "title", "updatedAt", "displayOrder", "workspaceId", "workspaceName", "locked", "pinned"], "chat summary");
    const id = chatIdentity(chat.id, "chat.id");
    if (ids.has(id)) throw new Error("Duplicate chat summary: " + id);
    ids.add(id);
    if (typeof chat.title !== "string" || typeof chat.updatedAt !== "string") throw new Error("Chat summary title and updatedAt must be strings");
    for (const key of ["workspaceId", "workspaceName"] as const) if (chat[key] !== null && typeof chat[key] !== "string") throw new Error("Chat summary " + key + " must be a string or null");
    if (typeof chat.displayOrder !== "number" || !Number.isSafeInteger(chat.displayOrder)) throw new Error("Chat summary displayOrder must be an integer");
    if (typeof chat.locked !== "boolean" || typeof chat.pinned !== "boolean") throw new Error("Chat summary locked and pinned must be booleans");
    const workspaceId = nullableString(chat.workspaceId, "chat.workspaceId");
    const workspaceName = nullableString(chat.workspaceName, "chat.workspaceName");
    chats.push({ id, title: chat.title, updatedAt: chat.updatedAt, displayOrder: chat.displayOrder, workspaceId, workspaceName, locked: chat.locked, pinned: chat.pinned });
  }
  return { chats };
}

/** Restricts presentation-facing APIs to the authenticated host, not arbitrary invoking packages. */
export function requireUiCaller(caller: string): void {
  if (caller !== "host") throw new Error("Chat UI contributions require an authenticated host caller");
}


/** Publishes chat identity and background independently of the plugin-rendered input menu. */
export async function contextActions(routes: ChatUiRoutes, target: ContextSelection, directory: Pick<Snapshot, "cards" | "groups">): Promise<ContextActions> {
  const selected = parseChatSelection(resolveChatSelection(target.selection, directory.cards, directory.groups));
  if (selected.kind === "model") return { identity: null, backgroundUri: null };
  const record = (selected.kind === "card" ? directory.cards : directory.groups).find(item => item.id === selected.id)!;
  const actions: ContextActions = {
    identity: { title: record.name, avatarUri: record.avatarUri ?? null, avatarAction: previewAction(routes.editor, selected.kind, selected.id) },
    backgroundUri: null,
  };
  const card = "members" in record ? null : record;
  const members = "members" in record ? new Set(record.members.map(member => member.characterCardId)) : null;
  const participants = directory.cards.filter(item => item === card || members?.has(item.id));
  const portraits = await Promise.all(participants.map(chatPortrait));
  actions.avatars = {
    userName: card?.userName?.trim() || null,
    user: card?.userAvatar?.avatarUri ? await chatPortrait(card.userAvatar) : null,
    participants: Object.fromEntries(participants.map((item, index) => [item.id, portraits[index]])),
    previewParticipantId: card?.id ?? null,
  };
  return actions;
}

/** Builds an opaque entity preview action without exposing its domain input to Flutter consumers. */
function previewAction(routeId: string, entity: "card" | "group", id: string): UiAction {
  return { routeId, input: { mode: "preview", entity, id } };
}

/** Projects real bindings into every persisted character and group section, preserving caller chat order. */
export function listSections(routeId: string, directory: Snapshot, bindings: readonly ChatBindingRecord[], chatIds: readonly string[]): ListSections {
  const byChat = new Map<string, string>();
  for (const binding of bindings) {
    if (byChat.has(binding.chatId)) throw new Error("Duplicate chat binding: " + binding.chatId);
    byChat.set(binding.chatId, resolveChatSelection(binding.selection, directory.cards, directory.groups));
  }
  const sections: ListSections["sections"] = [];
  for (const kind of ["card", "group"] as const) {
    for (const record of kind === "card" ? directory.cards : directory.groups) {
      const selection = kind + ":" + record.id;
      sections.push({ id: selection, title: record.name, avatarUri: record.avatarUri ?? null, selection, preview: previewAction(routeId, kind, record.id), chatIds: boundChats(selection) });
    }
  }
  /** Selects only the caller's actual chats that have this exact stored opaque selection. */
  function boundChats(selection: string): string[] {
    return chatIds.filter(chatId => (byChat.get(chatId) ?? "model:chat") === selection);
  }
  const modelChats = boundChats("model:chat");
  if (modelChats.length > 0) sections.push({ id: "model:chat", title: text("modelOnly"), avatarUri: null, selection: "model:chat", preview: { routeId: chatUiRoutes.selection, input: { mode: "select", chatId: null, kind: "all", selected: { Model: { id: "chat" } } } }, chatIds: modelChats });
  return { sections };
}

/** Reads the real chat binding and persisted records through the one main-runtime service. */
export async function chatContextActionsApi(event: ToolPkg.PublicApiEvent<{ chatId: string | null }>): Promise<ContextActions> {
  requireUiCaller(event.callerPackage);
  const input = parseChatRequest(event.payload), service = await getService();
  const directory = await service.sidebarDirectory();
  const binding = input.chatId === null ? null : await findChatBinding(input.chatId);
  const selection = input.chatId === null ? encodeSelection(await service.dispatchDomain("activePrompt.get", {})) : binding?.selection ?? null;
  const actions = await contextActions(chatUiRoutes, { chatId: input.chatId, selection }, directory);
  const group = directory.groups.find(group => selection === "group:" + group.id);
  if (actions.identity !== null && group !== undefined) actions.identity.avatarUri = await groupAvatarUri(group, directory.cards);
  return actions;
}

/** Projects actual chat bindings into owner-defined sections instead of reading old Flutter character fields. */
export async function chatListSectionsApi(event: ToolPkg.PublicApiEvent<{ chats: ChatSummary[] }>): Promise<ListSections> {
  requireUiCaller(event.callerPackage);
  const input = parseSectionsRequest(event.payload), service = await getService(), directory = await service.snapshot();
  const groups = await Promise.all(directory.groups.map(async group => ({ ...group, avatarUri: await groupAvatarUri(group, directory.cards) })));
  const bindings = [];
  for (const [chatId, selection] of await bindingsForChats(input.chats.map(chat => chat.id))) bindings.push({ chatId, selection });
  return listSections(chatUiRoutes.editor, { ...directory, groups }, bindings, input.chats.map(
    /** Preserves the host's actual chat ordering in each section. */
    chat => chat.id,
  ));
}

/** Registers the context and sidebar presentation contracts without opening storage or reading directories. */
export function registerUiContributionApis(): void {
  ToolPkg.registerApi({ name: "chat.model.selection", function: chatModelSelectionApi });
  ToolPkg.registerApi({ name: "chat.context.actions", function: chatContextActionsApi });
  ToolPkg.registerApi({ name: "chat.list.sections", function: chatListSectionsApi });
}

/** Extends the existing plugin screen session with durable chat binding and generic completion values. */
/** Adds the explicit selector target to the typed package presentation input. */
export type UiPresentedScreen = Exclude<PresentedScreen, SelectScreen> | (SelectScreen & { readonly chatId: string | null; readonly openLatestChat?: true });
/** Preserves the package input throughout the Compose presentation chain. */
export type UiPresentation = ScreenPresentation<UiPresentedScreen>;

export interface UiScreenSession extends Omit<ScreenSession, "completeScreen"> {
  /** Commits a real binding before completing, or converts a completed attachment to generic text. */
  completeScreen(value: ScreenResult): Promise<PresentationComplete>;
}

/** Adapts opaque caller input locally while keeping currentScreen's existing Web contract unchanged. */
export function createUiScreenSession(presentation: UiPresentation | null): UiScreenSession {
  let selectorTarget: { chatId: string | null; openLatestChat: boolean } | null = null;
  let checked: ScreenPresentation | null = presentation;
  if (presentation !== null && presentation.input.mode === "select") {
    const { chatId, openLatestChat, ...screenInput } = presentation.input;
    if (openLatestChat !== undefined && openLatestChat !== true) throw new Error("presentation.input.openLatestChat must be true when supplied");
    if (chatId !== null) chatIdentity(chatId, "presentation.input.chatId");
    selectorTarget = { chatId, openLatestChat: openLatestChat === true };
    checked = { requestId: presentation.requestId, input: screenInput };
  }
  const session = createScreenSession(checked);
  let completing = false, finished = false;
  return {
    /** Reads only the package screen parameters needed by the reused typed Web view. */
    currentScreen: () => session.currentScreen(),
    /** Persists a selector choice through main IPC before acknowledging its caller-owned request. */
    async completeScreen(value: ScreenResult): Promise<PresentationComplete> {
      if (finished) throw new Error("This presentation has already finished");
      if (completing) throw new Error("A presentation completion is already running");
      const current = session.currentScreen();
      if (current.input.mode === "manage") throw new Error("Management has no presentation completion channel");
      const result = parseScreenResult(value, current.input);
      completing = true;
      try {
        let completion: PresentationComplete;
        switch (result.mode) {
          case "select": {
            if (selectorTarget === null) throw new Error("Selector has no explicit global or chat target");
            const selection = encodeSelection(result.selection);
            if (selectorTarget.openLatestChat) {
              // The shared catalog is sorted by update time and joins only live chats with their saved bindings.
              const chats = await uiRequest({ action: "listBindableChats" });
              const latest = chats.find(chat => (chat.selection ?? "model:chat") === selection);
              const chatId = latest?.id ?? (await Tools.Chat.createNew({
                setAsCurrentChat: false, sourceChatId: null, input: createChatInput(selection),
              })).chatId;
              chatIdentity(chatId, "selected conversation");
              const complete = session.completeScreen(result);
              completion = { ...complete, value: { type: "toolpkg.chat.activate", chatId } };
              break;
            }
            if (selectorTarget.chatId === null) {
              const identity = parseChatSelection(selection);
              const active = identity.kind === "model"
                ? await callMainDomain("activePrompt.setModel", {})
                : identity.kind === "card"
                ? await callMainDomain("activePrompt.setCard", { id: identity.id })
                : await callMainDomain("activePrompt.setGroup", { id: identity.id });
              if (!active.active || active.id !== identity.id || active.type !== (identity.kind === "model" ? "model" : identity.kind === "card" ? "character_card" : "character_group")) throw new Error("Main runtime did not confirm the selected global active prompt");
            } else {
              const chatId = selectorTarget.chatId;
              const binding = await callMainDomain("chat.configuration.binding.write", { chatId, selection });
              if (binding.chatId !== chatId || binding.selection !== selection) throw new Error("Main runtime did not confirm the selected chat binding");
            }
            const complete = session.completeScreen(result);
            completion = { ...complete, value: { selection, contextKey: selection } };
            break;
          }
          case "memory-attachment": {
            const complete = session.completeScreen(result);
            completion = { ...complete, value: { type: "text", name: text("memoryAttachment"), content: result.content, mediaType: "text/plain" } };
            break;
          }
          case "preview":
          case "edit": completion = session.completeScreen(result); break;
        }
        finished = true;
        return completion;
      } finally { completing = false; }
    },
    /** Cancels the same caller request without invoking any binding write or returning domain data. */
    cancelScreen(): PresentationCancel {
      if (finished) throw new Error("This presentation has already finished");
      if (completing) throw new Error("Cannot cancel during a presentation commit");
      const cancellation = session.cancelScreen();
      finished = true;
      return cancellation;
    },
  };
}