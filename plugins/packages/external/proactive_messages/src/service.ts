import type { Storage } from "../../../../types/v200/storage";
import type { ChatScheduledMessage } from "../../../../types/v200/results";
import { defaultRule, hits, MAX_PENDING, nextOccurrence, pending, startIdle, validateRule, validateState, type Job, type Rule, type State } from "./model";

export interface Snapshot { state: State; foreground: boolean; chats: { id: string; title: string }[] }
type RuntimeState = Omit<State, "rules"> & { rules: Map<string, Rule> };
let state: RuntimeState | null = null;
let store: Storage.DataStore | null = null;
let foreground = false;
let queue: Promise<unknown> = Promise.resolve();
let storageFailure: Error | null = null;
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value));
const errorText = (error: unknown): string => error instanceof Error ? error.message : String(error);

/** All UI, lifecycle and clock operations share the main runtime owner. */
function serial<T>(action: () => Promise<T>): Promise<T> {
  const result = queue.then(action);
  queue = result.catch(error => { console.error("[proactive messages]", errorText(error)); });
  return result;
}
/** Owns a mutable state copy while keeping the DataStore's immutable snapshot untouched. */
async function open(): Promise<RuntimeState> {
  if (storageFailure) throw storageFailure;
  if (state) return state;
  store = await Tools.Storage.dataStore.open({ path: `${ToolPkg.getLocalDataDir()}/proactive-messages.preferences.json` });
  const saved = (await store.data()).get<unknown>("state");
  const loaded: State = saved === undefined ? { version: 2, generationVersion: 2, rules: [], jobs: [] } : clone(validateState(saved));
  if (loaded.generationVersion !== 2) {
    // Retire every old text-only appointment before enabling contextual generation.
    for (const receipt of (await Tools.Chat.listScheduledMessages()).messages) {
      if (["scheduled", "preparing"].includes(receipt.status)) await Tools.Chat.cancelScheduledMessage(receipt.id);
    }
    for (const job of loaded.jobs) if (pending(job) || job.dueAt > Date.now()) job.status = "cancelled";
    for (const rule of loaded.rules) rule.nextAt = 0;
    loaded.generationVersion = 2;
  }
  state = { ...loaded, rules: new Map(loaded.rules.map(rule => [rule.chatId, rule])) };
  let changed = !saved || (saved as State).version !== 2 || (saved as State).generationVersion !== 2;
  for (const job of state.jobs) {
    // Accepted scheduling is recovered from the host-owned receipt after interruption.
    if (job.status === "delivering") { job.status = "scheduling"; changed = true; }
  }
  if (changed) await persist();
  return state;
}
/** Commits rule and job changes together before external side effects. */
async function persist(): Promise<void> {
  if (storageFailure) throw storageFailure;
  if (!store || !state) throw new Error("主动消息存储未打开");
  try { await store.edit(preferences => { preferences.set("state", storedState()); }); }
  catch (error) {
    storageFailure = new Error(`主动消息存储失败，已停止本次运行中的发送：${errorText(error)}`);
    throw storageFailure;
  }
}
/** Returns the state owned by the serialized service. */
function liveState(): RuntimeState { if (!state) throw new Error("主动消息未初始化"); return state; }
/** Looks up the owning rule even while a cancellation is in progress. */
function ruleFor(job: Job): Rule | undefined { return liveState().rules.get(job.chatId); }
/** Keeps the array format at the storage and UI boundaries. */
function storedState(): State {
  const current = liveState();
  return { ...current, rules: Array.from(current.rules.values()) };
}
/** Indexes the host receipts once per reconciliation or cancellation. */
async function receiptsById(): Promise<Map<string, ChatScheduledMessage>> {
  return new Map((await Tools.Chat.listScheduledMessages()).messages.map(receipt => [receipt.id, receipt]));
}
/** Counts unresolved requests and future checks already drawn by the plugin. */
function planned(job: Job): boolean { return pending(job) || ((job.status === "skipped" || job.status === "failed") && job.dueAt > Date.now()); }

/** Counts an unanswered message only when the host confirms a new delivery in this idle period. */
function applyReceipt(job: Job, receipt: ChatScheduledMessage): void {
  const rule = ruleFor(job);
  if (pending(job) && receipt.status === "delivered" && rule?.enabled && rule.mode === "idle" && job.idleSince === rule.idleSince) {
    rule.unanswered++;
    if (rule.unanswered >= rule.maxUnanswered) rule.nextAt = 0;
  }
  job.status = receipt.status as Job["status"];
  job.text = receipt.text;
  job.error = receipt.error || "";
  job.notificationAttempted = receipt.notificationAttempted;
  job.notificationRegistered = receipt.notificationRegistered;
  job.notificationError = receipt.notificationError;
}

/** Keeps the job pending when the host could not confirm cancellation. */
async function cancelJob(job: Job): Promise<void> {
  if (["preparing", "scheduled", "scheduling"].includes(job.status)) {
    try { await Tools.Chat.cancelScheduledMessage(job.id); }
    catch (error) { job.error = `预约撤销失败，稍后重试：${errorText(error)}`; await persist(); throw error; }
  }
  job.status = "cancelled";
  job.error = "";
  await persist();
}
/** Preserves deliveries that completed just before a reply or a rule change. */
async function cancelChat(chatId: string): Promise<void> {
  const jobs = liveState().jobs.filter(job => job.chatId === chatId && planned(job));
  if (!jobs.length) return;
  const receipts = await receiptsById();
  for (const job of jobs) {
    const receipt = receipts.get(job.id);
    if (receipt && pending(job)) {
      applyReceipt(job, receipt);
      if (!pending(job)) { await persist(); continue; }
    }
    await cancelJob(job);
  }
}

/** Persists the new idle period before revoking the old one, including across a failed cancellation. */
async function restartIdle(rule: Rule, timestamp: number): Promise<void> {
  if (timestamp <= rule.idleSince) return;
  startIdle(rule, timestamp);
  await persist();
  await cancelChat(rule.chatId);
}
/** Handles persisted user turns without starting generation during the conversation. */
export function userMessage(chatId: string, timestamp: number): Promise<void> {
  return serial(async () => {
    const rule = (await open()).rules.get(chatId);
    if (rule?.enabled && rule.mode === "idle") await restartIdle(rule, timestamp);
  });
}
/** Submits a prepared instruction once and reconciles a lost response by its durable identity. */
async function schedule(job: Job, previous: Job[]): Promise<void> {
  if (!foreground) return;
  if (job.dueAt <= Date.now() + 1000) {
    job.status = "skipped";
    job.error = "准备或恢复时已错过预约时间";
    await persist();
    return;
  }
  if (job.instruction === undefined) {
    const rule = ruleFor(job);
    if (!rule) throw new Error("主动消息规则已不存在");

    job.instruction = `${rule.prompt}\n避免重复以下已准备内容：\n${previous.filter(item => item.dueAt < job.dueAt && item.text && pending(item)).map(item => item.text).join("\n")}`;
  }
  job.status = "scheduling";
  await persist();
  try {
    const receipt = await Tools.Chat.scheduleMessage({ id: job.id, chatId: job.chatId, title: job.title || "Operit", text: "", generation: { instruction: job.instruction }, timestamp: job.dueAt });
    applyReceipt(job, receipt.message);
  } catch (error) {
    job.error = errorText(error);
    // Confirm acceptance after a lost response before deciding that preparation failed.
    try {
      const receipt = (await receiptsById()).get(job.id);
      if (receipt) applyReceipt(job, receipt);
      else job.status = "failed";
    } catch { /* Retain scheduling until the host can confirm acceptance. */ }
  }
  await persist();
}
/** Binds each idle appointment to the user turn that authorized its timing. */
function newJob(rule: Rule, dueAt: number): Job {
  return { id: `${rule.chatId}:${dueAt}:${Math.random().toString(36).slice(2, 10)}`, chatId: rule.chatId, title: rule.title,
    dueAt, text: "", status: "ready", error: "", ...(rule.mode === "idle" ? { idleSince: rule.idleSince } : {}) };
}
/** Polls only outstanding appointments and keeps unchanged receipts out of the data store. */
async function reconcile(jobs: Job[]): Promise<void> {
  if (!jobs.length) return;
  const receipts = await receiptsById();
  let changed = false;
  for (const job of jobs) {
    const rule = ruleFor(job);
    if (!rule?.enabled || (rule.mode === "idle" && job.idleSince !== rule.idleSince)) { await cancelJob(job); continue; }
    const receipt = receipts.get(job.id);
    if (!receipt) {
      if (job.status === "scheduling" || job.status === "preparing") { job.status = "ready"; changed = true; }
      continue;
    }
    if (job.status === receipt.status && job.text === receipt.text && job.error === (receipt.error || "") &&
        job.notificationAttempted === receipt.notificationAttempted && job.notificationRegistered === receipt.notificationRegistered &&
        job.notificationError === receipt.notificationError) continue;
    applyReceipt(job, receipt);
    changed = true;
    // Only interval rules retain their original appointment after a context change.
    if (job.status === "invalidated" && rule.mode === "interval" && job.dueAt > Date.now() + 1000) {
      liveState().jobs.push(newJob(rule, job.dueAt));
    }
  }
  if (changed) { prune(liveState()); await persist(); }
}

/** Drops old outcomes in one pass while preserving every future check and pending request. */
function prune(current: RuntimeState): void {
  if (current.jobs.length <= 80) return;
  let history = 0;
  current.jobs = current.jobs.reverse().filter(job => planned(job) || ++history <= 80).reverse();
}

/** Groups active checks once, including interrupted requests that still need submission. */
async function fill(current: RuntimeState): Promise<void> {
  const byChat = new Map<string, Job[]>();
  let total = 0;
  for (const job of current.jobs) {
    if (!planned(job)) continue;
    const group = byChat.get(job.chatId);
    if (group) group.push(job);
    else byChat.set(job.chatId, [job]);
    total++;
  }
  for (const rule of current.rules.values()) {
    if (!rule.enabled || !foreground) continue;
    const jobs = byChat.get(rule.chatId) ?? [];
    const idle = rule.mode === "idle";
    const interrupted = jobs.filter(job => job.status === "ready");
    if (idle && !interrupted.length && (jobs.length || rule.unanswered >= rule.maxUnanswered || (!rule.prepareEarly && Date.now() < rule.nextAt))) continue;
    if (idle && (await Tools.Chat.agentStatus(rule.chatId)).isProcessing) continue;
    for (const job of interrupted) await schedule(job, jobs);
    const count = idle ? 1 : rule.prepareCount;
    while (foreground && jobs.length < count && total < MAX_PENDING) {
      const now = Date.now();
      const checkAt = idle ? Math.max(rule.nextAt, now) : nextOccurrence(rule, Math.max(rule.nextAt, now));
      if (checkAt - now > 30 * 86400000) break;
      const hit = hits(rule.probability);
      // The host needs a future timestamp even when preparation starts after the idle check.
      const dueAt = idle && hit ? Math.max(checkAt, now + 60000) : checkAt;
      rule.nextAt = idle ? nextOccurrence(rule, dueAt) : dueAt;
      const job = newJob(rule, dueAt);
      if (!hit) job.status = "skipped";
      jobs.push(job);
      current.jobs.push(job);
      total++;
      prune(current);
      if (!hit) { await persist(); continue; }
      await schedule(job, jobs);
      if (["failed", "scheduling"].includes(job.status)) break;
    }
  }
}
/** Waiting for a user or a deadline requires no host reads or storage writes. */
async function work(prepare: boolean): Promise<void> {
  const current = await open();
  await reconcile(current.jobs.filter(pending));
  if (prepare && foreground) await fill(current);
}
/** Runs one serialized clock pass. */
export function tick(): Promise<void> { return serial(() => work(foreground)); }
/** Lifecycle flags update immediately even when a model call still holds the owner queue. */
export function setForeground(value: boolean): Promise<void> {
  foreground = value;
  return value ? tick() : Promise.resolve();
}
/** Detaches settings and receipts before sending them to the UI. */
export function snapshot(includeChats = true): Promise<Snapshot> {
  return serial(async () => {
    await open();
    const chats = includeChats ? (await Tools.Chat.listAll()).chats.map(chat => ({ id: chat.id, title: chat.title })) : [];
    return { state: clone(storedState()), foreground, chats };
  });
}
/** Activates the saved schedule only after withdrawing the previous one. */
export function saveRule(input: Rule): Promise<Snapshot> {
  const rule = validateRule(input);
  return serial(async () => {
    const current = await open();
    if (!(await Tools.Chat.listChats({ chat_ids: [rule.chatId] })).chats.length) throw new Error("该对话已不存在");
    if (!current.rules.has(rule.chatId) && current.rules.size >= 8) throw new Error("最多可配置 8 个对话");
    const stored = { ...rule, enabled: false };
    current.rules.set(rule.chatId, stored);
    await persist();
    await cancelChat(rule.chatId);
    stored.enabled = rule.enabled;
    if (stored.enabled && stored.mode === "idle") startIdle(stored, Date.now());
    await persist();
    await work(true);
    return { state: clone(storedState()), foreground, chats: [] };
  });
}
/** Retires a rule before cancelling its outstanding appointments. */
export function removeRule(chatId: string): Promise<void> {
  return serial(async () => {
    const current = await open();
    current.rules.delete(chatId);
    await persist();
    await cancelChat(chatId);
  });
}
/** Runs a manual check with the same trigger conditions as a clock tick. */
export function prepare(): Promise<void> { return tick(); }
/** Prevents further foreground work during shutdown. */
export function stop(): void { foreground = false; }
export { defaultRule };
