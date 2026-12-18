import type { VoiceInputRequest, VoiceInputResult } from "./api";

export const INDICATOR_ROUTE = "toolpkg:com.operit.ui_automation:ui:indicator";

const WINDOW_ID = "automation-activity";
const AUTOMATION_TOOLS = new Set([
  "list_windows", "focus_window", "get_page_info", "tap", "long_press",
  "click_element", "set_input_text", "press_key", "scroll", "swipe",
]);
type Bounds = { left: number; top: number; right: number; bottom: number };
type Surface = { id: string; bounds?: Bounds; input?: Bounds; visible: boolean };
export type CursorTarget = {
  x: number; y: number; endX?: number; endY?: number; holdMillis?: number;
  sourceWidth?: number; sourceHeight?: number;
};
type Source = Pick<CursorTarget, "sourceWidth" | "sourceHeight">;
const sources = new Map<string, Source>();
let sequence = 0;
const activeChats = new Map<string, string | undefined>();
const voiceTargets = new Map<string, string>();
// Tool runtimes are per invocation. Retain only a bounded text receipt for
// the next attempt on this chat's selected window, never frames or commands to run.
const pausedHistory = new Map<string, string>();
// An aborted planner must not be replaced by individual clicks in the same response.
const failedTurns = new Set<string>();

/** Publishes a single live tool receiver per chat, scoped to this invocation. */
export function attachVoice(chatId: string, id: string): string {
  if (!activeChats.has(chatId) || voiceTargets.has(chatId)) throw Error("当前对话无法接入语音引导");
  voiceTargets.set(chatId, id);
  const history = pausedHistory.get(chatId);
  pausedHistory.delete(chatId);
  return history || "";
}

/** Prevents a finishing invocation from detaching its successor. */
export function detachVoice(chatId: string, id: string, history?: string, target?: string): void {
  if (voiceTargets.get(chatId) !== id) return;
  voiceTargets.delete(chatId);
  if (history && target && activeChats.get(chatId) === target) pausedHistory.set(chatId, history.slice(0, 2048));
}

/** Offers only the running operation to the host and rejects stale recording targets. */
export async function voiceInput(event: ToolPkg.PublicApiEvent<VoiceInputRequest>): Promise<VoiceInputResult> {
  if (event.callerPackage !== "host") throw Error("Voice input requires the host composer");
  const { chatId, id, phrase } = event.payload;
  const active = voiceTargets.get(chatId);
  if (id === undefined && phrase === undefined) return { id: active ?? null };
  if (!active || id !== active || typeof phrase !== "string" || !phrase.trim()) return { accepted: false };
  return { accepted: await ToolPkg.ipc.call<string, boolean>("ui_automation.guide." + active, phrase.trim()) };
}

const surfaces = new Map<string, Surface>();
let serial = 0;
let visibility: "unknown" | "foreground" | "background" | "detached" = "unknown";
let pending: Promise<void> = Promise.resolve();
let refresh: ReturnType<typeof setTimeout> | undefined;
let closeWindowsPending = false;

/** Serializes chat changes, target refreshes and host requests. */
function enqueue(action: () => Promise<void>): Promise<void> {
  const result = pending.then(action);
  pending = result.catch(() => {});
  return result;
}

/** Keeps the chosen window across subsequent coordinate/key operations. */
export function beginOperation(chatId: string, windowId?: string | null, sourceBounds?: string, checkOnly = false): Promise<void> {
  return enqueue(async () => {
    if (!chatId?.trim()) throw new Error("UI operation requires a chat context");
    if (failedTurns.has(chatId)) throw Error("本轮 UI 自动化已停止，禁止改用基础工具或重新启动。请报告进度并等待用户下一条消息。");
    if (checkOnly || visibility === "detached") return;
    const target = windowId === null ? undefined : windowId?.trim() || activeChats.get(chatId);
    if (activeChats.get(chatId) !== target) {
      sources.delete(chatId);
      pausedHistory.delete(chatId);
    }
    const source = target && parseBounds(sourceBounds);
    if (source && source.left === 0 && source.top === 0) {
      sources.set(chatId, { sourceWidth: source.right, sourceHeight: source.bottom });
    }
    // The refresh loop already follows this window while the action queue runs.
    if (target && activeChats.get(chatId) === target && refresh !== undefined) return;
    activeChats.set(chatId, target);
    await reconcile();
  });
}

/** Releases only this chat's target, including retries after host errors. */
export function completeOperation(chatId: string, closeWindows = false, failed = false): Promise<void> {
  return enqueue(async () => {
    if (!chatId?.trim()) throw new Error("UI operation requires a chat context");
    // Selection can fail before an overlay is attached. It still ends this turn.
    if (failed) failedTurns.add(chatId);
    closeWindowsPending ||= closeWindows || activeChats.has(chatId);
    voiceTargets.delete(chatId);
    activeChats.delete(chatId);
    pausedHistory.delete(chatId);
    sources.delete(chatId);
    await releaseScreens();
    await reconcile();
  });
}

/** Awaits host-owned screen disposal only after the last active operation releases it. */
async function releaseScreens(): Promise<void> {
  if (!closeWindowsPending || activeChats.size) return;
  await Tools.UI.focusWindow(undefined, true);
  closeWindowsPending = false;
}

/** Parses native coordinates without converting physical pixels in JavaScript. */
function parseBounds(raw?: string): Bounds | undefined {
  const match = raw?.match(/^\[(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)\]\[(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)\]$/);
  if (!match) return;
  const [left, top, right, bottom] = match.slice(1).map(Number);
  if (![left, top, right, bottom].every(value => Number.isFinite(value) && Math.abs(value) <= 1000000) || right <= left || bottom <= top) return;
  return { left, top, right, bottom };
}

/** Uses one non-overlapping refresh loop only while system windows are targeted. */
function scheduleRefresh(enabled: boolean): void {
  if (!enabled && refresh !== undefined) { clearTimeout(refresh); refresh = undefined; }
  if (!enabled || refresh !== undefined) return;
  refresh = setTimeout(() => {
    refresh = undefined;
    void enqueue(reconcile).catch(error => {
      console.warn("Unable to refresh automation indicator", error);
      scheduleRefresh(activeChats.size > 0 && visibility !== "detached");
    });
  }, 350);
}

/** Follows selected windows; unselected operations retain a full-scope indicator. */
async function reconcile(): Promise<void> {
  const windows = ToolPkg.ui.floatingWindows;
  const owned = await windows.list();
  const caps = activeChats.size ? await windows.capabilities() : undefined;
  const show = caps?.supported && caps.permissionGranted && caps.clickThrough && visibility !== "detached" && (
    caps.scope === "system" || (caps.scope === "application" && visibility !== "background")
  );
  const targets = new Set(show ? (caps?.scope === "system" ? activeChats.values() : [undefined]) : []);
  scheduleRefresh(!!show && caps?.scope === "system" && [...targets].some(target => target !== undefined));

  let native: Awaited<ReturnType<typeof Tools.UI.listWindows>>["windows"] = [];
  if ([...targets].some(target => target !== undefined)) {
    try { native = (await Tools.UI.listWindows()).windows; }
    catch { /* An unavailable provider hides the target instead of marking a different window. */ }
  }

  // Recover after a main-runtime restart without adopting another plugin surface.
  const tracked = new Set([...surfaces.values()].map(surface => surface.id));
  for (const window of owned) {
    if ((window.id === WINDOW_ID || window.id.startsWith(`${WINDOW_ID}-window-`)) && !tracked.has(window.id)) {
      await windows.close(window.id);
    }
  }
  const desired = new Set([...targets].map(target => target ?? ""));
  // A handover within one chat keeps the same native pointer window alive.
  // Never take a surface still owned by another active target.
  for (const target of targets) {
    if (!target || surfaces.has(target)) continue;
    const selected = native.find(window => window.windowId === target && !window.isMinimized);
    if (!parseBounds(selected?.bounds)) continue;
    const unused = [...surfaces].find(([key, surface]) =>
      !!key && !desired.has(key) && owned.some(window => window.id === surface.id));
    if (unused) {
      surfaces.delete(unused[0]);
      surfaces.set(target, unused[1]);
    }
  }
  for (const [target, surface] of surfaces) {
    if (!desired.has(target)) {
      if (owned.some(window => window.id === surface.id)) await windows.close(surface.id);
      surfaces.delete(target);
    }
  }
  for (const target of targets) {
    const key = target ?? "";
    const selected = target === undefined ? undefined : native.find(window => window.windowId === target);
    const bounds = selected && !selected.isMinimized ? parseBounds(selected.bounds) : undefined;
    let surface = surfaces.get(key);
    if (surface && !owned.some(window => window.id === surface!.id)) {
      surfaces.delete(key); surface = undefined;
    }
    const input = parseBounds(selected?.inputBounds);
    if (target !== undefined && !bounds) {
      if (surface?.visible) { await windows.hide(surface.id); surface.visible = false; }
      continue;
    }
    if (!surface) {
      const id = target === undefined ? WINDOW_ID : `${WINDOW_ID}-window-${++serial}`;
      await windows.open({
        id, route: INDICATOR_ROUTE,
        ...(bounds ? {} : { fill: true }),
        options: { clickThrough: true, focusable: false, ...(bounds ? { screenBounds: bounds } : {}) },
      });
      surfaces.set(key, { id, bounds, input, visible: true });
    } else {
      surface.input = input;
      if (bounds && JSON.stringify(bounds) !== JSON.stringify(surface.bounds)) {
        await windows.update(surface.id, { screenBounds: bounds });
        surface.bounds = bounds;
      }
      if (!surface.visible) { await windows.show(surface.id); surface.visible = true; }
    }
  }
}

/** Dispatches only to the live, visible surface. Never reopen a finished operation. */
export async function pointCursor({ chatId, gesture }: { chatId: string; gesture: CursorTarget }): Promise<void> {
  if (!activeChats.has(chatId) || visibility === "detached") return;
  const target = activeChats.get(chatId);
  const surface = surfaces.get(target ?? "") ?? surfaces.get("");
  if (!surface?.visible || !Number.isFinite(gesture.x) || !Number.isFinite(gesture.y)) return;
  const cursor = { ...sources.get(chatId), ...gesture, sequence: ++sequence };
  const input = surface.input;
  if (input) {
    cursor.x -= input.left;
    cursor.y -= input.top;
    if (cursor.endX !== undefined) cursor.endX -= input.left;
    if (cursor.endY !== undefined) cursor.endY -= input.top;
    cursor.sourceWidth = input.right - input.left;
    cursor.sourceHeight = input.bottom - input.top;
  }
  await ToolPkg.ui.floatingWindows.update(surface.id, {}, { cursor });
}

/** Direct native calls bypass the package wrappers. Selectors resolve only after execution. */
export async function onToolLifecycle(event: ToolPkg.ToolLifecycleHookEvent): Promise<void> {
  if (visibility === "detached") return;
  const { toolName, runtimeContext, parameters, success, resultJson } = event.eventPayload;
  if (toolName === "list_windows") return;
  if (toolName === "focus_window" && parameters?.close_windows === "true") return;
  const chatId = runtimeContext?.chatId;
  if (!chatId || !AUTOMATION_TOOLS.has(toolName)) return;
  if (toolName === "focus_window" || (toolName === "get_page_info" && parameters?.window_id)) {
    if (event.eventName === "tool_execution_result" && success) {
      await beginOperation(chatId, parameters?.window_id ?? null, (resultJson as UIPageResultData | undefined)?.uiElements?.bounds);
    }
    return;
  }
  if (event.eventName === "tool_execution_result" && success && activeChats.has(chatId)) {
    const data = resultJson as { coordinates?: number[]; uiElements?: { bounds?: string } } | undefined;
    if (toolName === "get_page_info" && data?.uiElements?.bounds) {
      await beginOperation(chatId, undefined, data.uiElements.bounds);
    }
    if ((toolName === "click_element" || toolName === "tap") && data?.coordinates) {
      const [x, y] = data.coordinates;
      await pointCursor({ chatId, gesture: { x, y } });
    }
    return;
  }
  if (event.eventName !== "tool_execution_started") return;
  await beginOperation(chatId);
  if (toolName === "long_press") {
    await pointCursor({ chatId, gesture: { x: Number(parameters?.x), y: Number(parameters?.y), holdMillis: 600 } });
  } else if (toolName === "swipe") {
    await pointCursor({ chatId, gesture: {
      x: Number(parameters?.start_x), y: Number(parameters?.start_y),
      endX: Number(parameters?.end_x), endY: Number(parameters?.end_y), holdMillis: Number(parameters?.duration ?? 300),
    } });
  }
}

export async function onChatState(event: ToolPkg.ChatRuntimeHookEvent): Promise<void> {
  const { chatId, isActive } = event.eventPayload;
  if (!isActive) {
    // Closing the overlay alone leaves an in-flight tool free to dispatch.
    const receiver = voiceTargets.get(chatId);
    try {
      if (receiver) await ToolPkg.ipc.call("ui_automation.stop." + receiver, {});
    } finally {
      if (!voiceTargets.has(chatId) || voiceTargets.get(chatId) === receiver) await completeOperation(chatId);
      failedTurns.delete(chatId);
    }
  }
}

export async function onAppLifecycle(event: ToolPkg.AppLifecycleHookEvent): Promise<void> {
  const next = event.eventName === "application_on_foreground" ? "foreground" :
    event.eventName === "application_on_background" ? "background" : "detached";
  await enqueue(async () => {
    visibility = next;
    if (next === "detached") {
      closeWindowsPending ||= activeChats.size > 0;
      voiceTargets.clear();
      failedTurns.clear();
      activeChats.clear();
      pausedHistory.clear();
      sources.clear();
      await releaseScreens();
    }
    await reconcile();
  });
}
