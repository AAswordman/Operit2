export interface Segment { text: string; delayMs?: number }
export interface PublishRequest { sessionId: string; messageId: string; segments: Segment[] }

/** Validates one publication before it enters the native bubble queue. */
export function validateSegments(value: Segment[]): Segment[] {
  if (!Array.isArray(value) || !value.length || value.length > 32) throw new Error("每次须提供 1～32 段消息");
  let length = 0;
  for (const segment of value) {
    if (!segment || typeof segment.text !== "string" || !segment.text.trim() || segment.text.length > 12000 ||
        (segment.delayMs !== undefined && (!Number.isInteger(segment.delayMs) || segment.delayMs < 0 || segment.delayMs > 3000)))
      throw new Error("每段必须包含有效 text，delayMs 须为 0～3000 毫秒");
    length += segment.text.length;
  }
  if (length > 48000) throw new Error("每次展示的正文总长度不能超过 48000 字符");
  return value.map(item => ({ text: item.text, ...(item.delayMs === undefined ? {} : { delayMs: item.delayMs }) }));
}
