import screen from "./ui";
import { prepare, removeRule, saveRule, setForeground, snapshot, stop, tick, userMessage } from "./service";

RuntimeContext.register({ prepare, removeRule, saveRule, snapshot, setForeground });

/** Registers the settings screen and the persisted-message, clock and lifecycle hooks. */
export function registerToolPkg(): boolean {
  ToolPkg.registerToolboxUiModule({ id: "proactive_messages_settings", runtime: "compose_dsl", screen,
    params: {}, title: { zh: "AI 主动消息", en: "AI Proactive Messages" } });
  ToolPkg.registerChatMessageHook({ id: "proactive_messages_user", function: onMessage });
  ToolPkg.registerHostEventHook({ id: "proactive_messages_clock", source: "interval",
    trigger: { kind: "interval", intervalMs: 60000 }, function: onClock });
  ToolPkg.registerAppLifecycleHook({ id: "proactive_messages_start", event: "application_on_create", function: onClock });
  ToolPkg.registerAppLifecycleHook({ id: "proactive_messages_foreground", event: "application_on_foreground", function: onForeground });
  ToolPkg.registerAppLifecycleHook({ id: "proactive_messages_background", event: "application_on_background", function: onBackground });
  ToolPkg.registerAppLifecycleHook({ id: "proactive_messages_terminate", event: "application_on_terminate", function: onTerminate });
  for (const topic of ["app.lifecycle.resumed", "app.lifecycle.inactive", "app.lifecycle.paused", "app.lifecycle.hidden", "app.lifecycle.detached"] as const)
    ToolPkg.registerHostEventHook({ id: `proactive_${topic}`, source: "broadcast", trigger: { kind: "broadcast", topic }, function: onLifecycle });
  return true;
}
/** Only user turns restart inactivity, including when the app is in the background. */
export async function onMessage(event: ToolPkg.ChatMessageHookEvent): Promise<void> {
  const { sender, chatId, timestamp } = event.eventPayload;
  if (sender === "user" && chatId && typeof timestamp === "number" && Number.isSafeInteger(timestamp)) await userMessage(chatId, timestamp);
}
/** Checks due plans on the host clock. */
export async function onClock(): Promise<void> { await tick(); }
/** Resumes foreground preparation. */
export async function onForeground(): Promise<void> { await setForeground(true); }
/** Suspends new model requests. */
export async function onBackground(): Promise<void> { await setForeground(false); }
/** Ends the current foreground session. */
export function onTerminate(): void { stop(); }
/** Mirrors the foreground state for host lifecycle broadcasts. */
export async function onLifecycle(event: ToolPkg.HostEventBroadcastHookEvent<"app.lifecycle.resumed" | "app.lifecycle.inactive" | "app.lifecycle.paused" | "app.lifecycle.hidden" | "app.lifecycle.detached">): Promise<void> {
  await setForeground(event.eventPayload.payload.topic === "app.lifecycle.resumed");
}
