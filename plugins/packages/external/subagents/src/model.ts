import type { Chat } from "../../../../types/v200/chat.js";
import type { MessageSendOutcome } from "../../../../types/v200/results.js";

export const PACKAGE_ID = "com.operit.subagents";
export const CHANNEL = "subagents.control";
export const SCHEMA_VERSION = 1;
export const DEFAULT_WAIT_MS = 30_000;
export const MAX_ACTIVE_AGENTS = 64;

/** Describes the shared admission limit and the currently reserved execution slots. */
export interface Capacity { limit: number; active: number; available: number }

export interface ModelChoice { providerId: string; modelId: string }
export interface AgentSettings { messages?: boolean; history?: boolean; context?: boolean; memory?: boolean; models?: boolean; defaultWaitMs: number; allowNested: boolean; expandPanel: boolean }
export const DEFAULT_SETTINGS: AgentSettings = { defaultWaitMs: DEFAULT_WAIT_MS, allowNested: true, expandPanel: false };

/** Validates all user-configurable execution and display preferences. */
export function parseSettings(value: unknown): AgentSettings {
  if (value === null || typeof value !== "object" || Array.isArray(value)) throw new Error("Invalid subagent settings");
  const input = value as Record<string, unknown>;
  if (!Number.isSafeInteger(input.defaultWaitMs) || (input.defaultWaitMs as number) < 1000 || (input.defaultWaitMs as number) > 30000 || typeof input.allowNested !== "boolean" || typeof input.expandPanel !== "boolean") throw new Error("Invalid subagent settings");
  const flags = ["messages", "history", "context", "memory", "models"] as const;
  const extra: Partial<AgentSettings> = {};
  for (const key of flags) {
    if (input[key] === undefined) continue;
    if (typeof input[key] !== "boolean") throw new Error("Invalid " + key);
    extra[key] = input[key] === true;
  }
  return { ...extra, defaultWaitMs: input.defaultWaitMs as number, allowNested: input.allowNested, expandPanel: input.expandPanel };
}

/** Rejects invalid concurrency settings before they reach storage or admission. */
export function concurrencyLimit(value: unknown): number {
  if (!Number.isSafeInteger(value) || (value as number) < 1 || (value as number) > MAX_ACTIVE_AGENTS) throw new Error("Concurrency limit must be an integer from 1 to " + MAX_ACTIVE_AGENTS);
  return value as number;
}

export type AgentStatus = "starting" | "running" | "completed" | "cancelled" | "failed" | "closing" | "closed" | "interrupted";

/** Keeps the exact native outcome while excluding host result methods from durable records. */
export interface Receipt {
  response: string | null;
  outcome: MessageSendOutcome;
}

/** Describes one agent's latest turn without duplicating its potentially large streamed parts. */
export interface AgentSummary {
  schemaVersion: 1;
  id: string;
  parentChatId: string;
  chatId: string;
  name: string;
  task: string;
  managedStatus?: AgentStatus;
  nativeRound?: number;
  nativeReply?: string;
  teamInputs?: Record<string,string>;
  parentInputs?: number[];
  teamSource?: string;
  fromAgent?: boolean;
  modelChoice?: ModelChoice | null;
  participantId: string | null;
  status: AgentStatus;
  recoveryFence?: boolean;
  diagnostics?: Array<"terminal_capacity_exhausted">;
  runNumber: number;
  lastInput: string;
  createdAt: number;
  updatedAt: number;
  error: string | null;
  result: Receipt | null;
}

/** Chat history and live parts remain exclusively in the native conversation. */
export type Agent = AgentSummary;

/** Publishes only the children belonging to one exact originating conversation. */
export interface ParentSnapshot {
  schemaVersion: 1;
  agents: AgentSummary[];
}

/** Reports the observed turns; timeout belongs to this wait, never to the agents themselves. */
export interface WaitResult {
  timed_out: boolean;
  agents: AgentSummary[];
}

export interface TerminalCleanupResult { closed: string[]; retained: string[] }

export type Request =
  | { action: "spawn"; modelChoice?: ModelChoice | null; parentChatId: string; task: string; name: string; participantId: string | null }
  | { action: "list"; parentChatId: string }
  | { action: "wait"; parentChatId: string; agentIds: string[]; timeoutMs: number }
  | { action: "send"; teamSource?: string; fromAgent?: boolean; parentChatId: string; agentId: string; message: string; interrupt: boolean }
  | { action: "close" | "close_if_completed" | "release_idle_terminals"; parentChatId: string; agentId: string };

export type Response = AgentSummary | ParentSnapshot | WaitResult | TerminalCleanupResult;

/** Requires authored nonblank text without silently converting or replacing invalid input. */
export function requireText(value: unknown, label: string): string {
  if (typeof value !== "string" || value.trim() === "") throw new Error(label + " must be nonblank text");
  return value;
}

/** Formats an actual thrown value for the task record and diagnostics. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Derives diagnostics only from the actual committed revision, never assistant prose. */
export function diagnostics(parts: Chat.MessagePart[]): AgentSummary["diagnostics"] {
  const exhausted = parts.some(part =>
    part.kind === "tool_result" && part.attributes.status === "error" &&
    (part.toolName === "super_admin:bash" || part.toolName === "super_admin:zsh" ||
      part.toolName === "super_admin:shell" || part.toolName === "super_admin:powershell" ||
      part.toolName === "create_terminal_session") &&
    /^<error>Host service capacity exhausted: [^<]+<\/error>$/.test(part.content.trim())
  );
  return exhausted ? ["terminal_capacity_exhausted"] : undefined;
}

/** Separates terminal task states from execution and cancellation still in progress. */
export function isActive(status: AgentStatus): boolean {
  return status === "starting" || status === "running" || status === "closing";
}

/** Validates durable records before they can drive controls or be displayed as execution state. */
export function parseAgent(value: unknown): Agent {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error("Invalid subagent record");
  const agent = value as Agent;
  if (agent.schemaVersion !== SCHEMA_VERSION) throw new Error("Unsupported subagent schema version");
  if (agent.recoveryFence !== undefined && typeof agent.recoveryFence !== "boolean") throw new Error("Invalid recovery fence");
  for (const field of ["id", "parentChatId", "chatId", "name", "task", "lastInput"] as const) requireText(agent[field], field);
  const statuses: AgentStatus[] = ["starting", "running", "completed", "cancelled", "failed", "closing", "closed", "interrupted"];
  if (statuses.indexOf(agent.status) === -1) throw new Error("Invalid subagent status");
  if (!Number.isSafeInteger(agent.runNumber) || agent.runNumber < 1) throw new Error("Invalid subagent turn number");
  if (!Number.isFinite(agent.createdAt) || !Number.isFinite(agent.updatedAt)) throw new Error("Invalid subagent timestamps");
  if (agent.participantId !== null) requireText(agent.participantId, "participantId");
  if (agent.error !== null && typeof agent.error !== "string") throw new Error("Invalid subagent error");
  if (agent.result !== null) {
    if (typeof agent.result !== "object" || agent.result.outcome === null || typeof agent.result.outcome !== "object") throw new Error("Invalid subagent receipt");
    if (agent.result.response !== null && typeof agent.result.response !== "string") throw new Error("Invalid subagent response");
    const outcome = agent.result.outcome;
    if (outcome.type !== "committed" && outcome.type !== "not_persisted" && outcome.type !== "blocked" && outcome.type !== "consumed") throw new Error("Invalid subagent outcome");
    if ((outcome.type === "committed" || outcome.type === "not_persisted") && outcome.status !== "completed" && outcome.status !== "cancelled") throw new Error("Invalid native turn status");
  }
  return agent;
}
