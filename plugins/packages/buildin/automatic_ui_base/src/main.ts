import { pointCursor, attachVoice, detachVoice, voiceInput, beginOperation, completeOperation, onAppLifecycle, onChatState, onToolLifecycle, INDICATOR_ROUTE } from "./indicator";
import { indicatorScreen } from "./ui";
import { automationMode } from "./freefall";
import { quickScreen, QUICK_ROUTE } from "./quick";

export { voiceInput, onAppLifecycle, onChatState, onToolLifecycle, indicatorScreen, quickScreen };

// Registration capture and runtime execution use different engines. IPC loads
// this module without invoking registerToolPkg, so handlers belong at module scope.
ToolPkg.ipc.on<{ chatId: string; windowId?: string | null; sourceBounds?: string }, void>("ui_automation.begin", ({ chatId, windowId, sourceBounds }) => beginOperation(chatId, windowId, sourceBounds));
ToolPkg.ipc.on<Parameters<typeof pointCursor>[0], void>("ui_automation.cursor", pointCursor);
ToolPkg.ipc.on<{ chatId: string; closeWindows?: boolean }, void>("ui_automation.complete", ({ chatId, closeWindows }) => completeOperation(chatId, closeWindows));

ToolPkg.ipc.on<{ chatId: string; id: string }, string>("ui_automation.attach", ({ chatId, id }) => attachVoice(chatId, id));
ToolPkg.ipc.on<{ chatId: string; id: string; history?: string; target?: string }, void>("ui_automation.detach", ({ chatId, id, history, target }) => detachVoice(chatId, id, history, target));

const TOGGLE_ID = "ui_automation.tools";
const title = { zh: "UI 自动化", en: "UI Automation", ru: "Управление интерфейсом" };

/** Reads the controller and screen status without capturing content or changing focus. */
async function menuDescription(locale: keyof typeof title): Promise<string> {
  const [mode, screen] = await Promise.allSettled([automationMode(), Tools.UI.listWindows()]);
  const labels = {
    zh: { fast: "快速模式", serial: "普通模式", noModel: "模型不可用", noScreen: "无法访问界面",
      selected: "正在使用虚拟屏", open: "虚拟屏已打开", available: "虚拟屏可用", needsOverlay: "虚拟屏需悬浮窗权限", unavailable: "仅主屏幕" },
    en: { fast: "Fast mode", serial: "Standard mode", noModel: "Model unavailable", noScreen: "UI unavailable",
      selected: "Virtual screen in use", open: "Virtual screen open", available: "Virtual screen available", needsOverlay: "Overlay permission needed", unavailable: "Main screen only" },
    ru: { fast: "Быстрый режим", serial: "Обычный режим", noModel: "Модель недоступна", noScreen: "Нет доступа к экрану",
      selected: "Виртуальный экран выбран", open: "Виртуальный экран открыт", available: "Виртуальный экран доступен", needsOverlay: "Нужно разрешение на наложение", unavailable: "Только основной экран" },
  }[locale];
  const modeText = mode.status === "fulfilled" ? labels[mode.value.mode] : labels.noModel;
  if (screen.status === "rejected") return modeText + " · " + labels.noScreen;
  const { virtualDisplay, windows } = screen.value;
  if (virtualDisplay === undefined) {
    const count = windows.length;
    return modeText + " · " + { zh: count + " 个窗口", en: "Windows: " + count, ru: "Окон: " + count }[locale];
  }
  return modeText + " · " + labels[virtualDisplay];
}

/** Toggles the shared tool subpackage while keeping its details and menu hook available. */
export async function onInputMenuToggle(event: ToolPkg.InputMenuToggleHookEvent): Promise<ToolPkg.InputMenuToggleObjectResult | null> {
  const { action, toggleId } = event.eventPayload;
  if (action !== "create" && !(action === "toggle" && toggleId === TOGGLE_ID)) return null;
  const details = JSON.parse(await Tools.SoftwareSettings.exec(["--json", "package", "show", "com.operit.ui_automation"]));
  const tools = details.subpackages.find((item: { subpackageId: string }) => item.subpackageId === "Automatic_ui_base");
  if (action === "toggle") {
    await Tools.SoftwareSettings.exec(["--json", "package", tools.enabled ? "disable" : "enable", tools.packageName]);
    return null;
  }
  const lang = getLang().split(/[-_]/)[0];
  const locale = lang === "zh" || lang === "ru" ? lang : "en";
  return { toggles: [{ id: TOGGLE_ID, title: title[locale], description: await menuDescription(locale),
    icon: "TouchApp", slot: "tools", refreshOnRead: true, isChecked: tools.enabled }] };
}

/** Registers the plugin-owned surfaces and their runtime hooks. */
export function registerToolPkg(): boolean {
  ToolPkg.registerInputMenuTogglePlugin({ id: TOGGLE_ID, function: onInputMenuToggle });
  ToolPkg.registerApi({ name: "chat.voice.input", function: voiceInput });
  ToolPkg.registerUiRoute({ id: "quick", route: QUICK_ROUTE, runtime: "compose_dsl", screen: quickScreen, title });
  ToolPkg.registerNavigationEntry({ id: "quick", route: QUICK_ROUTE, title, surface: "toolbox", icon: "TouchApp", order: 165 });
  ToolPkg.registerUiRoute({
    id: "indicator", route: INDICATOR_ROUTE, runtime: "compose_dsl", screen: indicatorScreen,
    title: { zh: "自动化运行提示", en: "Automation activity", ru: "Активность автоматизации" },
  });
  for (const event of ["application_on_foreground", "application_on_background", "application_on_terminate"] as const) {
    ToolPkg.registerAppLifecycleHook({ id: event, event, function: onAppLifecycle });
  }
  ToolPkg.registerToolLifecycleHook({ id: "track-automation", function: onToolLifecycle });
  ToolPkg.registerChatRuntimeHook({ id: "finish-automation", function: onChatState });
  return true;
}
