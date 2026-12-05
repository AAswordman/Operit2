/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  moodWorking: "正在执行",
  moodThinking: "正在思考",
  moodApproval: "等待批准",
  moodCompleted: "任务完成",
  moodIdle: "空闲待命",
  moodError: "需要处理",
  standingBy: "随时待命",
  pendingApprovals: "{0} 项待批准",
  pendingApprovalsWithTool: "{0} 项待批准 · {1}",
  completeMessage: "任务完成啦",
  actionWithTool: "执行 {0}",
  taskDone: "已完成",
  taskConnecting: "连接中",
  taskThinking: "思考中",
  taskSummarizing: "整理上下文",
  taskWorking: "处理中",
  roundLabel: "第 {0} 轮",
  progressWithRound: "{0} · {1}",
  currentTask: "当前任务",
  approvalLineRound: "{0} · 待批准 · {1}",
  approvalLineTool: "待批准 · {0}",
  taskCountSuffix: " · 共 {0} 个任务",
  petDescription: "{0}，点击查看任务，按住拖动",
  collapse: "收起",
  switchToThisChat: "切换到此对话",
  deny: "拒绝",
  allowOnce: "允许一次",
  switchToChat: "切换到对应对话",
  hideTaskCat: "隐藏任务猫",
  readingStatus: "正在读取状态…",
  scopeSystem: "系统悬浮 · 可显示在其他应用上方",
  scopeApplication: "应用内悬浮 · 离开 Operit 后不可见",
  overlayUnsupported: "当前宿主不支持悬浮窗",
  permissionNeeded: "需要授予系统悬浮权限，授权返回后点击刷新。",
  catVisible: "任务猫已显示",
  readyStatus: "已就绪，将根据后台状态和设置显示",
  settingsTitle: "任务状态猫",
  settingsIntro: "后台敲键盘，完成后休息；等待批准时抬爪，点击猫查看任务和审批。",
  showCat: "显示任务猫",
  hide: "隐藏",
  grantOverlay: "授予系统悬浮权限",
  refresh: "刷新",
  enableCat: "启用任务猫",
  backgroundOnly: "只在 Operit 后台时显示",
  keepIdle: "完成后保留空闲状态",
  size: "大小",
  logicalPixels: "逻辑像素",
  sizeSummary: "{0} · {1} {2}",
  dragHint: "按住拖动；点击查看详情。多任务共用一只猫，待批准请求优先显示。单次完成动作 3 秒后转入空闲。",
  platformHint: "Windows、macOS、Android、X11 使用系统悬浮能力；iOS、Web、OHOS、Wayland 当前只能在应用内显示。后台执行仍受宿主进程生命周期约束。",
  storageHint: "只保存六个无损透明动画 WebP，不携带序列图集和预览副本。",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  moodWorking: "Running",
  moodThinking: "Thinking",
  moodApproval: "Waiting for approval",
  moodCompleted: "Task complete",
  moodIdle: "Idle",
  moodError: "Needs attention",
  standingBy: "Standing by",
  pendingApprovals: "{0} pending approvals",
  pendingApprovalsWithTool: "{0} pending approvals · {1}",
  completeMessage: "Task complete",
  actionWithTool: "Running {0}",
  taskDone: "Done",
  taskConnecting: "Connecting",
  taskThinking: "Thinking",
  taskSummarizing: "Summarizing",
  taskWorking: "Working",
  roundLabel: "Round {0}",
  progressWithRound: "{0} · {1}",
  currentTask: "Current task",
  approvalLineRound: "{0} · Pending approval · {1}",
  approvalLineTool: "Pending approval · {0}",
  taskCountSuffix: " · {0} tasks",
  petDescription: "{0}. Tap to view tasks; press and hold to drag",
  collapse: "Collapse",
  switchToThisChat: "Switch to this chat",
  deny: "Deny",
  allowOnce: "Allow once",
  switchToChat: "Switch to chat",
  hideTaskCat: "Hide task cat",
  readingStatus: "Reading status…",
  scopeSystem: "System overlay · Can appear above other apps",
  scopeApplication: "In-app overlay · Hidden after leaving Operit",
  overlayUnsupported: "Floating windows are unavailable on this host",
  permissionNeeded: "Grant the system overlay permission, then tap Refresh.",
  catVisible: "Task cat is visible",
  readyStatus: "Ready; shown according to background state and settings",
  settingsTitle: "Task Status Cat",
  settingsIntro: "Types away in the background, then rests when done; raises a paw while awaiting approval. Tap the cat to view tasks and approvals.",
  showCat: "Show task cat",
  hide: "Hide",
  grantOverlay: "Grant system overlay permission",
  refresh: "Refresh",
  enableCat: "Enable task cat",
  backgroundOnly: "Only show while Operit is in the background",
  keepIdle: "Keep idle state after completion",
  size: "Size",
  logicalPixels: "logical pixels",
  sizeSummary: "{0} · {1} {2}",
  dragHint: "Press and hold to drag; tap to view details. Multiple tasks share one cat, and pending approvals take priority. A single completed action returns to idle after 3 seconds.",
  platformHint: "Windows, macOS, Android and X11 use the system overlay; iOS, Web, OHOS and Wayland can only show it in-app. Background execution is still bound by the host process lifecycle.",
  storageHint: "Stores only six lossless transparent animated WebPs, with no sprite sheets or preview copies.",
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
  return values.reduce<string>((mu, v, i) => mu.replace(`{${i}}`, () => String(v)), text(label));
}
