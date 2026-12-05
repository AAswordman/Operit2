/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  starting: "正在启动",
  running: "运行中",
  completed: "已完成",
  cancelled: "已取消",
  failed: "执行失败",
  closing: "正在关闭",
  closed: "已关闭",
  interrupted: "观察已中断",
  title: "子代理",
  activeRuns: "运行中",
  history: "查看任务历史",
  hideClosed: "隐藏已结束任务",
  expand: "展开子代理",
  collapse: "收起子代理",
  close: "关闭子代理",
  conversationTitle: "子代理会话",
  turn: "第 {0} 轮",
  reading: "正在读取…",
  readingDetail: "正在读取子代理…",
  processing: "正在处理…",
  sendNew: "发送新指令",
  interruptSend: "打断并发送",
  followup: "给子代理发送新指令",
  expandInput: "展开输入框",
  collapseInput: "收起输入框",
  waiting: "等待中…",
  waitSeconds: "等待 30 秒",
  waitNotice: "已等待 30 秒，任务仍在运行，可以继续等待。",
  waitEnded: "观察的轮次已结束。",
  interruptHint: "打断当前任务并发送新指令",
  sendHint: "发送新指令",
  settingsScope: "设置应用于当前空间中的所有聊天。",
  concurrency: "并发执行",
  concurrencyLabel: "同时运行的子代理",
  concurrencyHint: "所有聊天及嵌套任务共享名额。调低上限不会中断正在运行的任务。",
  readStatus: "正在读取运行状态…",
  runningSummary: "运行或启动中",
  available: "可用",
  refreshStatus: "刷新运行状态",
  taskBehavior: "任务行为",
  allowNested: "允许子代理继续分派",
  allowNestedHint: "关闭后，已有子代理不能再创建下一级任务。",
  defaultWait: "默认等待时间",
  defaultWaitHint: "主代理未指定等待时间时使用；超时不会停止子代理。",
  seconds: "秒",
  chatDisplay: "聊天显示",
  expandPanel: "默认展开任务列表",
  expandPanelHint: "有运行中任务时，在聊天输入框上方显示任务详情。",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  starting: "Starting",
  running: "Running",
  completed: "Completed",
  cancelled: "Cancelled",
  failed: "Failed",
  closing: "Closing",
  closed: "Closed",
  interrupted: "Observation interrupted",
  title: "Subagents",
  activeRuns: "running",
  history: "View task history",
  hideClosed: "Hide finished tasks",
  expand: "Expand subagents",
  collapse: "Collapse subagents",
  close: "Close subagent",
  conversationTitle: "Subagent conversation",
  turn: "Turn {0}",
  reading: "Reading…",
  readingDetail: "Reading subagent…",
  processing: "Processing…",
  sendNew: "Send new instruction",
  interruptSend: "Interrupt and send",
  followup: "Send a new instruction to the subagent",
  expandInput: "Expand input",
  collapseInput: "Collapse input",
  waiting: "Waiting…",
  waitSeconds: "Wait 30 seconds",
  waitNotice: "Waited 30 seconds; the task is still running, so you can keep waiting.",
  waitEnded: "The observed turn has ended.",
  interruptHint: "Interrupt the current task and send a new instruction",
  sendHint: "Send a new instruction",
  settingsScope: "Settings apply to every chat in the current space.",
  concurrency: "Concurrency",
  concurrencyLabel: "Concurrent subagents",
  concurrencyHint: "All chats and nested tasks share the slots. Lowering the limit does not interrupt running tasks.",
  readStatus: "Reading run status…",
  runningSummary: "Running or starting",
  available: "available",
  refreshStatus: "Refresh run status",
  taskBehavior: "Task behavior",
  allowNested: "Allow subagents to delegate further",
  allowNestedHint: "When off, existing subagents can no longer create nested tasks.",
  defaultWait: "Default wait time",
  defaultWaitHint: "Used when the main agent does not specify a wait; a timeout does not stop the subagent.",
  seconds: "s",
  chatDisplay: "Chat display",
  expandPanel: "Expand the task list by default",
  expandPanelHint: "Shows task details above the chat input while tasks are running.",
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
