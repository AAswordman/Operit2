/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  title: "AI 分段对话",
  toggleDescription: "仅展示 AI 主动发布的消息，内部记录保留在子对话中。使用前请关闭本聊天的 Waifu。",
  loadingSettings: "正在加载对话配置…",
  untitledConversation: "未命名对话",
  enableSegmentedChat: "启用分段对话",
  segmentedChatHint: "AI 在原始子对话中正常运行，自主决定向主对话展示哪些内容、分成几段。首次启用会复制已有对话记录。",
  presentationChatIdLine: "展示对话 ID：{0}\n内部执行对话 ID：{1}",
  notConnected: "尚未连接",
  presentationPrompt: "展示提示词",
  charDelayLabel: "每字延迟（0～150 毫秒）",
  segmentDelayHint: "AI 可以为每段单独指定等待时间，最多 3 秒。未指定时使用每字延迟；首段立即展示。",
  saveSettings: "保存配置",
  viewOriginal: "查看原始子对话",
  reconnectInternal: "重新连接内部对话",
  reconnectHint: "重新连接会保留旧内部记录，并从当前展示历史建立新的内部对话；旧内部独有内容不会复制。仅在连接损坏时使用。",
  back: "返回",
  removeSettings: "移除配置",
  removeConfirmTitle: "移除分段对话配置？",
  removeConfirmBody: "当前回复会停止。主对话和原始子对话均保留。",
  remove: "移除",
  cancel: "取消",
  introTitle: "让 AI 决定如何回复",
  introBody: "选择一个对话后，AI 自主组织面向用户的消息，并逐段展示。完整的模型回复、思考和工具记录保留在“原始对话”子对话中。",
  refreshStatus: "刷新状态",
  segmentedOn: "分段对话已启用",
  segmentedOff: "分段对话已关闭",
  editSettings: "编辑配置",
  stopReply: "停止回复",
  addConversation: "添加对话",
  searchConversations: "搜索对话",
  noCandidates: "没有可添加的对话。",
  recentReplies: "最近回复",
  taskSummary: "{0} · 已展示 {1} 段",
  attachmentMessage: "附件消息",
  statusQueued: "等待回复",
  statusRunning: "正在回复",
  statusCompleted: "已完成",
  statusFailed: "失败",
  statusInterrupted: "已停止",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  title: "AI Segmented Chat",
  toggleDescription: "Only show messages explicitly published by AI; keep internal records in a child chat. Disable Waifu for this chat.",
  loadingSettings: "Loading conversation settings…",
  untitledConversation: "Untitled conversation",
  enableSegmentedChat: "Enable segmented chat",
  segmentedChatHint: "AI keeps running in the original sub-conversation and decides what to show in the main conversation, in how many segments. Enabling this copies the existing conversation once.",
  presentationChatIdLine: "Presentation chat ID: {0}\nInternal execution chat ID: {1}",
  notConnected: "Not connected yet",
  presentationPrompt: "Presentation prompt",
  charDelayLabel: "Delay per character (0-150 ms)",
  segmentDelayHint: "AI can set a per-segment delay of up to 3 seconds. Without one the per-character delay applies; the first segment shows immediately.",
  saveSettings: "Save settings",
  viewOriginal: "View original sub-conversation",
  reconnectInternal: "Reconnect internal conversation",
  reconnectHint: "Reconnecting keeps the old internal records and builds a new internal conversation from the current presentation history; content unique to the old internal conversation is not copied. Use this only when the connection is broken.",
  back: "Back",
  removeSettings: "Remove settings",
  removeConfirmTitle: "Remove segmented chat settings?",
  removeConfirmBody: "The current reply stops. Both the main and the original sub-conversation are kept.",
  remove: "Remove",
  cancel: "Cancel",
  introTitle: "Let AI decide how to reply",
  introBody: "After you pick a conversation, AI organises the user-facing messages and shows them segment by segment. The full model reply, reasoning and tool log stay in the original sub-conversation.",
  refreshStatus: "Refresh status",
  segmentedOn: "Segmented chat is on",
  segmentedOff: "Segmented chat is off",
  editSettings: "Edit settings",
  stopReply: "Stop reply",
  addConversation: "Add conversation",
  searchConversations: "Search conversations",
  noCandidates: "No conversations can be added.",
  recentReplies: "Recent replies",
  taskSummary: "{0} · shown {1} segments",
  attachmentMessage: "Attachment message",
  statusQueued: "Queued",
  statusRunning: "Replying",
  statusCompleted: "Completed",
  statusFailed: "Failed",
  statusInterrupted: "Stopped",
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
