import type { Chat } from "../../../../types/v200/chat";
import type { Storage } from "../../../../types/v200/storage";
import { isActive, concurrencyLimit, DEFAULT_SETTINGS, MAX_ACTIVE_AGENTS, parseAgent, parseSettings, requireText, type Agent, type AgentSettings, type ParentSnapshot } from "./model.js";

export interface AgentRepository {
  /** Reads the current native children carrying this plugin's task metadata. */
  load(): Promise<Agent[]>;
  /** Updates only the task metadata on the native child chat, serialized with other storage writes. */
  save(agent: Agent): Promise<void>;
  /** Rewrites legacy duplicate lastInput to the deduplicated marker only if still inactive and unchanged; returns true when converged. */
  migrateLegacyLastInput?(chatId: string): Promise<boolean>;
  loadLimit(): Promise<number>;
  saveLimit(limit: number): Promise<void>;
  loadSettings(): Promise<AgentSettings>;
  saveSettings(settings: AgentSettings): Promise<void>;
}

let settings: Promise<Storage.DataStore> | undefined;

/** Stores only user preferences in the host DataStore. */
function preferences(): Promise<Storage.DataStore> {
  return settings ??= Tools.Storage.dataStore.open({ path: ToolPkg.getSpaceDataDir() + "/subagents.preferences.json" });
}

/** Structured JSON marker for "same as task"; a string can never collide with an object value. */
const DEDUP_LAST_INPUT_REF = { taskRef: true };

function isTaskRef(value: unknown): boolean {
  return typeof value === "object" && value !== null && !Array.isArray(value) && (value as Record<string, unknown>).taskRef === true;
}

/** Takes membership exclusively from native chat records, including promotions and deletions. */
function children(entries: Chat.ExtensionEntry[]): Agent[] {
  return entries.filter(entry => entry.parentChatId !== null).map(({ chatId, parentChatId, value }) => {
    const input = { ...(value as Record<string, unknown>) };
    // Restore deduplicated lastInput from task so execute() and UI see identical text.
    if (input.lastInput === undefined || isTaskRef(input.lastInput)) {
      input.lastInput = input.task;
    }
    return parseAgent({ ...input, id: chatId, chatId, parentChatId });
  });
}

/** Serializes every extension write across all Repository instances in this space runtime. */
let storageWriteChain: Promise<unknown> = Promise.resolve();

function enqueueStorageWrite<T>(operation: () => Promise<T>): Promise<T> {
  const run = storageWriteChain.then(operation, operation);
  storageWriteChain = run.catch(() => {});
  return run;
}

function encodeAgentMetadata(agent: Agent): Record<string, unknown> {
  const { id, chatId, parentChatId, result, ...metadata } = agent;
  const receipt = result === null ? null : { outcome: result.outcome, response: null };
  // The initial task prompt can be tens of KB; do not persist an identical second copy in lastInput.
  const persistedLastInput: unknown = metadata.lastInput === metadata.task ? { ...DEDUP_LAST_INPUT_REF } : metadata.lastInput;
  return { ...metadata, lastInput: persistedLastInput, result: receipt };
}

export class Repository implements AgentRepository {
  /** Reads the space-wide admission preference. */
  async loadLimit(): Promise<number> {
    const value = (await (await preferences()).data()).get<number>("concurrency");
    return value === undefined ? MAX_ACTIVE_AGENTS : concurrencyLimit(value);
  }

  /** Commits only the selected preference. */
  async saveLimit(limit: number): Promise<void> {
    await (await preferences()).edit(edit => { edit.set("concurrency", concurrencyLimit(limit)); });
  }

  /** Reads behavior preferences independently of chat history. */
  async loadSettings(): Promise<AgentSettings> {
    const value = (await (await preferences()).data()).get<AgentSettings>("behavior");
    return value === undefined ? { ...DEFAULT_SETTINGS } : parseSettings(value);
  }

  /** Persists the validated preferences with one host edit. */
  async saveSettings(value: AgentSettings): Promise<void> {
    await (await preferences()).edit(edit => { edit.set("behavior", parseSettings(value)); });
  }

  /** Pure read of the initial owner-scoped projection; never schedules writes itself. */
  async load(): Promise<Agent[]> {
    for await (const entries of Tools.Chat.watchExtensions({})) return children(entries);
    throw new Error("Chat extension observation ended before initialization");
  }

  /** Writes no transcript, parent index or duplicate chat identifiers. */
  async save(agent: Agent): Promise<void> {
    const value = encodeAgentMetadata(agent);
    const chatId = agent.chatId;
    await enqueueStorageWrite(() => Tools.Chat.writeExtension({ kind: "chat", chatId }, value));
  }

  /** Re-reads inside the write queue so concurrent saves can never be overwritten by stale snapshots. */
  async migrateLegacyLastInput(chatId: string): Promise<boolean> {
    requireText(chatId, "chatId");
    return enqueueStorageWrite(async () => {
      const { extension } = await Tools.Chat.readExtension({ kind: "chat", chatId });
      if (extension === null) return true;
      if (isActive(extension.status)) return false;
      const storedLastInput = extension.lastInput;
      if (isTaskRef(storedLastInput)) return true;
      if (typeof storedLastInput !== "string" || storedLastInput !== extension.task) return true;
      // Touch only lastInput; keep status, runNumber, receipt, timestamps and every other field intact.
      await Tools.Chat.writeExtension({ kind: "chat", chatId }, { ...extension, lastInput: { ...DEDUP_LAST_INPUT_REF } });
      return true;
    });
  }
}

/** Detaches the native watch on disposal even while its next pull is pending. */
export async function* watchParent(parentChatId: string, signal: AbortSignal): AsyncGenerator<ParentSnapshot> {
  requireText(parentChatId, "parentChatId");
  const stream = Tools.Chat.watchExtensions({ parentChatId })[Symbol.asyncIterator]();
  /** Releases the pending native pull on cancellation, including close failures. */
  const stop = () => { void stream.return?.().catch(error => console.error("[subagents]", error)); };
  signal.addEventListener("abort", stop);
  try {
    while (!signal.aborted) {
      const event = await stream.next();
      if (event.done || signal.aborted) return;
      const agents = children(event.value);
      if (agents.some(agent => agent.parentChatId !== parentChatId)) throw new Error("Subagent parent identity mismatch");
      yield { schemaVersion: 1, agents };
    }
  } finally {
    signal.removeEventListener("abort", stop);
    await stream.return?.();
  }
}

/** Retains task controls only while the selected chat belongs to this parent. */
export async function* watchAgent(parentChatId: string, agentId: string, signal: AbortSignal): AsyncGenerator<Agent> {
  for await (const snapshot of watchParent(parentChatId, signal)) {
    const agent = snapshot.agents.find(agent => agent.id === agentId);
    if (!agent) throw new Error("Subagent detail identity mismatch");
    yield agent;
  }
}
