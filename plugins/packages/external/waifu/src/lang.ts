/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  emotionCrying: "哭泣",
  emotionLikeYou: "喜欢你",
  emotionHappy: "开心",
  emotionSurprised: "惊讶",
  emotionMissYou: "想你",
  emotionSpeechless: "无语",
  emotionAngry: "生气",
  emotionConfused: "困惑",
  emotionSad: "难过",
  saving: "正在保存…",
  saved: "已自动保存",
  loading: "正在读取当前角色的 Waifu 设置…",
  missingFileName: "文件选择器没有返回图片文件名",
  waifuMode: "Waifu 模式",
  waifuModeDescription: "将 AI 回复按句子分成独立气泡，配合打字节奏和表情包，让对话更自然。",
  bindToCharacter: "绑定到角色卡",
  bindToCharacterDescription: "设置跟随当前角色卡或角色组，在普通聊天中生效。",
  chatMode: "聊天模式",
  enableWaifu: "启用 Waifu 模式",
  enableWaifuDescription: "AI 回复按句子发送，每句显示为独立气泡。",
  mergeSending: "合并发送",
  mergeConsecutive: "合并连续消息",
  mergeConsecutiveDescription: "连续发送短消息时，停顿后合成一条消息交给 AI；持续发送时最长等待 15 秒。",
  mergeWait: "等待 {0} 秒后发送",
  typingSpeed: "打字速度",
  typingRate: "每秒约 {0} 个字符",
  fast: "快",
  slow: "慢",
  charDelayDetail: "每字符延迟 {0} 毫秒。首句立即显示，后续句子按长度等待，单句最多 3 秒。",
  removeTrailingPunctuation: "移除句末标点",
  removePunctuation: "移除标点",
  removePunctuationDescription: "去掉每句末尾的句号、问号和感叹号，保留链接与代码。",
  customPrompt: "自定义 Waifu 提示词",
  customPromptDescription: "自定义 Waifu 模式附加提示词。",
  additionalPromptLabel: "附加提示词",
  additionalPromptDescription: "这段内容会作为 Waifu 模式的额外规则拼接到系统提示词中。",
  stickers: "表情包",
  enableStickers: "启用表情包",
  enableStickersDescription: "在对话中根据情绪插入表情图片，增强表达效果。",
  availableEmotions: "可用情绪：{0}",
  manageStickers: "管理自定义表情包",
  manageStickersDescription: "预览、导入或移除各情绪分类的图片",
  stickersForTarget: "为「{0}」管理表情图片。AI 会根据情绪从对应分类中选取图片。",
  categoryImageCount: "{0} · {1} 张",
  importFromDevice: "从设备导入图片",
  imageUrlLabel: "图片网址",
  addImageUrl: "添加图片网址",
  invalidImageUrl: "请输入 HTTP 或 HTTPS 图片网址",
  emojiImageAlt: "{0}表情 {1}",
  remove: "移除",
  selfie: "自拍",
  enableSelfie: "启用自拍",
  enableSelfieDescription: "允许 AI 在你请求自拍时使用已配置的绘图工具。",
  selfiePromptLabel: "角色外貌关键词",
  selfiePromptDescription: "这些关键词用于保持自拍中的角色外貌一致。绘图服务需在工具中配置。",
  modeGuide: "模式说明",
  modeGuideDescription: "普通模式一次显示完整回复；Waifu 模式按句子显示独立气泡。\n智能延迟根据句子长度计算，连续输入可在停顿后合并发送。\n情绪标签自动转为表情图片，思考和工具结果保留各自的展示。\n设置自动保存，下一次回复生效。",
  menuToggleDescription: "按句子发送气泡，模拟自然聊天节奏",
  modelChat: "模型对话",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  emotionCrying: "Crying",
  emotionLikeYou: "Like you",
  emotionHappy: "Happy",
  emotionSurprised: "Surprised",
  emotionMissYou: "Miss you",
  emotionSpeechless: "Speechless",
  emotionAngry: "Angry",
  emotionConfused: "Confused",
  emotionSad: "Sad",
  saving: "Saving…",
  saved: "Saved automatically",
  loading: "Reading the current character's Waifu settings…",
  missingFileName: "The file picker did not return an image file name",
  waifuMode: "Waifu Mode",
  waifuModeDescription: "Splits AI replies into separate bubbles by sentence, with typing rhythm and stickers for a more natural conversation.",
  bindToCharacter: "Bind to a character card",
  bindToCharacterDescription: "Follows the current character card or group and applies in ordinary chat.",
  chatMode: "Chat mode",
  enableWaifu: "Enable Waifu mode",
  enableWaifuDescription: "AI replies are sent sentence by sentence, each shown as its own bubble.",
  mergeSending: "Merged sending",
  mergeConsecutive: "Merge consecutive messages",
  mergeConsecutiveDescription: "When you keep sending short messages, they are combined into one message for the AI after a pause; it waits at most 15 seconds while you keep typing.",
  mergeWait: "Send after waiting {0} seconds",
  typingSpeed: "Typing speed",
  typingRate: "About {0} characters per second",
  fast: "Fast",
  slow: "Slow",
  charDelayDetail: "Delay of {0} ms per character. The first sentence shows immediately; later sentences wait by length, up to 3 seconds each.",
  removeTrailingPunctuation: "Remove trailing punctuation",
  removePunctuation: "Remove punctuation",
  removePunctuationDescription: "Removes trailing periods, question marks and exclamation marks while keeping links and code.",
  customPrompt: "Custom Waifu prompt",
  customPromptDescription: "Custom additional prompt for Waifu mode.",
  additionalPromptLabel: "Additional prompt",
  additionalPromptDescription: "This text is appended to the system prompt as an extra rule for Waifu mode.",
  stickers: "Stickers",
  enableStickers: "Enable stickers",
  enableStickersDescription: "Inserts sticker images based on emotion during a conversation for stronger expression.",
  availableEmotions: "Available emotions: {0}",
  manageStickers: "Manage custom stickers",
  manageStickersDescription: "Preview, import or remove images for each emotion category",
  stickersForTarget: "Manage sticker images for \"{0}\". The AI picks images from the matching emotion category.",
  categoryImageCount: "{0} · {1} images",
  importFromDevice: "Import images from device",
  imageUrlLabel: "Image URL",
  addImageUrl: "Add image URL",
  invalidImageUrl: "Enter an HTTP or HTTPS image URL",
  emojiImageAlt: "{0} sticker {1}",
  remove: "Remove",
  selfie: "Selfie",
  enableSelfie: "Enable selfies",
  enableSelfieDescription: "Lets the AI use the configured image tool when you ask for a selfie.",
  selfiePromptLabel: "Character appearance keywords",
  selfiePromptDescription: "These keywords keep the character's appearance consistent in selfies. The image service must be configured in tools.",
  modeGuide: "Mode guide",
  modeGuideDescription: "Ordinary mode shows the full reply at once; Waifu mode shows each sentence as its own bubble.\nSmart delay is computed from sentence length, and continuous input can be merged after a pause.\nEmotion tags become sticker images automatically, while thinking and tool results keep their own presentation.\nSettings are saved automatically and apply to the next reply.",
  menuToggleDescription: "Send bubbles sentence by sentence to mimic a natural chat rhythm",
  modelChat: "Model chat",
};

const messages: Record<string, Messages> = { zh, en };

/** Resolves a host locale tag to its dictionary, falling back to English. */
export function lang(locale: string): Messages {
  const code = (locale || "").trim().toLowerCase().replace(/_/g, "-");
  return messages[code] ?? messages[code.split("-")[0]] ?? en;
}

/** All message keys; adding a key here forces every locale above to provide it. */
export type Label = keyof Messages;

/** Selects user-facing text for the current host locale. */
export function text(label: Label): string {
  return lang(getLang())[label];
}

/** Fills positional {0}, {1}… placeholders without treating values as replacement patterns. */
export function format(label: Label, ...values: (string | number)[]): string {
  return values.reduce<string>((message, value, index) => message.replace(`{${index}}`, () => String(value)), text(label));
}

/** Joins list items with the locale's own separator. */
export function list(items: string[]): string { return items.join(getLang().startsWith("zh") ? "、" : ", "); }

/** Emotion categories in authored order with locale-aware display names. */
export function emotionNames(): Record<string, string> {
  return { crying: text("emotionCrying"), like_you: text("emotionLikeYou"), happy: text("emotionHappy"),
    surprised: text("emotionSurprised"), miss_you: text("emotionMissYou"), speechless: text("emotionSpeechless"),
    angry: text("emotionAngry"), confused: text("emotionConfused"), sad: text("emotionSad") };
}
