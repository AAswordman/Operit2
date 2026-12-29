export interface Rule {
  chatId: string; title: string; enabled: boolean;
  mode: "idle" | "interval"; idleMinutes: number; maxUnanswered: number; prepareEarly: boolean;
  intervalMinutes: number; randomMinutes: number; probability: number;
  prepareCount: number; prompt: string;
  idleSince: number; unanswered: number; nextAt: number;
}
export type JobStatus = "preparing" | "ready" | "scheduling" | "scheduled" | "delivering" | "delivered" | "skipped" | "failed" | "cancelled" | "invalidated";
export interface Job {
  id: string; chatId: string; title: string; dueAt: number; text: string;
  status: JobStatus; error: string;
  idleSince?: number;
  instruction?: string;
  notificationAttempted?: boolean;
  notificationRegistered?: boolean;
  notificationError?: string | null;
}
export interface State { version: 2; generationVersion?: 2; rules: Rule[]; jobs: Job[] }
export const MAX_PENDING = 32;
export const DEFAULT_PROMPT = "根据最近的对话，自然地向用户发起一次简短交流，可以关心近况、延续话题或分享一个想法。不要假装用户刚刚发送了消息，不要解释定时机制，不要编造当前发生的事情。只输出要发送的消息正文。";
const idleDefaults = { idleMinutes: 60, maxUnanswered: 1, prepareEarly: false, idleSince: 0, unanswered: 0 };

/** Starts new chats with a single contact per period of inactivity. */
export function defaultRule(chatId: string, title: string): Rule {
  return { chatId, title, enabled: false, mode: "idle", ...idleDefaults, intervalMinutes: 60, randomMinutes: 0,
    probability: 50, prepareCount: 4, prompt: DEFAULT_PROMPT, nextAt: 0 };
}
/** Checks editable settings and leaves the runtime counters to the service. */
export function validateRule(rule: Rule): Rule {
  if (!rule || typeof rule.chatId !== "string" || !rule.chatId.trim() || typeof rule.title !== "string" ||
      typeof rule.enabled !== "boolean" || typeof rule.prompt !== "string" || !rule.prompt.trim() || rule.prompt.length > 8000)
    throw new Error("请选择对话并填写主动消息提示词（最多 8000 字）");
  if ((rule.mode !== "idle" && rule.mode !== "interval") || typeof rule.prepareEarly !== "boolean") throw new Error("主动消息触发方式错误");
  for (const [name, value, min, max] of [
    ["空闲时长", rule.idleMinutes, 1, 10080], ["未回复时的消息上限", rule.maxUnanswered, 1, 8],
    ["检查间隔", rule.intervalMinutes, 1, 10080], ["随机追加间隔", rule.randomMinutes, 0, 10080],
    ["触发概率", rule.probability, 0, 100], ["预备检查次数", rule.prepareCount, 1, 8],
  ] as const) {
    if (!Number.isInteger(value) || value < min || value > max) throw new Error(`${name}须为 ${min}～${max} 的整数`);
  }
  return { ...rule, idleSince: 0, unanswered: 0, nextAt: 0 };
}
/** Each occurrence uses a fresh independent delay, followed by its own probability draw. */
export function nextOccurrence(rule: Rule, after: number, random: () => number = Math.random, minutes = rule.intervalMinutes): number {
  return after + minutes * 60000 + Math.floor(random() * (rule.randomMinutes * 60000 + 1));
}
/** Sets the first check relative to activation or the newest persisted user turn. */
export function startIdle(rule: Rule, timestamp: number): void {
  rule.idleSince = timestamp;
  rule.unanswered = 0;
  rule.nextAt = nextOccurrence(rule, timestamp, Math.random, rule.idleMinutes);
}
/** Draws the trigger probability exactly once for a check. */
export function hits(probability: number, random: () => number = Math.random): boolean {
  return probability === 100 || (probability > 0 && random() * 100 < probability);
}
/** Identifies jobs which still require a host receipt or preparation. */
export function pending(job: Job): boolean {
  return ["preparing", "ready", "scheduling", "scheduled", "delivering"].includes(job.status);
}
/** Migrates the original interval rules without changing their existing appointments. */
export function validateState(value: unknown): State {
  const saved = value as Omit<State, "version"> & { version: number };
  if (!saved || (saved.version !== 1 && saved.version !== 2) || !Array.isArray(saved.rules) || !Array.isArray(saved.jobs)) throw new Error("主动消息存储格式错误");
  const state: State = { ...saved, version: 2, rules: saved.version === 1
    ? saved.rules.map(rule => ({ ...rule, mode: "interval", ...idleDefaults })) : saved.rules };
  const chats = new Set<string>(), ids = new Set<string>();
  for (const rule of state.rules) {
    validateRule(rule);
    if (chats.has(rule.chatId) || !Number.isSafeInteger(rule.nextAt) || rule.nextAt < 0 ||
        !Number.isSafeInteger(rule.idleSince) || rule.idleSince < 0 || !Number.isInteger(rule.unanswered) ||
        rule.unanswered < 0 || rule.unanswered > rule.maxUnanswered) throw new Error("主动消息规则损坏");
    chats.add(rule.chatId);
  }
  if (state.generationVersion !== undefined && state.generationVersion !== 2) throw new Error("主动消息生成版本错误");
  const statuses: JobStatus[] = ["preparing", "ready", "scheduling", "scheduled", "delivering", "delivered", "skipped", "failed", "cancelled", "invalidated"];
  for (const job of state.jobs) {
    if (!job || typeof job.id !== "string" || !job.id || ids.has(job.id) || typeof job.chatId !== "string" || !job.chatId ||
        typeof job.title !== "string" || typeof job.text !== "string" || typeof job.error !== "string" ||
        !statuses.includes(job.status) || !Number.isSafeInteger(job.dueAt) || job.dueAt <= 0 ||
        (job.idleSince !== undefined && (!Number.isSafeInteger(job.idleSince) || job.idleSince < 0)) ||
        (job.instruction !== undefined && (typeof job.instruction !== "string" || !job.instruction.trim()))) throw new Error("主动消息发送计划损坏");
    ids.add(job.id);
  }
  if (state.jobs.filter(pending).length > MAX_PENDING) throw new Error("待发送消息数量超过上限");
  return state;
}
