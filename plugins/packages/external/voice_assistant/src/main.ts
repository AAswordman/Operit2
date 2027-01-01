import screen from "./assistant.ui.js";
import { ACCESS, ROUTE, WINDOW } from "./assistant.js";
import { strings } from "./strings.js";

const title = { zh: "语音助理", en: "Voice Assistant", fr: "Assistant vocal", ru: "Голосовой помощник" };

/** Routes both entry points to a single system overlay, independent of app visibility. */
export function registerToolPkg(): boolean {
  ToolPkg.registerUiRoute({ id: "assistant", route: ROUTE, runtime: "compose_dsl", title, screen });
  ToolPkg.registerNavigationEntry({ id: "voice", surface: "app_bar", title, icon: "Mic", action: openAssistant });
  ToolPkg.registerNavigationEntry({ id: "assist", surface: "system_assistant", title, action: openAssistant });
  ToolPkg.registerAppLifecycleHook({ id: "resume", event: "application_on_foreground", function: resumePermission });
  return true;
}

/** Presents an explicit permission prompt before the first cross-app session. */
export async function openAssistant(): Promise<void> {
  const windows = ToolPkg.ui.floatingWindows;
  const caps = await windows.capabilities();
  if (!caps.supported || caps.scope !== "system") {
    await Tools.System.toast(strings().unsupported);
    return;
  }
  if (!caps.permissionGranted) {
    await windows.set(ACCESS, {
      route: ROUTE, applicationOnly: true, options: { width: 310, height: 246, x: 22, y: 86 },
    });
    return;
  }
  const result = await windows.set(WINDOW, {
    route: ROUTE, fill: true, backgroundBlur: true, state: { assistantWindow: true },
  });
  if (result !== "shown") throw new Error(`Voice assistant window: ${result}`);
}

/** Rechecks only a pending permission prompt, never reopens a dismissed assistant. */
export async function resumePermission(): Promise<void> {
  const windows = ToolPkg.ui.floatingWindows;
  if (!(await windows.list()).some(item => item.id === ACCESS)) return;
  if (!(await windows.capabilities()).permissionGranted) return;
  await windows.set(ACCESS, null);
  await openAssistant();
}
