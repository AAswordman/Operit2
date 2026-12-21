/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  title: "AI 分段对话",
  queuedInput: "消息已排队，上一轮结束后发送。",
  unpublished: "AI 未发布消息，可在分段对话设置中查看原始记录。",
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
  queuedInput: "Message queued until the current reply finishes.",
  unpublished: "No messages published. View the original chat in Segmented Chat settings.",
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

const ru: Messages = {
  title: "Ответы по репликам",
  queuedInput: "Сообщение в очереди до завершения текущего ответа.",
  unpublished: "ИИ не опубликовал сообщения. Откройте исходный чат в настройках плагина.",
  toggleDescription: "Показывать только сообщения, опубликованные ИИ. Служебная история останется в дочернем чате. Отключите Waifu для этого чата.",
  loadingSettings: "Загрузка настроек чата…",
  untitledConversation: "Чат без названия",
  enableSegmentedChat: "Включить ответы по репликам",
  segmentedChatHint: "ИИ продолжает работу в исходном дочернем чате и решает, что показать в основном и на сколько реплик разбить ответ. При включении текущий чат копируется один раз.",
  presentationChatIdLine: "ID основного чата: {0}\nID внутреннего чата: {1}",
  notConnected: "Ещё не подключено",
  presentationPrompt: "Инструкция для показа реплик",
  charDelayLabel: "Задержка на символ (0–150 мс)",
  segmentDelayHint: "ИИ может задать задержку для каждой реплики до 3 секунд. В остальных случаях она зависит от длины текста. Первая реплика появляется сразу.",
  saveSettings: "Сохранить настройки",
  viewOriginal: "Открыть исходный дочерний чат",
  reconnectInternal: "Восстановить связь с внутренним чатом",
  reconnectHint: "Старая внутренняя история сохранится. Новый внутренний чат создаётся из истории основного; записи, которые есть только в старом внутреннем чате, не копируются. Используйте, только если связь нарушена.",
  back: "Вернуться",
  removeSettings: "Удалить настройки",
  removeConfirmTitle: "Удалить настройки ответов по репликам?",
  removeConfirmBody: "Текущий ответ остановится. Основной и исходный дочерний чаты сохранятся.",
  remove: "Убрать",
  cancel: "Отмена",
  introTitle: "Позволить ИИ выбирать формат ответа",
  introBody: "Выберите чат. ИИ разобьёт предназначенный для вас текст на реплики. Полный ответ модели, рассуждения и вызовы инструментов останутся в исходном дочернем чате.",
  refreshStatus: "Обновить состояние",
  segmentedOn: "Ответы по репликам включены",
  segmentedOff: "Ответы по репликам выключены",
  editSettings: "Изменить настройки",
  stopReply: "Остановить ответ",
  addConversation: "Добавить чат",
  searchConversations: "Поиск чатов",
  noCandidates: "Нет чатов для добавления.",
  recentReplies: "Последние ответы",
  taskSummary: "{0} · Реплик показано: {1}",
  attachmentMessage: "Сообщение с вложением",
  statusQueued: "В очереди",
  statusRunning: "Подготовка ответа",
  statusCompleted: "Завершено",
  statusFailed: "Ошибка",
  statusInterrupted: "Остановлено",
};

const messages: Record<string, Messages> = { zh, en, ru };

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
