import type { Settings } from "./api.js";
import { text } from "./lang.js";
import { modeForChat } from "./mode.js";
import { closeResponse, currentResponse, startResponse, type DisplayItem } from "./presentation/service.js";
import { SentenceSession } from "./sentences.js";
import { externalSettings, resolveEmotion } from "./service.js";

/** Renders both reply modes with the same sticker, image and native typing conventions. */
async function bubble(item: DisplayItem, settings: Settings, index: number): Promise<ToolPkg.ResponseBubble> {
  const raw = item.segment;
  const segment = raw.kind === "emotion" ? await resolveEmotion(raw.category, settings) : raw;
  const content = segment.kind === "image" ? `![${segment.emotion === null ? "图片" : segment.emotion}](<${segment.source}>)`
    : segment.kind === "markup" ? segment.content : segment.text;
  const delayMs = item.delayMs ?? (index > 0 && segment.kind === "text" ? Math.min(3000, Array.from(segment.text).length * settings.charDelayMs) : 0);
  return { parts: [{ partId: `waifu-${index}`, kind: "markdown", sequence: 0, content, toolCallId: null, toolName: null,
    providerData: { responsesReasoning: [], responsesOutputItems: [] }, incomplete: false,
    attributes: raw.kind === "emotion" ? { imageRole: "sticker" } : {} }], delayMs };
}

/** Presents only new bubbles while leaving the canonical assistant parts in the native history. */
export async function responseHook(event: ToolPkg.ChatResponseHookEvent): Promise<ToolPkg.ChatResponseHookOutput> {
  const { chatId, messageTimestamp, variantIndex, parts } = event.eventPayload;
  const revision = `${messageTimestamp}-${variantIndex}`;
  switch (event.event) {
    case "started": {
      if (externalSettings(chatId) !== null) return false;
      const mode = await modeForChat(chatId);
      if (mode === null) return false;
      startResponse(chatId, revision, mode);
      return mode.replyMode === "ai" ? { bubblesOnly: true } : true;
    }
    case "closed": closeResponse(chatId, revision); return;
    case "snapshot":
    case "finished": {
      const response = currentResponse(chatId);
      if (!response || response.revision !== revision) throw new Error("Waifu native response session does not exist");
      const { output, mode } = response, final = event.event === "finished";
      let items: DisplayItem[];
      if (output instanceof SentenceSession) {
        const snapshot = parts.filter(part => part.kind === "markdown").map(part => part.content).join("\n");
        items = output.feed(snapshot, final).map(segment => ({ segment }));
      } else {
        // Tool results produce snapshots during the turn. Coalesced snapshots drain the same queue once.
        output.finished = final;
        items = output.pending.splice(0);
        if (final && !response.delivered && !items.length) await Tools.System.toast(text("unpublished"));
      }
      const first = response.delivered;
      response.delivered += items.length;
      const bubbles = await Promise.all(items.map((item, i) => bubble(item, mode.settings, first + i)));
      return { bubbles };
    }
  }
}
