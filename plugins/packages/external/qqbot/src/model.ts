import type { ChannelMessage, MessageReference, OutgoingMedia } from "./channel-api.js";
import { messageDetails } from "./messages.js";
export const CHANNEL = "qqbot.service";
export const MAX_EVENTS = 200;
export type Scene = "c2c" | "group" | "unknown";
export type JsonObject = Record<string, unknown>;

export type GroupReplyMode = "mentioned" | "all" | "ai";

export interface AutoReplyConfig {
  enabled: boolean;
  c2cEnabled: boolean;
  groupEnabled: boolean;
  groupContext: "shared" | "member";
  groupReplyMode: GroupReplyMode;
  listenGroupMessages: boolean;
  aiTimeoutMs: number;
  chatGroup: string;
  characterSelection: string;
  assistantInstruction: string;
}
export interface Config {
  channelCapture: boolean;
  channelOnlyWhenNoAuto: boolean;
  channelConversationIds: string[] | null;
  waifuProfile: string;
  appId: string;
  appSecret: string;
  useSandbox: boolean;
  listenerEnabled: boolean;
  autoReply: AutoReplyConfig;
  bindings: Record<string, string>;
  processed: string[];
  bindingsAccountId?: string;
  memberBindings?: Record<string, string>;
  deliveries?: {key: string; event: InboundEvent; state: "pending" | "processing" | "failed"; delivered: number; error: string; groupHistoryQueued?: boolean}[];
}
export interface InboundEvent {
  scene: Scene;
  eventType: string;
  eventId: string;
  seq: number;
  messageId: string;
  content: string;
  timestamp: string;
  receivedAt: string;
  userOpenId: string;
  groupOpenId: string;
  author?: ChannelMessage["author"];
  messageType?: number;
  attachments?: ChannelMessage["attachments"];
  elements?: ChannelMessage["elements"];
  card?: JsonObject;
  /** Parsed QQ mentions; isYou marks @ of the current bot in full-mode GROUP_MESSAGE_CREATE events. */
  mentions?: { id?: string; username?: string; memberOpenId?: string; memberNickname?: string; bot: boolean; isYou: boolean; scope?: string }[];
  referenceIndex?: string;
  referencedMessageIndex?: string;
  rawPayload?: JsonObject;
  replyHint: { scene: Scene; msg_id: string; event_id: string; openid: string; group_openid: string };
}
export interface SendParams {
  content?: string;
  msg_type?: number;
  msg_id?: string;
  event_id?: string;
  msg_seq?: number;
  payload?: JsonObject;
  markdown?: JsonObject;
  keyboard?: JsonObject;
  card?: JsonObject;
  media?: { file_info: string };
  message_reference?: MessageReference;
}
export interface ConfigureParams { app_id?: string; app_secret?: string; use_sandbox?: boolean; listener_enabled?: boolean; test_connection?: boolean; restart_service?: boolean }
export interface ReceiveParams { limit?: number; consume?: boolean; scene?: Scene; event_type?: string; include_raw?: boolean; auto_start?: boolean }
export interface AutoReplyParams { group_context?: "shared" | "member"; group_reply_mode?: GroupReplyMode; listen_group_messages?: boolean; enabled?: boolean; c2c_enabled?: boolean; group_enabled?: boolean; ai_timeout_ms?: number; chat_group?: string; character_selection?: string; assistant_instruction?: string; waifu_profile?: string; start_now?: boolean }
export type Request =
  | { action: "configure"; params: ConfigureParams }
  | { action: "status" }
  | { action: "chat_context"; chatId: string; limit?: number; before?: number }
  | { action: "retry_delivery"; key: string; skip?: boolean }
  | { action: "reply_roles" }
  | { action: "test" }
  | { action: "start"; restart?: boolean }
  | { action: "stop" }
  | { action: "receive"; params: ReceiveParams }
  | { action: "clear" }
  | { action: "send_c2c"; params: SendParams & { openid: string } }
  | { action: "send_group"; params: SendParams & { group_openid: string } }
  | { action: "upload_media"; scene: "c2c" | "group"; target: string; media: OutgoingMedia }
  | { action: "send_media"; scene: "c2c" | "group"; target: string; media: OutgoingMedia; params?: SendParams }
  | { action: "upload_image"; scene: "c2c" | "group"; target: string; source: string }
  | { action: "auto_configure"; params: AutoReplyParams }
  | { action: "auto_start" }
  | { action: "auto_stop" }
  | { action: "auto_once" };
export interface ReplyRole { selection: string; name: string }
export interface Status {
  waifuProfile: string;
  configured: boolean;
  appId: string;
  useSandbox: boolean;
  listenerEnabled: boolean;
  service: { status: "stopped" | "connecting" | "ready" | "error"; sessionId: string; lastError: string; receivedCount: number };
  queue: { size: number; capacity: number };
  autoReply: { config: AutoReplyConfig; running: boolean; lastError: string; bindings: Record<string, string>; repliedCount: number; deliveries: {key: string; state: string; delivered: number; error: string}[] };
}
export type Response =
  | {success: true; context: import("./channel-api.js").ConversationHistory}
  | { success: true; status: Status }
  | { success: true; roles: ReplyRole[] }
  | { success: true; returnedCount: number; remainingCount: number; events: InboundEvent[] }
  | { success: true; clearedCount: number }
  | { success: true; response: JsonObject };

/** Creates the authored initial persisted configuration. */
export function defaultConfig(): Config {
  return { channelCapture: false, channelOnlyWhenNoAuto: false, channelConversationIds: null, waifuProfile: "default", appId: "", appSecret: "", useSandbox: false, listenerEnabled: false,
    autoReply: { enabled: false, c2cEnabled: true, groupEnabled: true, groupContext: "shared", groupReplyMode: "mentioned", listenGroupMessages: true, aiTimeoutMs: 120000, chatGroup: "QQ Bot", characterSelection: "", assistantInstruction: "请直接回复 QQ 用户，不要输出内部思考或工具执行过程。" },
    bindings: {}, processed: [] };
}

/** Requires an object received at a JSON protocol boundary. */
export function object(value: unknown, field: string): JsonObject {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${field} must be an object`);
  return value as JsonObject;
}

/** Requires a string without converting invalid protocol data. */
export function text(value: unknown, field: string): string {
  if (typeof value !== "string") throw new Error(`${field} must be a string`);
  return value;
}

/** Requires a nonblank credential, identifier or submitted message. */
export function nonblank(value: unknown, field: string): string {
  const result = text(value, field).trim();
  if (result === "") throw new Error(`${field} must not be blank`);
  return result;
}

/** Checks bounded integers before they reach timers, queues or remote APIs. */
export function integer(value: unknown, field: string, minimum: number, maximum: number): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < minimum || value > maximum) throw new Error(`${field} must be an integer between ${minimum} and ${maximum}`);
  return value;
}

/** Formats actual thrown values for persisted runtime diagnostics. */
export function errorText(error: unknown): string { return error instanceof Error ? error.message : String(error); }

/** Parses bounded QQ mention entries; is_you marks mentions of the current bot in full-mode events. */
function parseMentions(value: unknown): NonNullable<InboundEvent["mentions"]> {
  if (!Array.isArray(value)) throw new Error("message.mentions must be an array");
  if (value.length > 50) throw new Error("message.mentions must contain at most fifty items");
  return value.map((item, index) => {
    const mention = object(item, `mentions[${index}]`);
    return {
      ...(mention.id === undefined || mention.id === "" ? {} : { id: text(mention.id, "mention.id") }),
      ...(mention.username === undefined || mention.username === "" ? {} : { username: text(mention.username, "mention.username") }),
      ...(mention.member_openid === undefined || mention.member_openid === "" ? {} : { memberOpenId: text(mention.member_openid, "mention.member_openid") }),
      ...(mention.member_nickname === undefined || mention.member_nickname === "" ? {} : { memberNickname: text(mention.member_nickname, "mention.member_nickname") }),
      bot: mention.bot === true, isYou: mention.is_you === true,
      ...(mention.scope === undefined || mention.scope === "" ? {} : { scope: text(mention.scope, "mention.scope") }) };
  });
}

/** Resolves the exact QQ event schema rather than guessing identifier aliases. */
export function inbound(payload: JsonObject): InboundEvent {
  const eventType = nonblank(payload.t, "dispatch.t");
  const body = object(payload.d, "dispatch.d");
  const seq = integer(payload.s, "dispatch.s", 0, Number.MAX_SAFE_INTEGER);
  let scene: Scene = "unknown", userOpenId = "", groupOpenId = "", messageId = "", content = "", timestamp = "";
  if (eventType === "C2C_MESSAGE_CREATE" || eventType === "GROUP_AT_MESSAGE_CREATE" || eventType === "GROUP_MESSAGE_CREATE") {
    scene = eventType === "C2C_MESSAGE_CREATE" ? "c2c" : "group";
    const author = object(body.author, "message.author");
    userOpenId = nonblank(scene === "c2c" ? author.user_openid : author.member_openid, "message.author openid");
    if (scene === "group") groupOpenId = nonblank(body.group_openid, "message.group_openid");
    messageId = nonblank(body.id, "message.id");
    if (body.content !== undefined) content = text(body.content, "message.content");
    timestamp = text(body.timestamp, "message.timestamp");
  }
  const eventId = payload.id === undefined ? "" : text(payload.id, "dispatch.id");
  const mentions = scene === "group" && body.mentions !== undefined ? parseMentions(body.mentions) : undefined;
  return { scene, eventType, eventId, seq, messageId, content, timestamp, receivedAt: new Date().toISOString(), userOpenId, groupOpenId, rawPayload: payload, ...(scene === "unknown" ? {} : messageDetails(body, userOpenId)), ...(mentions === undefined ? {} : { mentions }),
    replyHint: { scene, msg_id: messageId, event_id: eventId, openid: userOpenId, group_openid: groupOpenId } };
}
