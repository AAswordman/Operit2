import { AgentManager, type ChatPort, type Clock } from "./manager.js";
import { CHANNEL, requireText, type Request, type Response } from "./model.js";
import { Repository } from "./storage.js";

let manager: AgentManager | null = null;

const CHARACTER_SELECTION_NAMESPACE = "com.operit.character_cards";

/** Binds platform-independent execution exclusively through the current host Chat SDK. */
const chat: ChatPort = {
  /** Creates a persisted child without changing the visible parent chat. */
  async create(parentChatId, modelBinding) {
    if (modelBinding === null) {
      return (await Tools.Chat.createNew({ setAsCurrentChat: false, sourceChatId: parentChatId, parentChatId })).chatId;
    }
    return (await Tools.Chat.createNew({
      setAsCurrentChat: false, sourceChatId: parentChatId, parentChatId,
      modelBinding,
      input: { [CHARACTER_SELECTION_NAMESPACE]: { version: 1, selection: "model:chat" } },
    })).chatId;
  },
  /** Native chat owns generation, persistence and the displayed transcript. */
  send(request) { return Tools.Chat.sendMessage(request); },
  /** Accepts evidence only from the exact revision committed by this native turn. */
  async revision(chatId, timestamp, variant) {
    const result = await Tools.Chat.getMessageRevision(chatId, { messageTimestamp: timestamp, variantIndex: variant });
    const [message] = result.messages;
    if (result.chatId !== chatId || result.messages.length !== 1 || message.timestamp !== timestamp ||
        message.variantIndex !== variant || !Array.isArray(message.parts)) throw new Error("Invalid committed chat revision");
    return { ...message, parts: message.parts };
  },
  /** Uses authenticated package ownership for native cancellation. */
  cancel(chatId) { return Tools.Chat.cancel(chatId); },
  async closeIdleTerminal(sessionId, sessionName) {
    const result = await Tools.System.terminal.closeIfIdle(sessionId, sessionName);
    if (result.sessionId !== sessionId || result.success !== true) throw new Error("Terminal close was not confirmed");
  },
  /** Reads the structured processing flag without using the visible chat selection. */
  async isProcessing(chatId) {
    const result = await Tools.Chat.agentStatus(chatId);
    if (result.chatId !== chatId || typeof result.isProcessing !== "boolean") throw new Error("Invalid native chat processing result");
    return result.isProcessing;
  },
};

const clock: Clock = {
  /** Reads the host-backed JavaScript date clock. */
  now() { return Date.now(); },
  /** Returns the exact timer cleanup used by the manager's wait subscription. */
  schedule(callback, milliseconds) {
    const timer = setTimeout(callback, milliseconds);
    return () => { clearTimeout(timer); };
  },
  /** Allows native admission and cancellation callbacks to advance independently. */
  delay(milliseconds) { return new Promise<void>(resolve => { setTimeout(resolve, milliseconds); }); },
};

/** Constructs the retained owner lazily; registration does not open storage or start agents. */
function owner(): AgentManager {
  if (manager === null) manager = new AgentManager(new Repository(), chat, clock, error => { console.error("[subagents]", error); });
  return manager;
}

/** Validates the exact discriminated IPC request before entering the shared manager. */
export function decodeRequest(value: unknown): Request {
  if (value === null || typeof value !== "object" || Array.isArray(value)) throw new Error("Subagent request must be an object");
  const input = value as Record<string, unknown>;
  const parentChatId = requireText(input.parentChatId, "parentChatId");
  switch (input.action) {
    case "list": return { action: "list", parentChatId };
    case "spawn": {
      const participantId = input.participantId === null ? null : requireText(input.participantId, "participantId");
      const providerId = input.providerId === undefined || input.providerId === null ? null : requireText(input.providerId, "providerId");
      const modelId = input.modelId === undefined || input.modelId === null ? null : requireText(input.modelId, "modelId");
      if ((providerId === null) !== (modelId === null)) throw new Error("providerId and modelId must be provided together");
      const task = requireText(input.task, "task"), name = requireText(input.name, "name");
      return providerId === null || modelId === null
        ? { action: "spawn", parentChatId, task, name, participantId }
        : { action: "spawn", parentChatId, task, name, participantId, providerId, modelId };
    }
    case "wait": {
      if (!Array.isArray(input.agentIds) || !input.agentIds.every(id => typeof id === "string")) throw new Error("agentIds must be a string array");
      if (typeof input.timeoutMs !== "number") throw new Error("timeoutMs must be a number");
      return { action: "wait", parentChatId, agentIds: input.agentIds, timeoutMs: input.timeoutMs };
    }
    case "send": {
      if (typeof input.interrupt !== "boolean") throw new Error("interrupt must be boolean");
      return { action: "send", parentChatId, agentId: requireText(input.agentId, "agentId"), message: requireText(input.message, "message"), interrupt: input.interrupt };
    }
    case "close":
    case "close_if_completed":
    case "release_idle_terminals": return { action: input.action, parentChatId, agentId: requireText(input.agentId, "agentId") };
    default: throw new Error("Unknown subagent operation");
  }
}

/** Receives all tools and UI actions in the same package main runtime. */
export async function receive(value: unknown): Promise<Response> {
  return owner().request(decodeRequest(value));
}

/** Handles settings and occupancy in the same retained owner as execution admission. */
export async function capacityRequest(value: unknown) {
  if (value === null || typeof value !== "object" || Array.isArray(value)) throw new Error("Invalid capacity request");
  const input = value as Record<string, unknown>;
  if (input.action === "get") return owner().capacity();
  if (input.action === "set") return owner().setLimit(input.limit);
  if (input.action === "get_settings") return owner().getSettings();
  if (input.action === "set_settings") return owner().setSettings(input.settings);
  throw new Error("Unknown capacity operation");
}

/** Declares handlers during module evaluation so targeted main-runtime IPC can initialize the service. */
export function registerService(): void {
  ToolPkg.ipc.on<unknown, Response>(CHANNEL, receive);
  ToolPkg.ipc.on("subagents.capacity", capacityRequest);
}
