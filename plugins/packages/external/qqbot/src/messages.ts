import type { ChannelAttachment, ChannelElement, ChannelMessage, MediaKind } from "./channel-api.js";
import { integer, nonblank, object, text, type InboundEvent, type JsonObject } from "./model.js";

type Details = Pick<ChannelMessage, "author" | "messageType" | "attachments" | "elements" | "card" | "referenceIndex" | "referencedMessageIndex">;

/** Normalizes platform MIME aliases without asking Chat to understand QQ's wire format. */
export function attachmentKind(mime: string): MediaKind {
  if (mime.startsWith("image/")) return "image";
  if (mime.startsWith("video/")) return "video";
  if (mime === "voice" || mime.startsWith("audio/")) return "audio";
  return "file";
}

/** Preserves only declared attachment metadata, keeping download URLs out of prompt text. */
function decodeAttachments(value: unknown): ChannelAttachment[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > 10) throw new Error("QQ attachments must be an array of at most ten items");
  return value.map((value, index) => {
    const item = object(value, `attachments[${index}]`);
    const mimeType = nonblank(item.content_type, "attachment.content_type");
    const result: ChannelAttachment = { kind: attachmentKind(mimeType), url: nonblank(item.url, "attachment.url"),
      fileName: item.filename === undefined || item.filename === "" ? `attachment-${index + 1}` : nonblank(item.filename, "attachment.filename"), mimeType };
    for (const field of ["size", "width", "height"] as const) {
      if (item[field] !== undefined) result[field] = integer(item[field], `attachment.${field}`, 0, Number.MAX_SAFE_INTEGER);
    }
    if (item.voice_wav_url !== undefined && item.voice_wav_url !== "") result.voiceWavUrl = nonblank(item.voice_wav_url, "attachment.voice_wav_url");
    if (item.asr_refer_text !== undefined) result.transcript = text(item.asr_refer_text, "attachment.asr_refer_text");
    return result;
  });
}

/** Bounds recursive quote/forward payloads before they reach storage, downloads or prompts. */
function decodeElements(value: unknown, depth: number, budget: { count: number }): ChannelElement[] {
  if (value === undefined) return [];
  if (!Array.isArray(value)) throw new Error("QQ msg_elements must be an array");
  if (value.length === 0) return [];
  if (depth > 5 || budget.count + value.length > 50) throw new Error("QQ nested message limit exceeded");
  budget.count += value.length;
  return value.map(value => {
    const item = object(value, "msg_element");
    const result: ChannelElement = { text: item.content === undefined ? "" : text(item.content, "msg_element.content"),
      attachments: decodeAttachments(item.attachments), elements: decodeElements(item.msg_elements, depth + 1, budget) };
    if (item.message_type !== undefined) result.messageType = integer(item.message_type, "msg_element.message_type", 0, Number.MAX_SAFE_INTEGER);
    if (item.msg_idx !== undefined) result.referenceIndex = nonblank(item.msg_idx, "msg_element.msg_idx");
    if (item.ark_data !== undefined) result.card = object(item.ark_data, "msg_element.ark_data");
    return result;
  });
}

/** Keeps reference indices in typed routing fields rather than interpolating them into visible text. */
export function messageDetails(body: JsonObject, authorId: string): Details {
  const author = object(body.author, "message.author");
  const result: Details = { author: { id: authorId, name: typeof author.username === "string" ? author.username : "",
    avatar: typeof author.avatar === "string" ? author.avatar : "", bot: author.bot === true },
    attachments: decodeAttachments(body.attachments), elements: decodeElements(body.msg_elements, 0, { count: 0 }) };
  if (body.message_type !== undefined) result.messageType = integer(body.message_type, "message.message_type", 0, Number.MAX_SAFE_INTEGER);
  if (body.ark_data !== undefined) result.card = object(body.ark_data, "message.ark_data");
  if (body.message_scene !== undefined) {
    const scene = object(body.message_scene, "message.message_scene");
    if (scene.ext !== undefined) {
      if (!Array.isArray(scene.ext)) throw new Error("message_scene.ext must be an array");
      for (const value of scene.ext) {
        const entry = text(value, "message_scene.ext entry"), split = entry.indexOf("=");
        const key = entry.slice(0, split), index = entry.slice(split + 1);
        if (split > 0 && index !== "") {
          if (key === "msg_idx") result.referenceIndex = index;
          if (key === "ref_msg_idx") result.referencedMessageIndex = index;
        }
      }
    }
  }
  return result;
}

/** Flattens actual media from nested messages with one aggregate download limit. */
export function messageAttachments(event: InboundEvent): ChannelAttachment[] {
  const details = event.attachments === undefined && event.rawPayload !== undefined
    ? messageDetails(object(event.rawPayload.d, "message.d"), event.userOpenId) : event;
  const result = [...(details.attachments ?? [])];
  const visit = (elements: ChannelElement[]): void => { for (const element of elements) { result.push(...element.attachments); visit(element.elements); } };
  visit(details.elements ?? []);
  if (result.length > 10) throw new Error("QQ message contains more than ten attachments including quoted messages");
  return result;
}

/** Detects @-of-this-bot in full-mode GROUP_MESSAGE_CREATE events, where QQ stops sending GROUP_AT_MESSAGE_CREATE. */
export function mentionsBot(event: InboundEvent): boolean {
  return (event.mentions ?? []).some(mention => mention.isYou || mention.scope === "all");
}

/** Reads the raw nudge object of a message_type=104 poke without trusting its shape. */
function nudgeOf(event: InboundEvent): JsonObject | null {
  if (event.rawPayload === undefined) return null;
  const body = event.rawPayload.d;
  if (typeof body !== "object" || body === null) return null;
  const nudge = (body as JsonObject).nudge;
  return typeof nudge === "object" && nudge !== null && !Array.isArray(nudge) ? nudge as JsonObject : null;
}

/** True when the poke targets this bot: message_type=104 and the nudge receiver is_you. */
export function pokesBot(event: InboundEvent): boolean {
  if (event.messageType !== 104) return false;
  const nudge = nudgeOf(event);
  if (nudge === null) return false;
  const to = nudge.to;
  return typeof to === "object" && to !== null && !Array.isArray(to) && (to as JsonObject).is_you === true;
}

/** Removes known internal reply envelopes. Native references are set separately from trusted routing metadata. */
export function externalText(value: string): string {
  return value
    .replace(/\[\[(?:reply_?to(?::[^\]\r\n]*)?|reply_?to_?current)\]\]/gi, "")
    .replace(/\[(?:CQ:reply,[^\]\r\n]*|reply(?:_?id|_?to)?\s*[:=][^\]\r\n]*)\]/gi, "")
    .replace(/<reply(?:_?to)?\b[^>]*\/>/gi, "")
    .replace(/<\/?reply(?:_?to)?\b[^>]*>/gi, "")
    .replace(/\[QQ (?:c2c|group); sender=[^\]\r\n]*\]/g, "")
    .replace(/(?:\[\[reply_?to\b|\[CQ:reply,|\[reply(?:_?id|_?to)?\s*[:=]|<\/?reply(?:_?to)?\b)[^\r\n]*$/gi, "")
    .trim();
}

/** Emits readable quote/card/voice context without serializing opaque platform metadata. */
export function chatText(event: InboundEvent): string {
  const parts: string[] = [];
  const cardText = (card: JsonObject | undefined): void => {
    if (card === undefined) return;
    const fields = typeof card.fields === "object" && card.fields !== null && !Array.isArray(card.fields) ? card.fields as JsonObject : {};
    const values = [card.ark_name, card.prompt, fields.title, fields.desc].filter((value): value is string => typeof value === "string" && value !== "");
    if (values.length > 0) parts.push(`[卡片] ${values.map(externalText).join(" · ")}`);
  };
  if (event.content.trim() !== "") parts.push(externalText(event.content));
  cardText(event.card);
  const visit = (elements: ChannelElement[], depth: number): void => {
    for (const element of elements) {
      const readable = externalText(element.text);
      if (readable !== "") parts.push(`${">".repeat(depth)} ${readable.replace(/\n/g, `\n${">".repeat(depth)} `)}`);
      cardText(element.card);
      visit(element.elements, depth + 1);
    }
  };
  visit(event.elements ?? [], 1);
  const nudge = nudgeOf(event);
  if (nudge !== null) {
    const actor = typeof nudge.from === "object" && nudge.from !== null ? (nudge.from as JsonObject).username : undefined;
    const target = typeof nudge.to === "object" && nudge.to !== null ? (nudge.to as JsonObject).username : undefined;
    const action = typeof nudge.action === "string" && nudge.action !== "" ? nudge.action : "戳了戳";
    if (typeof actor === "string" && actor !== "") parts.push(`[${typeof target === "string" && target !== "" ? `${actor} ${action}了 ${target}` : `${actor} ${action}了机器人`}]`);
  }
  for (const attachment of messageAttachments(event)) if (attachment.transcript) parts.push(`[语音转写] ${externalText(attachment.transcript)}`);
  return parts.join("\n\n");
}

/** Holds reply markers that Waifu splits across sentences so fragments cannot leak independently. */
export class ReplyTextStream {
  private pending = "";
  /** Tracks a partially streamed chain-of-thought tag so a split tag cannot leak its leading characters. */
  private openPrefix = "";
  /** Inside an unterminated chain-of-thought block whose closing tag has not arrived yet. */
  private insideThink = false;
  /** The opener name currently being matched while a partial tag sits in openPrefix. */
  private openTag = "";
  /** Tag names that providers use to inline chain-of-thought into reply text. */
  private static readonly THINK_TAGS = ["think", "thinking", "reasoning", "thought", "scratchpad", "reflection"];
  /** Matches a complete opening or closing chain-of-thought tag, with optional attributes. */
  private static readonly THINK_TAG = /<\/(think|thinking|reasoning|thought|scratchpad|reflection)\s*>|<(think|thinking|reasoning|thought|scratchpad|reflection)(?:\s[^>]*)?>/i;
  /** Longest tag name, bounding how much of a trailing partial tag must stay buffered. */
  private static readonly MAX_TAG = Math.max(...ReplyTextStream.THINK_TAGS.map(tag => tag.length));
  /** Emits text outside chain-of-thought blocks; holds a trailing partial tag across chunks. */
  private stripThink(fragment: string, final: boolean): string {
    let text = this.openPrefix + fragment;
    this.openPrefix = "";
    if (this.insideThink) {
      const close = new RegExp(`</${this.openTag}\s*>`, "i").exec(text);
      if (close === null) {
        // Keep a possible partial closing tag so a split delimiter cannot leak.
        const keep = ReplyTextStream.partialCloseSuffix(text, this.openTag);
        this.openPrefix = text.slice(Math.max(0, text.length - keep));
        return "";
      }
      text = text.slice(close.index + close[0].length);
      this.insideThink = false;
    }
    let output = "";
    for (;;) {
      const open = ReplyTextStream.THINK_TAG.exec(text);
      if (open === null) {
        // A trailing partial "<think" stays buffered unless this is the final flush.
        if (!final) {
          const keep = ReplyTextStream.partialOpenSuffix(text);
          this.openPrefix = text.slice(Math.max(0, text.length - keep));
        }
        return output + text;
      }
      output += text.slice(0, open.index);
      const name = (open[1] ?? open[2]).toLowerCase();
      const closeTag = `</${name}>`;
      const rest = text.slice(open.index + open[0].length);
      const close = new RegExp(`</${name}\s*>`, "i").exec(rest);
      if (close === null) {
        this.insideThink = true;
        this.openTag = name;
        if (!final) {
          const keep = ReplyTextStream.partialCloseSuffix(rest, name);
          this.openPrefix = rest.slice(Math.max(0, rest.length - keep));
        }
        return output;
      }
      text = rest.slice(close.index + close[0].length);
    }
  }
  /** Length of the longest text suffix that is a prefix of "</name", bounded by the tag itself. */
  private static partialCloseSuffix(text: string, name: string): number {
    const lower = text.toLowerCase(), target = `</${name}`;
    const limit = Math.min(target.length - 1, text.length);
    for (let length = limit; length > 0; length--) {
      if (lower.endsWith(target.slice(0, length))) return length;
    }
    return 0;
  }
  /** Length of the trailing "<tag…" fragment that may still become a chain-of-thought opener. */
  private static partialOpenSuffix(text: string): number {
    const start = text.lastIndexOf("<");
    if (start < 0) return 0;
    const candidate = text.slice(start + 1);
    // A completed-looking "<word>" that is not a known tag must stay visible.
    if (candidate.includes(">")) return 0;
    const name = /^[A-Za-z]*/.exec(candidate)![0].toLowerCase();
    const known = ReplyTextStream.THINK_TAGS.some(tag => tag.startsWith(name) || name.startsWith(tag));
    if (!known) return 0;
    // Buffer "<tag", "<tag ", or "<tag attr=…" until ">" arrives; cap the held fragment.
    if (/^[A-Za-z][A-Za-z]*(?:\s[^<>]*)?$/.test(candidate) && candidate.length <= 256) return candidate.length + 1;
    return 0;
  }
  push(fragment: string, final = false): string {
    const text = this.pending + this.stripThink(fragment, final);
    this.pending = "";
    // Only a held partial tag waits for more input; visible text before an opener has already been emitted.
    if (this.openPrefix !== "" && !this.insideThink) return "";
    const starts = ["[[reply_to", "[[replyto", "[CQ:reply", "[reply:", "[reply_id", "[replyid", "[reply_to", "[replyto", "<reply", "</reply", "[QQ "];
    let boundary = text.length;
    for (let index = text.length - 1; index >= 0; index--) {
      if (text[index] !== "[" && text[index] !== "<") continue;
      const suffix = text.slice(index), lower = suffix.toLowerCase();
      const start = starts.find(start => start.toLowerCase().startsWith(lower) || lower.startsWith(start.toLowerCase()));
      if (start === undefined) continue;
      const end = start.startsWith("[[") ? "]]" : start.startsWith("<") ? ">" : "]";
      if (!suffix.includes(end)) boundary = index;
    }
    if (boundary < text.length) {
      if (!final) {
        this.pending = text.slice(boundary);
        if (this.pending.length > 8192) throw new Error("QQ reply marker exceeds the rendering limit");
      }
      return externalText(text.slice(0, boundary));
    }
    return externalText(text);
  }
}
