import type { Chat } from "../../../../types/v200/chat";
import type { Storage } from "../../../../types/v200/storage";
import { concurrencyLimit, DEFAULT_ACTIVE_AGENTS, DEFAULT_SETTINGS, parseAgent, parseSettings, requireText, type Agent, type AgentSettings, type ParentSnapshot } from "./model.js";

export interface AgentRepository {
  /** Reads the current native children carrying this plugin's task metadata. */
  load(): Promise<Agent[]>;
  /** Updates only the task metadata on the native child chat. */
  save(agent: Agent): Promise<void>;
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

/** Takes membership exclusively from native chat records, including promotions and deletions. */
function children(entries: Chat.ExtensionEntry[]): Agent[] {
  return entries.filter(entry => entry.parentChatId !== null).map(({ chatId, parentChatId, value }) =>
    parseAgent({ ...value, id: chatId, chatId, parentChatId }));
}

export class Repository implements AgentRepository {
  /** Reads the space-wide admission preference. */
  async loadLimit(): Promise<number> {
    const value = (await (await preferences()).data()).get<number>("concurrency");
    return value === undefined ? DEFAULT_ACTIVE_AGENTS : concurrencyLimit(value);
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

  /** Reads the initial owner-scoped projection and detaches immediately. */
  async load(): Promise<Agent[]> {
    for await (const entries of Tools.Chat.watchExtensions({})) return children(entries);
    throw new Error("Chat extension observation ended before initialization");
  }

  /** Writes no transcript, parent index or duplicate chat identifiers. */
  async save(agent: Agent): Promise<void> {
    const { id, chatId, parentChatId, result, ...metadata } = agent;
    const receipt = result === null ? null : { outcome: result.outcome, response: null };
    await Tools.Chat.writeExtension({ kind: "chat", chatId }, { ...metadata, result: receipt });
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
