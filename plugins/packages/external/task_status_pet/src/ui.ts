import type { ComposeDslContext, ComposeNode } from "../../../../types/compose-dsl";
import { CHANNEL, DEFAULTS, LABELS, localized, MIN_WIDTH, MAX_WIDTH, petCaption, taskProgress, selectView, type Request, type Status, type Settings, type View } from "./model";

/** Sends UI operations to the main runtime instead of maintaining per-window task state. */
function call(request: Request): Promise<Status> { return ToolPkg.ipc.call<Request, Status>(CHANNEL, request, { targetRuntime: "main" }); }

/** Renders the animation with the actual selected task and execution round. */
export function petScreen(ctx: ComposeDslContext): ComposeNode {
  const [view] = ctx.useState<View>("view", selectView([], [], null, 0));
  const [sprite] = ctx.useState("sprite", "");
  const [error, setError] = ctx.useState("error", "");
  const [title, progress] = petCaption(view).split("\n");
  /** Opens current details without submitting any approval from a pet click. */
  async function open(): Promise<void> {
    try { await call({ kind: "details" }); setError(""); }
    catch (error) { setError(String(error)); }
  }
  return ctx.UI.Column({ fillMaxSize: true, horizontalAlignment: "center", spacing: 0 }, [
    ctx.UI.Image({ key: "task-cat", uri: sprite, animationKey: `${view.mood}:${view.sequence}`, contentScale: "fit", fillMaxWidth: true, weight: 1,
      contentDescription: localized(`${LABELS[view.mood]}，点击查看任务，按住拖动`, `${LABELS[view.mood]}. Tap to view tasks; press and hold to drag`), modifier: ctx.Modifier.tapGestures({ onTap: open }) }),
    ctx.UI.Box({ height: 32, fillMaxWidth: true, contentAlignment: "center", modifier: ctx.Modifier.tapGestures({ onTap: open }) }, [
      ctx.UI.Column({ fillMaxWidth: true, horizontalAlignment: "center", spacing: 0,
        modifier: ctx.Modifier.background("#D91B3144", { type: "rounded", cornerRadius: 8 }).padding(3) }, [
        ctx.UI.Text({ text: error || title, fontSize: 10, maxLines: 1, color: "#EAF6FF" }),
        ...(!error ? [ctx.UI.Text({ text: progress, fontSize: 10, maxLines: 1, color: "#EAF6FF" })] : []),
      ]),
    ]),
  ]);
}

/** Shows live task details and explicit approval controls synchronized with the broker. */
export function detailsScreen(ctx: ComposeDslContext): ComposeNode {
  const { UI } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const [view] = ctx.useState<View>("view", selectView([], [], null, 0));
  const [busy, setBusy] = ctx.useState("busy", false);
  const submitting = ctx.useRef("submitting", false);
  const [error, setError] = ctx.useState("error", "");
  /** Prevents duplicate actions and displays stale-request errors without hiding them. */
  async function act(request: Request): Promise<void> {
    if (submitting.current) return;
    submitting.current = true; setBusy(true); setError("");
    try { await call(request); }
    catch (error) { setError(error instanceof Error ? error.message : String(error)); }
    finally { submitting.current = false; setBusy(false); }
  }
  const request = view.approvals[0];
  return UI.Card({ fillMaxSize: true, containerColor: colors.surfaceContainerHigh, shape: { type: "rounded", cornerRadius: 18 } }, [
    UI.Column({ fillMaxSize: true, padding: 16, spacing: 10 }, [
      UI.Row({ fillMaxWidth: true, verticalAlignment: "center" }, [
        UI.Text({ text: LABELS[view.mood], style: "titleLarge", weight: 1 }),
        UI.TextButton({ text: localized("收起", "Collapse"), enabled: !busy, onClick: () => act({ kind: "closeDetails" }) }),
      ]),
      UI.ScrollArea({ weight: 1, fillMaxWidth: true }, [UI.Column({ fillMaxWidth: true, spacing: 10 }, [
        UI.Text({ text: view.message, style: "bodyMedium" }),
        ...(request ? [
          UI.Text({ text: `${view.approvals.length} ${localized("项待批准", "pending approvals")}`, color: colors.primary }),
          UI.Text({ text: request.description, style: "titleMedium" }),
          UI.Text({ text: request.tool.name, style: "labelLarge" }),
          ...request.tool.parameters.map(parameter => UI.Column({ fillMaxWidth: true, spacing: 3 }, [
            UI.Text({ text: parameter.name, color: colors.primary }), UI.Text({ text: parameter.value, style: "bodySmall" }),
          ])),
        ] : view.tasks.map(task => UI.Column({ fillMaxWidth: true, spacing: 4 }, [
          UI.Text({ text: task.title || localized("当前任务", "Current task"), style: "titleSmall", maxLines: 2 }),
          UI.Text({ text: taskProgress(task), style: "bodyMedium" }),
          ...(task.state === "error" && task.message ? [UI.Text({ text: task.message, color: colors.error })] : []),
          UI.TextButton({ text: localized("切换到此对话", "Switch to this chat"), enabled: !busy, onClick: () => act({ kind: "switchChat", chatId: task.chatId }) }),
        ]))),
      ])]),
      ...(error ? [UI.Text({ text: error, color: colors.error, maxLines: 3 })] : []),
      ...(request ? [UI.Row({ fillMaxWidth: true, spacing: 8 }, [
        UI.Button({ text: localized("拒绝", "Deny"), weight: 1, enabled: !busy, onClick: () => act({ kind: "respond", chatId: request.chatId, requestId: request.requestId, decision: "deny" }) }),
        UI.Button({ text: localized("允许一次", "Allow once"), weight: 1, enabled: !busy, onClick: () => act({ kind: "respond", chatId: request.chatId, requestId: request.requestId, decision: "allow" }) }),
      ])] : []),
      ...(view.chatId ? [UI.TextButton({ text: localized("切换到对应对话", "Switch to chat"), enabled: !busy, onClick: () => act({ kind: "switchChat", chatId: view.chatId }) })] : []),
      UI.TextButton({ text: localized("隐藏任务猫", "Hide task cat"), enabled: !busy, onClick: () => act({ kind: "hide" }) }),
    ]),
  ]);
}

/** Provides durable controls, explicit overlay authorization and truthful scope reporting. */
export function settingsScreen(ctx: ComposeDslContext): ComposeNode {
  const { UI } = ctx;
  const [settings, setSettings] = ctx.useState<Settings>("settings", { ...DEFAULTS });
  const [ready, setReady] = ctx.useState("ready", false);
  const [busy, setBusy] = ctx.useState("busy", false);
  const running = ctx.useRef("running", false);
  const [status, setStatus] = ctx.useState("status", localized("正在读取状态…", "Reading status…"));
  const [scope, setScope] = ctx.useState("scope", "");
  /** Applies a serialized command and refreshes controls from the main owner. */
  async function act(request: Request): Promise<void> {
    if (running.current) return;
    running.current = true; setBusy(true);
    try {
      const result = await call(request); setSettings(result.settings); setReady(true);
      setScope(result.scope === "system" ? localized("系统悬浮 · 可显示在其他应用上方", "System overlay · Can appear above other apps") : result.scope === "application" ? localized("应用内悬浮 · 离开 Operit 后不可见", "In-app overlay · Hidden after leaving Operit") : localized("当前宿主不支持悬浮窗", "Floating windows are unavailable on this host"));
      setStatus(!result.permissionGranted ? localized("需要授予系统悬浮权限，授权返回后点击刷新。", "Grant the system overlay permission, then tap Refresh.") : result.presentation === "shown" ? localized("任务猫已显示", "Task cat is visible") : result.presentation === "unsupported" ? localized("当前宿主不支持悬浮窗", "Floating windows are unavailable on this host") : localized("已就绪，将根据后台状态和设置显示", "Ready; shown according to background state and settings"));
    } catch (error) { setStatus(error instanceof Error ? error.message : String(error)); }
    finally { running.current = false; setBusy(false); }
  }
  /** Requests host permission only after an explicit click. */
  async function authorize(): Promise<void> {
    try { await ToolPkg.ui.floatingWindows.requestPermission(); await act({ kind: "status" }); }
    catch (error) { setStatus(String(error)); }
  }
  /** Saves each toggle as one validated settings object. */
  function toggle(key: "enabled" | "backgroundOnly" | "keepIdle", text: string): ComposeNode {
    return UI.Row({ fillMaxWidth: true, spacing: 12, verticalAlignment: "center" }, [UI.Text({ text, weight: 1 }),
      UI.Switch({ checked: settings[key], enabled: ready && !busy, onCheckedChange: value => act({ kind: "save", settings: { ...settings, [key]: value } }) })]);
  }
  return UI.LazyColumn({ fillMaxSize: true, padding: 20, spacing: 16, onLoad: () => act({ kind: "status" }) }, [
    UI.Text({ text: localized("任务状态猫", "Task Status Cat"), style: "headlineMedium" }),
    UI.Text({ text: localized("后台敲键盘，完成后休息；等待批准时抬爪，点击猫查看任务和审批。", "Types away in the background, then rests when done; raises a paw while awaiting approval. Tap the cat to view tasks and approvals.") }),
    UI.Text({ text: scope, style: "titleMedium" }), UI.Text({ text: status }),
    UI.FlowRow({ spacing: 8 }, [
      UI.Button({ text: localized("显示任务猫", "Show task cat"), enabled: ready && settings.enabled && !busy, onClick: () => act({ kind: "show" }) }),
      UI.TextButton({ text: localized("隐藏", "Hide"), enabled: ready && !busy, onClick: () => act({ kind: "hide" }) }),
      UI.TextButton({ text: localized("授予系统悬浮权限", "Grant system overlay permission"), enabled: !busy, onClick: authorize }),
      UI.TextButton({ text: localized("刷新", "Refresh"), enabled: !busy, onClick: () => act({ kind: "status" }) }),
    ]),
    toggle("enabled", localized("启用任务猫", "Enable task cat")), toggle("backgroundOnly", localized("只在 Operit 后台时显示", "Only show while Operit is in the background")), toggle("keepIdle", localized("完成后保留空闲状态", "Keep idle state after completion")),
    UI.Text({ text: `${localized("大小", "Size")} · ${settings.width} ${localized("逻辑像素", "logical pixels")}` }),
    UI.Slider({ value: settings.width, min: MIN_WIDTH, max: MAX_WIDTH, divisions: (MAX_WIDTH - MIN_WIDTH) / 8,
      label: `${settings.width}`, enabled: ready && !busy,
      onValueChange: value => setSettings({ ...settings, width: Math.round(value) }),
      onValueChangeFinished: value => act({ kind: "save", settings: { ...settings, width: Math.round(value) } }) }),
    UI.Text({ text: localized("按住拖动；点击查看详情。多任务共用一只猫，待批准请求优先显示。单次完成动作 3 秒后转入空闲。", "Press and hold to drag; tap to view details. Multiple tasks share one cat, and pending approvals take priority. A single completed action returns to idle after 3 seconds."), style: "bodySmall" }),
    UI.Text({ text: localized("Windows、macOS、Android、X11 使用系统悬浮能力；iOS、Web、OHOS、Wayland 当前只能在应用内显示。后台执行仍受宿主进程生命周期约束。", "Windows, macOS, Android and X11 use the system overlay; iOS, Web, OHOS and Wayland can only show it in-app. Background execution is still bound by the host process lifecycle."), style: "bodySmall" }),
    UI.Text({ text: localized("只保存六个无损透明动画 WebP，不携带序列图集和预览副本。", "Stores only six lossless transparent animated WebPs, with no sprite sheets or preview copies."), style: "bodySmall" }),
  ]);
}
