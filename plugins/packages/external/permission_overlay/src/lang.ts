/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  title: "权限请求",
  subtitle: "AI 助手请求执行以下操作",
  pending: "还有 {n} 项待批准，将依次显示",
  action: "请求的操作",
  tool: "使用的工具",
  parameters: "参数详情",
  deny: "拒绝",
  allow: "允许",
  allowing: "处理中…",
  allowSession: "本次运行始终允许",
  sessionHint: "持续授权仅在本次运行中生效，重启后清除。",
  settingsTitle: "权限悬浮窗",
  settingsDescription: "工具需要批准时，显示一代风格的权限弹窗。聊天中的权限卡片同步可用，任意一处处理后会同时更新。",
  statusChecking: "正在查询悬浮窗状态…",
  unsupported: "当前宿主不支持悬浮窗。",
  permissionMissing: "尚未授予系统悬浮窗权限。授权并返回应用后，会自动显示待批准的请求。",
  readySystem: "已就绪：需要批准时，会在其他应用上方显示权限弹窗。",
  readyApplication: "已就绪：需要批准时，会在 Operit 应用内显示权限弹窗。",
  grant: "授予系统悬浮窗权限",
  refresh: "刷新状态",
  onceHint: "一次允许仅放行当前调用；持续授权会记住这个工具，作用于本次运行中的所有聊天，重启后清除。",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  title: "Permission request",
  subtitle: "The assistant is requesting to run the following action",
  pending: "{n} more awaiting approval, shown one by one",
  action: "Requested action",
  tool: "Tool used",
  parameters: "Parameter details",
  deny: "Deny",
  allow: "Allow",
  allowing: "Processing…",
  allowSession: "Always allow this run",
  sessionHint: "Persistent grants apply only to this run and are cleared after a restart.",
  settingsTitle: "Permission Overlay",
  settingsDescription: "Shows a classic permission dialog when a tool needs approval. The permission cards in chat stay in sync, and responding in either place updates both.",
  statusChecking: "Checking overlay status…",
  unsupported: "Floating windows are not supported on this host.",
  permissionMissing: "System overlay permission has not been granted. After granting it and returning to the app, pending requests appear automatically.",
  readySystem: "Ready: when approval is needed, the permission dialog appears above other apps.",
  readyApplication: "Ready: when approval is needed, the permission dialog appears inside the Operit app.",
  grant: "Grant system overlay permission",
  refresh: "Refresh status",
  onceHint: "Allowing once clears only the current call; a persistent grant remembers this tool for every chat in this run and is cleared after a restart.",
};

const ru: Messages = {
  title: "Запрос разрешения",
  subtitle: "ИИ запрашивает разрешение на действие",
  pending: "В очереди на подтверждение: {n}. Запросы показываются по одному.",
  action: "Запрошенное действие",
  tool: "Инструмент",
  parameters: "Параметры",
  deny: "Отклонить",
  allow: "Разрешить",
  allowing: "Обработка…",
  allowSession: "Разрешать до конца запуска",
  sessionHint: "Разрешение действует только до перезапуска приложения.",
  settingsTitle: "Окно разрешений",
  settingsDescription: "Показывать запросы инструментов во всплывающем окне. Карточка в чате остаётся доступной; ответ в одном месте сразу обновит другое.",
  statusChecking: "Проверка состояния всплывающего окна…",
  unsupported: "Эта платформа не поддерживает плавающие окна.",
  permissionMissing: "Разрешение на показ поверх окон не выдано. После выдачи вернитесь в приложение: ожидающие запросы появятся автоматически.",
  readySystem: "Готово: запросы разрешения будут показаны поверх других приложений.",
  readyApplication: "Готово: запросы разрешения будут показаны в Operit.",
  grant: "Разрешить показ поверх других приложений",
  refresh: "Обновить состояние",
  onceHint: "Однократное разрешение действует для одного вызова. Разрешение до конца запуска применяется к этому инструменту во всех чатах и сбрасывается при перезапуске.",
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
