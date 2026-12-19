import { pointCursor, attachVoice, detachVoice, voiceInput, beginOperation, completeOperation, onAppLifecycle, onChatState, onToolLifecycle, INDICATOR_ROUTE } from "./indicator";
import { indicatorScreen } from "./ui";
import { quickScreen, QUICK_ROUTE } from "./quick";

export { voiceInput, onAppLifecycle, onChatState, onToolLifecycle, indicatorScreen, quickScreen };

// Registration capture and runtime execution use different engines. IPC loads
// this module without invoking registerToolPkg, so handlers belong at module scope.
ToolPkg.ipc.on<{ chatId: string; windowId?: string | null; sourceBounds?: string; checkOnly?: boolean }, void>("ui_automation.begin", ({ chatId, windowId, sourceBounds, checkOnly }) => beginOperation(chatId, windowId, sourceBounds, checkOnly));
ToolPkg.ipc.on<Parameters<typeof pointCursor>[0], void>("ui_automation.cursor", pointCursor);
ToolPkg.ipc.on<{ chatId: string; closeWindows?: boolean; failed?: boolean }, void>("ui_automation.complete", ({ chatId, closeWindows, failed }) => completeOperation(chatId, closeWindows, failed));

ToolPkg.ipc.on<{ chatId: string; id: string }, string>("ui_automation.attach", ({ chatId, id }) => attachVoice(chatId, id));
ToolPkg.ipc.on<{ chatId: string; id: string; history?: string; target?: string }, void>("ui_automation.detach", ({ chatId, id, history, target }) => detachVoice(chatId, id, history, target));

/** Registers the plugin-owned surfaces and their runtime hooks. */
export function registerToolPkg(): boolean {
  const title = { zh: "UI 自动化", en: "UI Automation", ru: "Управление интерфейсом" };
  ToolPkg.registerApi({ name: "chat.voice.input", function: voiceInput });
  ToolPkg.registerUiRoute({ id: "quick", route: QUICK_ROUTE, runtime: "compose_dsl", screen: quickScreen, title });
  ToolPkg.registerNavigationEntry({ id: "quick", route: QUICK_ROUTE, title, surface: "main_sidebar_plugins", icon: "TouchApp", order: 165 });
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
