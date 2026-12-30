import type { Mode } from "../mode.js";
import { SentenceSession, splitSnapshot, type RawSegment } from "../sentences.js";
import { validateSegments, type PublishRequest } from "./model.js";

export interface DisplayItem { segment: RawSegment; delayMs?: number }
interface Publication {
  id: string;
  batches: Map<string, { fingerprint: string; count: number }>;
  pending: DisplayItem[];
  finished: boolean;
}
interface Response {
  revision: string;
  mode: Mode;
  delivered: number;
  output: SentenceSession | Publication;
}
const responses = new Map<string, Response>();

/** Binds prompt composition and tool calls to the same native reply revision. */
export function startResponse(chatId: string, revision: string, mode: Mode): void {
  if (!responses.has(chatId) && responses.size >= 64) throw new Error("Too many active Waifu chat replies");
  const output = mode.replyMode === "sentence" ? new SentenceSession(mode.settings) : {
    id: `${revision}-${Math.random().toString(36).slice(2)}`, batches: new Map(), pending: [], finished: false,
  };
  responses.set(chatId, { revision, mode, output, delivered: 0 });
}

/** Returns the frozen settings and publication scope of the active response. */
export function currentResponse(chatId: string): Response | undefined { return responses.get(chatId); }

/** Leaves a newer turn alone when an earlier cancellation finishes late. */
export function closeResponse(chatId: string, revision: string): void {
  if (responses.get(chatId)?.revision === revision) responses.delete(chatId);
}

/** Instructs the model to publish visible content through its scoped tool. */
export function publicationPrompt(session: Publication): string {
  return `在本轮回复中，自主决定给用户发几条消息、每条发什么。普通正文和工具记录只保留在原始回复中。需要用户看到的内容（包括结果、错误、表情和自拍图片）必须通过真实工具调用发布。可以先回应，再使用其他工具，然后补充结果。
使用 use_package 激活 waifu 包，已激活则无需重复。通过 package_proxy 调用 waifu:show_messages。params 中 session_id 固定为 ${session.id}；每次发布使用不同的 message_id，重试同一批时保持 ID 和内容一致。segments_json 是消息数组的 JSON 字符串，例如 [{"text":"我想到了！"},{"text":"要不要试试？","delayMs":600}]。每项 text 是要展示的 Markdown，省略 delayMs 时按角色的打字速度展示，也可指定 0～3000 毫秒。成功入队的消息无需再发。`;
}

/** Queues one idempotent tool call for the next native tool-result or final snapshot. */
export function publish(request: PublishRequest & { callerChatId: string }): { queued: number } {
  const response = responses.get(request.callerChatId);
  if (!response || response.output instanceof SentenceSession || response.output.finished || response.output.id !== request.sessionId)
    throw new Error("展示工具仅限当前聊天的本轮 AI 自主分段回复使用");
  if (typeof request.messageId !== "string" || !request.messageId.trim() || request.messageId.length > 120)
    throw new Error("展示请求缺少有效消息标识");
  const { output, mode, delivered } = response;
  const segments = validateSegments(request.segments), fingerprint = JSON.stringify(segments);
  const previous = output.batches.get(request.messageId);
  if (previous) {
    if (previous.fingerprint !== fingerprint) throw new Error("同一 message_id 不能用于不同内容");
    return { queued: previous.count };
  }
  const items: DisplayItem[] = [];
  for (const { text, delayMs } of segments) {
    const parts = splitSnapshot(text, true, mode.settings, false);
    if (!parts.length) throw new Error("消息没有可展示的内容");
    for (const [index, segment] of parts.entries()) {
      if (segment.kind === "emotion" && !Object.hasOwnProperty.call(mode.settings.emojis, segment.category))
        throw new Error(`No image is configured for emotion: ${segment.category}`);
      items.push({ segment, delayMs: index === 0 ? delayMs : undefined });
    }
  }
  if (delivered + output.pending.length + items.length > 128) throw new Error("本次回复最多展示 128 段消息");
  output.batches.set(request.messageId, { fingerprint, count: items.length });
  output.pending.push(...items);
  return { queued: items.length };
}
