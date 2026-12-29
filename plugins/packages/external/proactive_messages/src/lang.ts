/** Settings, schedule receipts and controls in the three plugin locales. */
const zh = {
  title: "AI 主动消息", overview: "主动消息", rules: "对话规则", activity: "计划与记录", picker: "选择对话",
  create: "新建规则", edit: "编辑规则", cancel: "取消", back: "返回", retry: "重试", loading: "正在读取主动消息设置…",
  today: "今天", monthDay: "{0}月{1}日", nextSend: "下次发送", nextCheck: "下次检查", waiting: "等待安排",
  waitingForYou: "等你发消息", paused: "已达到未回复上限，你发消息后会重新计时。", off: "已关闭", allOff: "所有规则已关闭",
  summary: "{0} 个对话 · {1} 个已开启", pendingCount: "{0} 条待处理", noPending: "暂无待处理计划",
  addFirst: "添加第一个对话", intro: "选一个对话，设置你多久没发消息时，让 AI 主动联系你。",
  add: "添加对话", limit: "已达 8 个对话上限", uninstall: "停用或卸载插件前，请先关闭规则，以撤销已预约的消息。",
  search: "搜索对话", empty: "还没有对话。创建对话后，再来添加规则。", allAdded: "所有对话都已配置规则。",
  noMatches: "没有匹配的对话，试试其他关键词。", previous: "上一页", next: "下一页",
  enabled: "启用主动消息", trigger: "触发方式", idle: "空闲后联系", interval: "定时联系",
  idleHint: "从保存时开始等待。你在这个对话里每发一条消息，等待时间就重新计算。",
  intervalHint: "按间隔检查。即使你刚发过消息，也会按原计划联系你。",
  idleMinutes: "多久没发消息（1～10080 分钟）", min: "{0} 分钟", idleSummary: "空闲 {0} 分钟 · 最多 {1} 条",
  intervalSummary: "每 {0} 分钟", chance: "{0}% 触发", cadence: "联系频率", probability: "触发概率（%）",
  maxUnanswered: "未回复时最多发几条", repeatInterval: "再次检查间隔（1～10080 分钟）", fixedInterval: "固定间隔（1～10080 分钟）",
  repeatHint: "没抽中或发出后你还没回复时，按这个间隔再检查。达到上限就停止。",
  random: "随机延迟上限（0～10080 分钟）", randomHint: "每次检查随机多等 0～{0} 分钟。",
  preparation: "消息准备", prepareEarly: "提前预约", earlyHint: "提前生成一条，方便退到后台后发送。你发消息会撤销预约，已消耗的模型额度不会返还。",
  waitHint: "等空闲时间到了才在前台生成，预留 1 分钟发送。退到后台后，回到前台再检查。",
  prepareCount: "提前准备次数", content: "消息内容", prompt: "提示词",
  context: "沿用这个对话的角色、模型、记忆和上下文。保存会撤销旧预约并重新计时。",
  working: "处理中…", save: "保存规则", remove: "删除规则", confirm: "删除这条规则？", removeHint: "这个对话已预约的消息也会撤销。", delete: "删除",
  preparing: "正在准备", ready: "待准备", scheduling: "正在预约", scheduled: "系统已预约", delivering: "正在发送",
  delivered: "已写入对话", skipped: "已跳过", failed: "失败", cancelled: "已撤销", invalidated: "上下文已变化",
  check: "检查并补充计划", refresh: "刷新", pending: "待处理", history: "最近记录", noJobs: "还没有预约或发送记录。",
  historyHint: "“已写入对话”表示消息已保存。系统通知的状态单独显示。",
  notificationFailed: "通知失败：{0}", registered: "系统已接受通知请求，实际展示由系统决定。", attempted: "已请求通知，等待系统确认。",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  title: "AI Proactive Messages", overview: "Proactive messages", rules: "Chat rules", activity: "Schedule and history", picker: "Choose a chat",
  create: "New rule", edit: "Edit rule", cancel: "Cancel", back: "Back", retry: "Retry", loading: "Loading settings…",
  today: "Today", monthDay: "{0}/{1}", nextSend: "Next send", nextCheck: "Next check", waiting: "Waiting to schedule",
  waitingForYou: "Waiting for you", paused: "The limit has been reached. Send a message to restart the timer.", off: "Off", allOff: "All rules are off",
  summary: "{0} chats · {1} on", pendingCount: "{0} pending", noPending: "No pending plans",
  addFirst: "Add your first chat", intro: "Choose a chat and how long the AI should wait before reaching out.",
  add: "Add chat", limit: "Limit of 8 chats reached", uninstall: "Turn rules off before disabling or uninstalling the plugin to cancel scheduled messages.",
  search: "Search chats", empty: "Create a chat before adding a rule.", allAdded: "Every chat already has a rule.",
  noMatches: "No matching chats. Try another keyword.", previous: "Previous", next: "Next",
  enabled: "Enable proactive messages", trigger: "When to reach out", idle: "After inactivity", interval: "On a timer",
  idleHint: "The wait starts when you save. Each message you send in this chat restarts it.",
  intervalHint: "The timer keeps running even if you have just sent a message.",
  idleMinutes: "Wait after your message (1–10080 min)", min: "{0} min", idleSummary: "After {0} min · Up to {1} messages",
  intervalSummary: "Every {0} min", chance: "{0}% chance", cadence: "Frequency", probability: "Trigger probability (%)",
  maxUnanswered: "Max without a reply", repeatInterval: "Check again after (1–10080 min)", fixedInterval: "Fixed interval (1-10080 minutes)",
  repeatHint: "Check again after a missed draw or an unanswered message. Checks stop at the limit.",
  random: "Max random delay (0–10080 min)", randomHint: "Each check waits an extra 0–{0} minutes at random.",
  preparation: "Preparation", prepareEarly: "Schedule in advance", earlyHint: "Prepare one message for background delivery. Your next message cancels it, but generation still uses model credits.",
  waitHint: "Generate in the foreground once the wait is over. Allow one minute for delivery. Checks resume when you return.",
  prepareCount: "Checks to prepare ahead", content: "Message content", prompt: "Prompt",
  context: "Uses this chat’s character, model, memory and context. Saving cancels existing plans and restarts the timer.",
  working: "Working…", save: "Save rule", remove: "Delete rule", confirm: "Delete this rule?", removeHint: "Scheduled messages for this chat will also be cancelled.", delete: "Delete",
  preparing: "Preparing", ready: "Ready to prepare", scheduling: "Scheduling", scheduled: "Scheduled by the system", delivering: "Sending",
  delivered: "Written to chat", skipped: "Skipped", failed: "Failed", cancelled: "Cancelled", invalidated: "Context changed",
  check: "Check and prepare", refresh: "Refresh", pending: "Pending", history: "Recent history", noJobs: "No schedules or history yet.",
  historyHint: "Written to chat means the message was saved. Notification status is shown separately.",
  notificationFailed: "Notification failed: {0}", registered: "The system accepted the notification request and controls when it appears.", attempted: "Notification requested. Waiting for confirmation.",
};

const ru: Messages = {
  title: "Инициативные сообщения ИИ", overview: "Инициативные сообщения", rules: "Правила чатов", activity: "Планы и история", picker: "Выберите чат",
  create: "Новое правило", edit: "Изменить правило", cancel: "Отмена", back: "Назад", retry: "Повторить", loading: "Загрузка настроек…",
  today: "Сегодня", monthDay: "{1}.{0}", nextSend: "Следующая отправка", nextCheck: "Следующая проверка", waiting: "Ожидание плана",
  waitingForYou: "Ждём вашего сообщения", paused: "Лимит достигнут. Напишите в чат, чтобы возобновить отсчёт.", off: "Выключено", allOff: "Все правила отключены",
  summary: "Чатов: {0} · Включено: {1}", pendingCount: "В очереди: {0}", noPending: "Очередь пуста",
  addFirst: "Добавить первый чат", intro: "Выберите чат и укажите, через какое время после вашего сообщения ИИ может написать первым.",
  add: "Добавить чат", limit: "Достигнут лимит в 8 чатов", uninstall: "Перед отключением или удалением плагина выключите правила, чтобы отменить запланированные сообщения.",
  search: "Поиск чатов", empty: "Сначала создайте чат, затем добавьте правило.", allAdded: "Для всех чатов уже заданы правила.",
  noMatches: "Совпадений нет. Измените запрос.", previous: "Назад", next: "Далее",
  enabled: "Включить инициативные сообщения", trigger: "Когда писать", idle: "После паузы", interval: "По таймеру",
  idleHint: "Отсчёт начинается после сохранения. Каждое ваше сообщение в этом чате запускает его заново.",
  intervalHint: "Таймер продолжает работать, даже если вы только что написали в чат.",
  idleMinutes: "Пауза после вашего сообщения (1–10080 мин.)", min: "{0} мин", idleSummary: "После паузы {0} мин · До {1} сообщ.",
  intervalSummary: "Каждые {0} мин", chance: "Вероятность {0}%", cadence: "Частота", probability: "Вероятность (%)",
  maxUnanswered: "Лимит без ответа", repeatInterval: "Повторная проверка (1–10080 мин.)", fixedInterval: "Постоянный интервал (1–10080 мин.)",
  repeatHint: "Повторять проверку, если сообщение не было отправлено или осталось без ответа. При достижении лимита проверки прекратятся.",
  random: "Макс. случайная задержка (0–10080 мин.)", randomHint: "Перед каждой проверкой добавляется от 0 до {0} минут.",
  preparation: "Подготовка", prepareEarly: "Планировать заранее", earlyHint: "Подготовить одно сообщение для отправки в фоне. Ваше сообщение отменит отправку, но затраты на генерацию сохранятся.",
  waitHint: "Генерация начнётся после паузы в открытом приложении. На отправку отводится минута. Проверки возобновятся при возврате.",
  prepareCount: "Проверок заранее", content: "Содержание сообщения", prompt: "Инструкция",
  context: "Используются персонаж, модель, память и контекст чата. Сохранение отменит прежние планы и запустит отсчёт заново.",
  working: "Обработка…", save: "Сохранить правило", remove: "Удалить правило", confirm: "Удалить это правило?", removeHint: "Запланированные сообщения этого чата тоже будут отменены.", delete: "Удалить",
  preparing: "Подготовка", ready: "Ожидает подготовки", scheduling: "Планирование", scheduled: "Запланировано системой", delivering: "Отправка",
  delivered: "Сохранено в чате", skipped: "Пропущено", failed: "Ошибка", cancelled: "Отменено", invalidated: "Контекст изменился",
  check: "Проверить и подготовить", refresh: "Обновить", pending: "В очереди", history: "Недавние записи", noJobs: "Планов и записей пока нет.",
  historyHint: "«Сохранено в чате» означает, что сообщение записано. Состояние уведомления показано отдельно.",
  notificationFailed: "Ошибка уведомления: {0}", registered: "Система приняла запрос уведомления и управляет его показом.", attempted: "Уведомление запрошено. Ожидается подтверждение.",
};

const messages: Record<string, Messages> = { zh, en, ru };

/** Resolves the host language once for the current render. */
export function lang(locale: string): Messages {
  const code = (locale || "").trim().toLowerCase().replace(/_/g, "-");
  return messages[code] ?? messages[code.split("-")[0]] ?? en;
}

/** Fills positional placeholders with literal text. */
export function format(template: string, ...values: (string | number)[]): string {
  return values.reduce<string>((m, v, i) => m.replace(`{${i}}`, () => String(v)), template);
}
