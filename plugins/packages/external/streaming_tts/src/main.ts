import { Reader } from "./reader.js";

const toggleId = "streaming_tts.enabled";
let settings: Promise<{ chats: string[] }> | undefined;
function preferences() {
  return settings ??= PluginConfig.use("reading", { chats: [] as string[] });
}

// The host has one audio output. Only the newest opted-in reply owns our playback.
interface Reply {
  chatId: string;
  key: string;
  reader: Reader;
  next: number;
  playing?: string;
  pending?: string;
  finished: boolean;
}
let current: Reply | undefined;

async function stop(reply: Reply): Promise<void> {
  if (current !== reply) return;
  current = undefined;
  for (const id of [reply.pending, reply.playing]) {
    if (id) await Tools.Tts.cancel(id);
  }
}

export async function menu(event: ToolPkg.InputMenuToggleHookEvent): Promise<ToolPkg.InputMenuToggleObjectResult | void> {
  const { chatId, action, toggleId: id } = event.eventPayload;
  if (!chatId || (action !== "create" && !(action === "toggle" && id === toggleId))) return;
  const config = await preferences();
  const enabled = config.chats.includes(chatId);
  if (action === "toggle") {
    config.chats = enabled ? config.chats.filter(chat => chat !== chatId) : [...config.chats, chatId];
    await PluginConfig.flush(config);
    if (enabled && current?.chatId === chatId) await stop(current);
    return;
  }
  const lang = getLang();
  const title = lang.startsWith("zh") ? "流式朗读" : lang.startsWith("ru") ? "Озвучивание ответов" : "Read replies aloud";
  return { toggles: [{ id: toggleId, title, icon: "VolumeUp", isChecked: enabled }] };
}

async function read(event: ToolPkg.ChatResponseHookEvent): Promise<ToolPkg.ChatResponseHookOutput> {
  const { chatId, messageTimestamp, variantIndex, parts } = event.eventPayload;
  const key = JSON.stringify([chatId, messageTimestamp, variantIndex]);
  if (event.event === "started") {
    if (!(await preferences()).chats.includes(chatId)) return false;
    if (current) await stop(current);
    current = { chatId, key, reader: new Reader(), next: 0, finished: false };
    return { observe: true };
  }
  const reply = current;
  if (!reply || reply.key !== key) return;
  if (event.event === "closed") {
    if (!reply.finished) await stop(reply);
    return;
  }
  const markdown = parts.filter(part => part.kind === "markdown").map(part => part.content).join("\n");
  const final = event.event === "finished";
  for (const text of reply.reader.feed(markdown, final)) {
    if (current !== reply) return;
    const playbackId = "read-" + messageTimestamp + "-" + variantIndex + "-" + reply.next++;
    reply.pending = playbackId;
    await Tools.Tts.speak({ text, playbackId, interrupt: false, waitForCompletion: false });
    reply.playing = playbackId;
    reply.pending = undefined;
  }
  reply.finished = final;
}

/** Speech failures must never reject a native chat turn. */
export async function response(event: ToolPkg.ChatResponseHookEvent): Promise<ToolPkg.ChatResponseHookOutput> {
  try {
    return await read(event);
  } catch (error) {
    const { chatId, messageTimestamp, variantIndex } = event.eventPayload;
    if (event.event !== "started" && current?.key !== JSON.stringify([chatId, messageTimestamp, variantIndex])) return;
    current = undefined;
    const lang = getLang();
    const label = lang.startsWith("zh") ? "流式朗读失败" : lang.startsWith("ru") ? "Ошибка озвучивания" : "Read aloud failed";
    const message = label + " · " + (error instanceof Error ? error.message : String(error));
    void Tools.System.toast(message).catch(() => console.error(message));
    return false;
  }
}

export function registerToolPkg(): boolean {
  ToolPkg.registerInputMenuTogglePlugin({ id: "streaming_tts", function: menu });
  ToolPkg.registerChatResponseHook({ id: "read_reply", function: response });
  return true;
}
