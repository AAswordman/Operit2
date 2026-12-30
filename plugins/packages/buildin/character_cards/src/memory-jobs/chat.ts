import type { CharacterRepository } from "../canonical";
import type { Card, MemoryChat, MemoryChatListing, MemoryChatMessage, MemoryJobWindow, MemoryRebuild } from "../model";
import { parseChatSelection } from "../chat-bindings";
import type { ChatResourceRoute } from "../api";
import { readMessageAuthor } from "../chat-storage";
import { MEMORY_REBUILD_WINDOW_RANGE, assertBoolean, assertInteger, assertMemoryChatMessage, assertObject, assertString, requireId } from "../validation";

/** Requires exact generic chat-summary fields without inventing unavailable history metadata. */
function assertChat(value: unknown): asserts value is MemoryChat {
  assertObject(value, "chat"); requireId(value.id, "chat id"); assertString(value.title, "chat title");
  for (const key of ["messageCount", "inputTokens", "outputTokens"] as const) assertInteger(value[key], key, 0);
  for (const key of ["createdAt", "updatedAt"] as const) assertString(value[key], key);
  assertBoolean(value.isCurrent, "current chat");
}

/** Requires an exact host identity through the existing lookup, without relying on capped title lists. */
export async function requireChat(chatId: string): Promise<MemoryChat> {
  requireId(chatId, "chat id");
  const result = await Tools.Chat.findChat({ query: chatId, match: "exact", index: 0 });
  assertInteger(result.matchedCount, "matched chat count", 1);
  assertChat(result.chat);
  if (result.matchedCount !== 1 || result.chat.id !== chatId) throw new Error("Chat lookup does not identify exactly one host record: " + chatId);
  return result.chat;
}

/** Looks up the transcript metadata by ID without counting every chat in the space. */
export async function readChatMetadata(chatId: string): Promise<MemoryChat> {
  requireId(chatId, "chat id");
  const { chats } = await Tools.Chat.listChats({ chat_ids: [chatId], limit: 1 });
  const [chat] = chats;
  if (chats.length !== 1 || chat.id !== chatId) throw new Error("Chat lookup does not identify exactly one host record: " + chatId);
  assertChat(chat);
  return chat;
}

/** Resolves participants solely from the real persisted plugin chat selection. */
export async function chatParticipants(chatId: string, repository: CharacterRepository): Promise<Card[]> {
  const binding = await repository.chatBindings.findChatBinding(chatId);
  const selection = parseChatSelection(binding === null ? "model:chat" : binding.selection);
  if (selection.kind === "model") return [];
  if (selection.kind === "card") return [await repository.getCharacter(selection.id)];
  const group = await repository.getGroup(selection.id);
  if (group.members.length === 0) throw new Error("Selected chat group has no participants: " + group.id);
  const members = [...group.members].sort(
    /** Preserves the exact stored participant order. */
    (left, right) => left.orderIndex - right.orderIndex,
  );
  const result: Card[] = [];
  for (const member of members) result.push(await repository.getCharacter(member.characterCardId));
  return result;
}

/** Resolves one actual primary memory owner while enforcing an existing shared-library reference. */
export async function primaryOwner(card: Card, repository: CharacterRepository): Promise<string> {
  switch (card.memoryBindingMode) {
    case "CHARACTER": return "character:" + card.id;
    case "SHARED": {
      const id = requireId(card.sharedMemoryId, "primary shared library"); await repository.getStore(id); return "shared:" + id;
    }
    default: throw new Error("Invalid memory binding mode: " + card.memoryBindingMode);
  }
}

/** Requires the selected participants to own or explicitly permit writes to this resource. */
export async function requireChatOwner(chatId: string, ownerKey: string, repository: CharacterRepository): Promise<void> {
  const cards = await chatParticipants(chatId, repository);
  for (const card of cards) {
    if (await primaryOwner(card, repository) === ownerKey) return;
    for (const mount of card.sharedMemoryMounts) if (mount.writable && "shared:" + mount.sharedMemoryId === ownerKey) { await repository.getStore(mount.sharedMemoryId); return; }
  }
  throw new Error("Chat is not writable for this memory owner: " + chatId + " / " + ownerKey);
}

export interface CurrentMessageMemoryAccess { primaryOwnerKey: string; resources: ChatResourceRoute[]; authorMissing: boolean }

/** Resolves the message author against current memory bindings and grants. */
export async function currentMessageMemoryAccess(chatId: string, message: MemoryChatMessage, repository: CharacterRepository): Promise<CurrentMessageMemoryAccess> {
  assertMemoryChatMessage(message);
  const participantId = await readMessageAuthor(chatId, message.timestamp, message.variantIndex);
  if (participantId === null || participantId === "model:chat") return { primaryOwnerKey: "", resources: [], authorMissing: participantId === null };
  const card = await repository.getCharacter(participantId);
  const primaryOwnerKey = await primaryOwner(card, repository);
  const resources: ChatResourceRoute[] = [{ key: primaryOwnerKey, readable: true, writable: true }];
  for (const mount of card.sharedMemoryMounts) {
    await repository.getStore(mount.sharedMemoryId);
    const key = "shared:" + mount.sharedMemoryId;
    const existing = resources.find(resource => resource.key === key);
    if (existing) { existing.readable ||= mount.readable; existing.writable ||= mount.writable; }
    else resources.push({ key, readable: mount.readable, writable: mount.writable });
  }
  return { primaryOwnerKey, resources, authorMissing: false };
}

/** Uses explicit chat authorization for legacy replies without author metadata. */
export async function requireMessageOwner(chatId: string, message: MemoryChatMessage, ownerKey: string, repository: CharacterRepository): Promise<CurrentMessageMemoryAccess> {
  const access = await currentMessageMemoryAccess(chatId, message, repository);
  if (access.authorMissing) {
    await requireChatOwner(chatId, ownerKey, repository);
    return access;
  }
  if (!access.resources.some(resource => resource.key === ownerKey && resource.writable)) throw new Error("Message author is not currently writable for this memory owner: " + ownerKey);
  return access;
}

/** Keeps legacy history usable through the selected chat's current memory permissions. */
export async function requireMessagesOwner(chatId: string, messages: MemoryChatMessage[], ownerKey: string, repository: CharacterRepository): Promise<void> {
  let hasUnattributedReply = false;
  for (const message of messages) {
    if (message.sender !== "ai" && message.sender !== "assistant") continue;
    const access = await currentMessageMemoryAccess(chatId, message, repository);
    hasUnattributedReply ||= access.authorMissing;
    if (access.resources.some(resource => resource.key === ownerKey && resource.writable)) return;
  }
  if (hasUnattributedReply) {
    await requireChatOwner(chatId, ownerKey, repository);
    return;
  }
  throw new Error("History has no assistant author currently writable for this memory owner: " + ownerKey);
}
/** Lists real host summaries under their stored plugin binding, reporting bindings whose Core conversation disappeared instead of failing the whole listing. */
export async function listMemoryChats(ownerKey: string, repository: Pick<CharacterRepository, "readMemorySettings" | "chatBindings">): Promise<MemoryChatListing> {
  await repository.readMemorySettings(ownerKey);
  const selected = await repository.chatBindings.chatsForMemoryOwner(ownerKey);
  const chats: MemoryChat[] = [], missingChatIds: string[] = [];
  for (let offset = 0; offset < selected.length; offset += 200) {
    const ids = selected.slice(offset, offset + 200), result = await Tools.Chat.listChats({ chat_ids: ids, limit: 200 });
    const remaining = new Set(ids);
    for (const chat of result.chats) { assertChat(chat); if (!remaining.delete(chat.id)) throw new Error("Chat batch returned an unrelated or duplicate identity"); chats.push(chat); }
    for (const chatId of remaining) missingChatIds.push(chatId);
  }
  return {
    chats: chats.sort(
      /** Keeps the host directory's updated-at descending presentation without limiting the bound records. */
      (left, right) => {
        const leftTime = Number(left.updatedAt), rightTime = Number(right.updatedAt);
        assertInteger(leftTime, "chat updated timestamp", 0); assertInteger(rightTime, "chat updated timestamp", 0);
        return rightTime - leftTime;
      },
    ),
    missingChatIds: missingChatIds.sort(),
  };
}

/** Deletes bindings and extraction candidates whose Core conversation or source message no longer exists. */
export async function pruneMissingMemoryChats(
  ownerKey: string,
  repository: Pick<CharacterRepository, "readMemorySettings" | "chatBindings" | "readMemoryJobState" | "writeMemoryJobState">,
): Promise<{ removedChatIds: string[]; removedCandidateIds: string[] }> {
  const { missingChatIds } = await listMemoryChats(ownerKey, repository);
  const removedChatIds: string[] = [];
  for (const chatId of missingChatIds) {
    if ((await repository.chatBindings.deleteChatBinding(chatId)).deleted) removedChatIds.push(chatId);
  }
  const space = await repository.readMemoryJobState(ownerKey);
  const sources = new Map<string, Set<number>>();
  for (const candidate of space.candidates) {
    const timestamps = sources.get(candidate.chatId) ?? new Set<number>();
    timestamps.add(candidate.triggerMessageTimestamp);
    sources.set(candidate.chatId, timestamps);
  }
  const candidateChats = [...sources.keys()];
  const revisions = new Map<string, Map<number, number>>();
  for (let offset = 0; offset < candidateChats.length; offset += 200) {
    const ids = candidateChats.slice(offset, offset + 200);
    const { chats } = await Tools.Chat.listChats({ chat_ids: ids, limit: 200 });
    for (const chat of chats) {
      assertChat(chat);
      const timestamps = sources.get(chat.id);
      if (!timestamps || revisions.has(chat.id)) throw new Error("Unexpected chat in candidate lookup");
      const messages = await readMessages(chat, { timestamps: [...timestamps] });
      revisions.set(chat.id, new Map(messages.map(message => [message.timestamp, message.variantIndex])));
    }
  }
  const removedCandidateIds: string[] = [];
  const survivors = space.candidates.filter(candidate => {
    const orphaned = revisions.get(candidate.chatId)?.get(candidate.triggerMessageTimestamp) !== candidate.triggerVariantIndex;
    if (orphaned) removedCandidateIds.push(candidate.id);
    return !orphaned;
  });
  if (survivors.length !== space.candidates.length) { space.candidates = survivors; await repository.writeMemoryJobState(ownerKey, space); }
  return { removedChatIds, removedCandidateIds };
}

type MessageSelection = { timestamps: number[] } | { through: number; limit: number };

/** Reads selected revisions and verifies the chat stayed unchanged across related reads. */
export async function readMessages(chat: MemoryChat, selection?: MessageSelection): Promise<MemoryChatMessage[]> {
  const chatId = chat.id;
  const keys = selection && "timestamps" in selection ? new Set(selection.timestamps) : undefined;
  const context = selection && "through" in selection ? selection : undefined;
  const order = context ? "desc" : "asc";
  const limit = keys?.size ?? context?.limit ?? Math.max(1, chat.messageCount);
  if (limit === 0) return [];
  if (limit > 2147483647) throw new Error("Chat message count exceeds the host's supported index range");
  const end = limit - 1;
  const result = await Tools.Chat.getMessagesRange(chatId, {
    order, start: 0, end,
    ...(keys && { timestamps: [...keys] }),
    ...(context && { through_timestamp: context.through }),
  });
  if (result.order !== order || result.start !== 0 || result.end !== end || result.limit !== limit) throw new Error("Chat message result does not match the requested source range");
  if (result.chatId !== chatId || !Array.isArray(result.messages)) throw new Error("Chat message result has a different identity or missing records");
  if (result.messages.length > limit || result.messages.length > chat.messageCount) throw new Error("Chat history changed while reading the planned source range");
  const messages: MemoryChatMessage[] = [], timestamps = new Set<number>();
  for (const message of result.messages) {
    assertMemoryChatMessage(message);
    if ((keys && !keys.has(message.timestamp)) || (context && message.timestamp > context.through)) {
      throw new Error("Chat range returned a message outside the requested timestamps");
    }
    if (timestamps.has(message.timestamp)) throw new Error("Chat range returned duplicate selected message revisions");
    timestamps.add(message.timestamp);
    messages.push({ sender: message.sender, content: message.content, timestamp: message.timestamp, variantIndex: message.variantIndex, variantCount: message.variantCount, provider: message.provider, modelName: message.modelName });
  }
  const current = await readChatMetadata(chatId);
  if (current.messageCount !== chat.messageCount || current.updatedAt !== chat.updatedAt) throw new Error("Chat history changed while reading the planned source range");
  return context ? messages.reverse() : messages;
}

/** Ports bounded windows with carried user context, retaining each source reply exactly once. */
export function planWindows(chat: MemoryChat, messages: MemoryChatMessage[], options: MemoryRebuild): MemoryJobWindow[] {
  const size = Math.max(MEMORY_REBUILD_WINDOW_RANGE.min, Math.min(MEMORY_REBUILD_WINDOW_RANGE.max, options.windowMessageCount)), windows: MemoryJobWindow[] = [];
  let source: MemoryChatMessage[] = [], context: MemoryChatMessage[] = [], user: MemoryChatMessage | null = null;
  /** Emits a real source window without counting carried context twice. */
  function emit(): void {
    if (source.length === 0) return;
    windows.push({ chatId: chat.id, chatTitle: chat.title, messages: [...context, ...source], sourceMessageCount: source.length }); source = []; context = [];
  }
  for (const message of messages) {
    if (options.fromInclusive !== null && message.timestamp < options.fromInclusive) continue;
    if (options.toInclusive !== null && message.timestamp > options.toInclusive) continue;
    if (message.content.trim() === "") continue;
    switch (message.sender) {
      case "user": if (source.length >= size - 1) emit(); user = message; source.push(message); break;
      case "ai": case "assistant":
        if (user === null) continue;
        if (source.length >= size) { emit(); context.push(user); } source.push(message); break;
    }
  }
  emit(); return windows;
}
