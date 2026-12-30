import { text as label } from "./lang.js";
import { modeForChat } from "./mode.js";
import { identifier } from "./settings.js";

type Request = Parameters<typeof Tools.Chat.sendMessage>[0];
interface Batch {
  runtime: Request["runtime"];
  notifyReply: boolean;
  participantId: string;
  userMessageTimestamp?: number;
  timer: number;
  deadline: number;
  count: number;
  size: number;
}
interface Delivery { cancelled: boolean; completion: Promise<void> }
const MAX_BATCH_WAIT_MS = 15000;
const MAX_BATCH_MESSAGES = 20;
const MAX_BATCH_CHARS = 16000;
const batches = new Map<string, Batch>();
const operations = new Map<string, Promise<unknown>>();
const deliveries = new Map<string, Delivery>();

/** Serializes user records and replies so a continuation follows its last record. */
async function deliver(chatId: string, work: () => Promise<void>): Promise<void> {
  const delivery = deliveries.get(chatId) ?? { cancelled: false, completion: Promise.resolve() };
  const previous = delivery.completion;
  const operation = (async () => {
    // A failed earlier send must not discard a later accepted user message.
    try { await previous; } catch { /* prior failure was already reported */ }
    if (!delivery.cancelled) await work();
  })();
  delivery.completion = operation;
  deliveries.set(chatId, delivery);
  try { await operation; }
  finally { if (delivery.completion === operation && deliveries.get(chatId) === delivery) deliveries.delete(chatId); }
}

/** Saves the real host timestamp of each successfully recorded user bubble. */
async function send(request: Request, batch?: Batch): Promise<void> {
  const { outcome } = await Tools.Chat.sendMessage(request);
  if (deliveries.get(request.chatId)?.cancelled && "status" in outcome && outcome.status === "cancelled") return;
  if (outcome.type !== "committed" || outcome.status !== "completed") throw new Error(`Waifu send did not complete: ${JSON.stringify(outcome)}`);
  if (batch === undefined) return;
  const timestamp = outcome.userMessageTimestamp;
  if (timestamp === undefined || !Number.isSafeInteger(timestamp) || timestamp < 1) throw new Error("Waifu requires a committed user message timestamp");
  batch.userMessageTimestamp = timestamp;
}

/** Cancels pending replies and drains accepted delivery work before native history truncation. */
export async function beforeHistoryTruncate(event: ToolPkg.ChatLifecycleHookEvent): Promise<ToolPkg.ChatLifecycleHookResult> {
  if (event.eventName === "before_create") return { extension: null };
  const payload = event.eventPayload;
  if (event.eventName !== "before_history_truncate" || !("chatId" in payload) || payload.eventName !== "before_history_truncate") throw new Error("Invalid Waifu history truncation event");
  if (!Number.isSafeInteger(payload.firstDeletedMessageTimestamp) || payload.firstDeletedMessageTimestamp < 1) throw new Error("History truncation requires a positive message timestamp");
  const chatId = identifier(payload.chatId, "history truncation chatId");
  const operation = operations.get(chatId);
  if (operation !== undefined) await operation;
  const batch = batches.get(chatId);
  if (batch !== undefined) {
    batches.delete(chatId); clearTimeout(batch.timer); clearTimeout(batch.deadline);
  }
  const delivery = deliveries.get(chatId);
  if (delivery !== undefined) {
    delivery.cancelled = true;
    await Tools.Chat.cancel(chatId);
    await delivery.completion;
  }
  return { extension: null };
}

/** Reports a failure after the input hook has already released the composer. */
function reportFailure(error: unknown): void {
  void Tools.System.toast(`Waifu 合并发送失败：${error instanceof Error ? error.message : String(error)}`);
}

/** Replies once to the last recorded bubble without resubmitting any text. */
function flush(chatId: string): void {
  const batch = batches.get(chatId);
  if (batch === undefined) return;
  batches.delete(chatId); clearTimeout(batch.timer); clearTimeout(batch.deadline);
  void deliver(chatId, async () => {
    const { userMessageTimestamp, runtime, participantId, notifyReply } = batch;
    if (userMessageTimestamp === undefined) return;
    await send({ kind: "continue", chatId, runtime, userMessageTimestamp, participantId, notifyReply, summaryPolicy: "after_reply" });
  }).catch(reportFailure);
}

/** Preserves human submission data while batching only compatible plain-text input. */
async function accept(event: ToolPkg.ChatInputHookEvent): Promise<ToolPkg.ChatInputHookObjectResult | void> {
  const payload = event.eventPayload, chatId = payload.chatId;
  if (chatId === undefined) throw new Error("Waifu input requires a native chat identity");
  const mode = await modeForChat(chatId);
  if (mode?.replyMode === "ai" && payload.toolsEnabled === false) return { action: "Block", message: label("toolsRequired") };
  // Group input and speaker planning belong to the character plugin.
  if (mode?.selection.startsWith("group:")) return;
  const pending = batches.has(chatId) || deliveries.has(chatId);
  const merging = mode !== null && mode.mergeSend;
  if (!merging && !pending) return;
  const { runtime, notifyReply, text, attachments, replyToMessageTimestamp } = payload;
  if (attachments === null || attachments === undefined) throw new Error("Waifu input requires actual attachment records");
  if (typeof text !== "string") throw new Error("Waifu input requires the original text");
  if (runtime !== "main" && runtime !== "floating") throw new Error("Waifu input requires an actual native runtime");
  if (!merging || attachments.length > 0 || replyToMessageTimestamp !== null) {
    if (!pending) return;
    flush(chatId);
    void deliver(chatId, () => send({ kind: "submit", chatId, runtime, notifyReply,
      input: { text, attachments, replyToMessageTimestamp }, turn: { kind: "execute" } })).catch(reportFailure);
    return { action: "Consume", clearInput: true, metadata: { waifuQueued: true } };
  }
  if (text.trim() === "") return;
  const participantId = mode.selection === "model:chat" ? mode.selection : identifier(mode.selection.slice("card:".length), "card id");
  let batch = batches.get(chatId);
  if (batch !== undefined && (batch.runtime !== runtime || batch.notifyReply !== notifyReply || batch.participantId !== participantId)) {
    flush(chatId);
    batch = undefined;
  }
  if (batch === undefined) {
    batch = { runtime, notifyReply, participantId, count: 0, size: 0, timer: 0, deadline: 0 };
    batches.set(chatId, batch);
    batch.deadline = setTimeout(() => flush(chatId), MAX_BATCH_WAIT_MS);
  }
  clearTimeout(batch.timer);
  batch.size += text.length;
  const queuedMessages = ++batch.count;
  const queued = deliveries.has(chatId);
  const recording = deliver(chatId, () => send({ kind: "submit", chatId, runtime, notifyReply: false,
    input: { text, attachments, replyToMessageTimestamp }, turn: { kind: "record_only" } }, batch));
  if (queuedMessages >= MAX_BATCH_MESSAGES || batch.size >= MAX_BATCH_CHARS) flush(chatId);
  else batch.timer = setTimeout(() => flush(chatId), mode.mergeDelayMs);
  // Confirm persistence before clearing the draft without holding the input hook open for a prior AI reply.
  if (queued) void recording.catch(reportFailure);
  else await recording;
  return { action: "Consume", clearInput: true, metadata: { waifuMerged: true, queuedMessages } };
}

/** Serializes human input edits while native API sends retain their explicit execution contract. */
export async function mergeInput(event: ToolPkg.ChatInputHookEvent): Promise<ToolPkg.ChatInputHookObjectResult | void> {
  const { chatId, source, isProcessing } = event.eventPayload;
  // The host owns busy-chat queue, guide and interrupt actions. Consuming here would
  // convert a user's interruption into a later ordinary turn and hide their intent.
  if (chatId === undefined || event.event !== "submit_requested" || source === "Sequence" || source === "Tool" || isProcessing === true) return;
  const previous = operations.get(chatId);
  const operation = (async () => { if (previous !== undefined) await previous; return accept(event); })();
  operations.set(chatId, operation);
  try { return await operation; }
  finally { if (operations.get(chatId) === operation) operations.delete(chatId); }
}
