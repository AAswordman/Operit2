import type { AgentStatus } from "../model.js";

export const CONVERSATION_ROUTE = "toolpkg:com.operit.subagents:ui:conversation";

/** Maps authored text to Chinese and English; every non-Chinese host locale reads the English entry. */
const labels = {
  starting: ["正在启动", "Starting"],
  running: ["运行中", "Running"],
  completed: ["已完成", "Completed"],
  cancelled: ["已取消", "Cancelled"],
  failed: ["执行失败", "Failed"],
  closing: ["正在关闭", "Closing"],
  closed: ["已关闭", "Closed"],
  interrupted: ["观察已中断", "Observation interrupted"],
  title: ["子代理", "Subagents"],
  activeRuns: ["运行中", "running"],
  history: ["查看任务历史", "View task history"],
  hideClosed: ["隐藏已结束任务", "Hide finished tasks"],
  expand: ["展开子代理", "Expand subagents"],
  collapse: ["收起子代理", "Collapse subagents"],
  close: ["关闭子代理", "Close subagent"],
  conversationTitle: ["子代理会话", "Subagent conversation"],
  turn: ["第 {0} 轮", "Turn {0}"],
  reading: ["正在读取…", "Reading…"],
  readingDetail: ["正在读取子代理…", "Reading subagent…"],
  processing: ["正在处理…", "Processing…"],
  sendNew: ["发送新指令", "Send new instruction"],
  interruptSend: ["打断并发送", "Interrupt and send"],
  followup: ["给子代理发送新指令", "Send a new instruction to the subagent"],
  expandInput: ["展开输入框", "Expand input"],
  collapseInput: ["收起输入框", "Collapse input"],
  waiting: ["等待中…", "Waiting…"],
  waitSeconds: ["等待 30 秒", "Wait 30 seconds"],
  waitNotice: ["已等待 30 秒，任务仍在运行，可以继续等待。", "Waited 30 seconds; the task is still running, so you can keep waiting."],
  waitEnded: ["观察的轮次已结束。", "The observed turn has ended."],
  interruptHint: ["打断当前任务并发送新指令", "Interrupt the current task and send a new instruction"],
  sendHint: ["发送新指令", "Send a new instruction"],
  settingsScope: ["设置应用于当前空间中的所有聊天。", "Settings apply to every chat in the current space."],
  concurrency: ["并发执行", "Concurrency"],
  concurrencyLabel: ["同时运行的子代理", "Concurrent subagents"],
  concurrencyHint: ["所有聊天及嵌套任务共享名额。调低上限不会中断正在运行的任务。", "All chats and nested tasks share the slots. Lowering the limit does not interrupt running tasks."],
  readStatus: ["正在读取运行状态…", "Reading run status…"],
  runningSummary: ["运行或启动中", "Running or starting"],
  available: ["可用", "available"],
  refreshStatus: ["刷新运行状态", "Refresh run status"],
  taskBehavior: ["任务行为", "Task behavior"],
  allowNested: ["允许子代理继续分派", "Allow subagents to delegate further"],
  allowNestedHint: ["关闭后，已有子代理不能再创建下一级任务。", "When off, existing subagents can no longer create nested tasks."],
  defaultWait: ["默认等待时间", "Default wait time"],
  defaultWaitHint: ["主代理未指定等待时间时使用；超时不会停止子代理。", "Used when the main agent does not specify a wait; a timeout does not stop the subagent."],
  seconds: ["秒", "s"],
  chatDisplay: ["聊天显示", "Chat display"],
  expandPanel: ["默认展开任务列表", "Expand the task list by default"],
  expandPanelHint: ["有运行中任务时，在聊天输入框上方显示任务详情。", "Shows task details above the chat input while tasks are running."],
} as const;

type Label = keyof typeof labels;

/** Selects user-facing text using the host locale; any non-Chinese locale reads English. */
export function text(label: Label): string {
  return labels[label][getLang().startsWith("zh") ? 0 : 1];
}

/** Fills positional {0}, {1}… placeholders without treating values as replacement patterns. */
export function format(label: Label, ...values: (string | number)[]): string {
  return values.reduce<string>((message, value, index) => message.replace(`{${index}}`, () => String(value)), text(label));
}

export const statusIcons: Record<AgentStatus, string> = {
  starting: "hourglassEmpty", running: "playArrow", completed: "checkCircle",
  cancelled: "cancel", failed: "errorOutline", closing: "hourglassEmpty",
  closed: "close", interrupted: "pause",
};

