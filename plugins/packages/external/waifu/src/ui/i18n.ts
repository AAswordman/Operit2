/** Bilingual user-facing strings. Chinese first, any non-Chinese locale falls back to English. */
const labels = {
  // Emotion category display names, in authored order.
  emotionCrying: ["哭泣", "Crying"],
  emotionLikeYou: ["喜欢你", "Like you"],
  emotionHappy: ["开心", "Happy"],
  emotionSurprised: ["惊讶", "Surprised"],
  emotionMissYou: ["想你", "Miss you"],
  emotionSpeechless: ["无语", "Speechless"],
  emotionAngry: ["生气", "Angry"],
  emotionConfused: ["困惑", "Confused"],
  emotionSad: ["难过", "Sad"],

  saving: ["正在保存…", "Saving…"],
  saved: ["已自动保存", "Saved automatically"],
  loading: ["正在读取当前角色的 Waifu 设置…", "Reading the current character's Waifu settings…"],
  missingFileName: ["文件选择器没有返回图片文件名", "The file picker did not return an image file name"],

  waifuMode: ["Waifu 模式", "Waifu Mode"],
  waifuModeDescription: ["将 AI 回复按句子分成独立气泡，配合打字节奏和表情包，让对话更自然。", "Splits AI replies into separate bubbles by sentence, with typing rhythm and stickers for a more natural conversation."],
  bindToCharacter: ["绑定到角色卡", "Bind to a character card"],
  bindToCharacterDescription: ["设置跟随当前角色卡或角色组，在普通聊天中生效。", "Follows the current character card or group and applies in ordinary chat."],
  chatMode: ["聊天模式", "Chat mode"],
  enableWaifu: ["启用 Waifu 模式", "Enable Waifu mode"],
  enableWaifuDescription: ["AI 回复按句子发送，每句显示为独立气泡。", "AI replies are sent sentence by sentence, each shown as its own bubble."],

  mergeSending: ["合并发送", "Merged sending"],
  mergeConsecutive: ["合并连续消息", "Merge consecutive messages"],
  mergeConsecutiveDescription: ["连续发送短消息时，停顿后合成一条消息交给 AI；持续发送时最长等待 15 秒。", "When you keep sending short messages, they are combined into one message for the AI after a pause; it waits at most 15 seconds while you keep typing."],
  mergeWait: ["等待 {0} 秒后发送", "Send after waiting {0} seconds"],

  typingSpeed: ["打字速度", "Typing speed"],
  typingRate: ["每秒约 {0} 个字符", "About {0} characters per second"],
  fast: ["快", "Fast"],
  slow: ["慢", "Slow"],
  charDelayDetail: ["每字符延迟 {0} 毫秒。首句立即显示，后续句子按长度等待，单句最多 3 秒。", "Delay of {0} ms per character. The first sentence shows immediately; later sentences wait by length, up to 3 seconds each."],

  removeTrailingPunctuation: ["移除句末标点", "Remove trailing punctuation"],
  removePunctuation: ["移除标点", "Remove punctuation"],
  removePunctuationDescription: ["去掉每句末尾的句号、问号和感叹号，保留链接与代码。", "Removes trailing periods, question marks and exclamation marks while keeping links and code."],

  customPrompt: ["自定义 Waifu 提示词", "Custom Waifu prompt"],
  customPromptDescription: ["自定义 Waifu 模式附加提示词。", "Custom additional prompt for Waifu mode."],
  additionalPromptLabel: ["附加提示词", "Additional prompt"],
  additionalPromptDescription: ["这段内容会作为 Waifu 模式的额外规则拼接到系统提示词中。", "This text is appended to the system prompt as an extra rule for Waifu mode."],

  stickers: ["表情包", "Stickers"],
  enableStickers: ["启用表情包", "Enable stickers"],
  enableStickersDescription: ["在对话中根据情绪插入表情图片，增强表达效果。", "Inserts sticker images based on emotion during a conversation for stronger expression."],
  availableEmotions: ["可用情绪：{0}", "Available emotions: {0}"],
  manageStickers: ["管理自定义表情包", "Manage custom stickers"],
  manageStickersDescription: ["预览、导入或移除各情绪分类的图片", "Preview, import or remove images for each emotion category"],
  stickersForTarget: ["为「{0}」管理表情图片。AI 会根据情绪从对应分类中选取图片。", "Manage sticker images for \"{0}\". The AI picks images from the matching emotion category."],
  categoryImageCount: ["{0} · {1} 张", "{0} · {1} images"],
  importFromDevice: ["从设备导入图片", "Import images from device"],
  imageUrlLabel: ["图片网址", "Image URL"],
  addImageUrl: ["添加图片网址", "Add image URL"],
  invalidImageUrl: ["请输入 HTTP 或 HTTPS 图片网址", "Enter an HTTP or HTTPS image URL"],
  emojiImageAlt: ["{0}表情 {1}", "{0} sticker {1}"],
  remove: ["移除", "Remove"],

  selfie: ["自拍", "Selfie"],
  enableSelfie: ["启用自拍", "Enable selfies"],
  enableSelfieDescription: ["允许 AI 在你请求自拍时使用已配置的绘图工具。", "Lets the AI use the configured image tool when you ask for a selfie."],
  selfiePromptLabel: ["角色外貌关键词", "Character appearance keywords"],
  selfiePromptDescription: ["这些关键词用于保持自拍中的角色外貌一致。绘图服务需在工具中配置。", "These keywords keep the character's appearance consistent in selfies. The image service must be configured in tools."],

  modeGuide: ["模式说明", "Mode guide"],
  modeGuideDescription: ["普通模式一次显示完整回复；Waifu 模式按句子显示独立气泡。\n智能延迟根据句子长度计算，连续输入可在停顿后合并发送。\n情绪标签自动转为表情图片，思考和工具结果保留各自的展示。\n设置自动保存，下一次回复生效。", "Ordinary mode shows the full reply at once; Waifu mode shows each sentence as its own bubble.\nSmart delay is computed from sentence length, and continuous input can be merged after a pause.\nEmotion tags become sticker images automatically, while thinking and tool results keep their own presentation.\nSettings are saved automatically and apply to the next reply."],

  menuToggleDescription: ["按句子发送气泡，模拟自然聊天节奏", "Send bubbles sentence by sentence to mimic a natural chat rhythm"],
  modelChat: ["模型对话", "Model chat"],
} as const;

export type Label = keyof typeof labels;

/** Selects text using the host locale, defaulting to Chinese. */
export function text(label: Label): string { return labels[label][getLang().startsWith("zh") ? 0 : 1]; }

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
