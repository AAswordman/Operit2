import type { ComposeDslContext, ComposeNode } from "../../../../../types/v201/compose-dsl";
import { copy, id, newNode, values, type Connection, type NodeKind, type Run, type Snapshot, type ToolDefinition, type Workflow, type WorkflowNode } from "../model";
import type { Request } from "../service";
import { format, text } from "../lang";
import { errorText } from "../engine";
import { validateGraph } from "../validation";
import { validateTrigger } from "../schedule";
import { templates } from "../templates";
import { fitViewport, focusNode, graphCanvas, hitNode, nextPosition, snapPosition, type Viewport, type Wire } from "./canvas";
import { choose, nodeForm } from "./forms";
import { kinds, operation, satin, status } from "./satin";

type Modal = "" | "create" | "templates" | "import" | "export" | "delete" | "settings" | "palette" | "outline" | "node" | "tools" | "deleteNode" | "connections" | "condition" | "logs" | "leave";
type Action = () => void | Promise<void>;
interface State {
  width: number; height: number; ready: boolean; busy: boolean; error: string;
  snapshot: Snapshot; tools: ToolDefinition[]; workflow: Workflow | null; dirty: boolean;
  modal: Modal; selectionMode: boolean; marked: string[];
  name: string; description: string; enabled: boolean; input: string; path: string;
  selected: string | null; draft: WorkflowNode | null; edge: Connection | null; fromConnections: boolean;
  viewport: Viewport; wire: Wire | null; logId: string | null; logNode: string | null; expanded: string[];
}
const initialViewport: Viewport = { x: 0, y: 0, zoom: 1, width: 0, height: 0 };

/** Uses local dates in both the workflow library and history menu. */
function date(value: number): string {
  const d = new Date(value);
  /** Formats one calendar component. */
  const pad = (n: number): string => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Adds or removes a checked item without mutating a previous frame. */
function toggle(items: string[], value: string): string[] {
  return items.includes(value) ? items.filter(item => item !== value) : [...items, value];
}

/** Renders the native library, local graph editor and their attached dialogs. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const { UI, Modifier } = ctx, ui = satin(ctx), { colors } = ui;
  const [state, setState] = ctx.useState<State>("workflow-ui", {
    width: 0, height: 0, ready: false, busy: false, error: "", snapshot: { workflows: [], runs: [], manifestTemplates: [] },
    tools: [], workflow: null, dirty: false, modal: "", selectionMode: false, marked: [],
    name: "", description: "", enabled: true, input: "", path: "", selected: null, draft: null, edge: null,
    fromConnections: false, viewport: initialViewport, wire: null, logId: null, logNode: null, expanded: [],
  });
  const live = ctx.useRef("workflow-live", state);
  live.current = state;
  const drag = ctx.useRef<{ id: string; before: Workflow } | null>("workflow-drag", null);
  const wide = state.width >= 780;
  const workflow = state.workflow;
  const selected = workflow?.nodes.find(node => node.id === state.selected);
  const runs = state.snapshot.runs.filter(run => run.workflowId === workflow?.id).sort((a, b) => b.startedAt - a.startedAt);
  const running = runs[0]?.status === "RUNNING";
  const visibleRun = workflow && !state.dirty && runs.length && runs[0].startedAt >= workflow.updatedAt ? runs[0] : null;
  const locked = state.busy || running;

  /** Applies synchronous and delayed changes against the same current draft. */
  function update(patch: Partial<State>): void {
    live.current = { ...live.current, ...patch };
    setState(live.current);
  }

  /** Surfaces failures in the active form and keeps its input intact. */
  async function perform(action: Action): Promise<void> {
    if (live.current.busy) return;
    try {
      if (live.current.error) update({ error: "" });
      const result = action();
      if (result) { update({ busy: true }); await result; }
    } catch (error) { update({ error: errorText(error) }); }
    finally { if (live.current.busy) update({ busy: false }); }
  }

  /** Resolves the active editor only for actions that require a graph. */
  function current(): Workflow {
    if (!live.current.workflow) throw new Error("没有打开工作流");
    return live.current.workflow;
  }

  /** Replaces saved data independently of the local editor and its revision. */
  async function request(message: Request): Promise<Snapshot> {
    const { tools, ...snapshot } = await ToolPkg.ipc.call<Request, Snapshot>("workflow.service", message, { targetRuntime: "main" });
    update({ snapshot, ready: true, ...(tools ? { tools: tools.sort((a, b) => a.name.localeCompare(b.name)) } : {}) });
    return snapshot;
  }

  /** Observes detached progress for both open and background workflows. */
  async function initialize(): Promise<void> {
    ToolPkg.ipc.on<Run, boolean>("workflow.progress", progress => {
      const snapshot = live.current.snapshot;
      const previous = snapshot.runs.find(run => run.id === progress.id);
      if (previous && (previous.finishedAt !== null || previous.logs.length > progress.logs.length)) return true;
      if (!snapshot.workflows.some(item => item.id === progress.workflowId)) return true;
      const workflows = snapshot.workflows.map(item => {
        if (item.id !== progress.workflowId || (item.lastExecutionTime !== null && item.lastExecutionTime > progress.startedAt)) return item;
        return { ...item, lastExecutionStatus: progress.status, lastExecutionTime: progress.startedAt,
          totalExecutions: item.totalExecutions + Number(!previous), successfulExecutions: item.successfulExecutions + Number(progress.status === "SUCCESS"),
          failedExecutions: item.failedExecutions + Number(progress.status === "FAILED") };
      });
      update({ snapshot: { ...snapshot, workflows, runs: [progress, ...snapshot.runs.filter(run => run.id !== progress.id)] } });
      return true;
    });
    await request({ action: "tool_catalog" });
  }

  /** Closes the current transaction without changing the graph. */
  function dismiss(): void { update({ modal: "", draft: null, edge: null, error: "", input: "" }); }

  /** Starts a separate editable revision and clears transient canvas state. */
  function open(item: Workflow): void {
    update({ workflow: copy(item), dirty: false, selected: null, viewport: initialViewport, wire: null, modal: "", error: "" });
  }

  /** Opens the workflow appended by a create or import transaction. */
  async function create(message: Request): Promise<void> {
    const { workflows } = await request(message);
    open(workflows[workflows.length - 1]);
  }

  /** Commits an accepted local change, leaving storage untouched until Save or Run. */
  function edit(next: Workflow): void {
    validateGraph(next, false);
    update({ workflow: next, dirty: true });
  }

  /** Advances the revision only when the service accepts the exact draft. */
  async function save(): Promise<void> {
    const draft = current();
    const snapshot = await request({ action: "save", workflow: draft });
    const saved = snapshot.workflows.find(item => item.id === draft.id);
    if (!saved) throw new Error("保存结果缺少工作流");
    update({ workflow: saved, dirty: false });
  }

  /** Restores the library after the user resolves any unsaved changes. */
  function leave(): void {
    update({ workflow: null, dirty: false, selected: null, selectionMode: false, marked: [], wire: null });
    dismiss();
  }

  /** Saves pending edits and starts execution without holding the UI action open. */
  async function run(): Promise<void> {
    if (live.current.dirty) await save();
    await request({ action: "start", id: current().id, triggerId: null, extras: {} });
  }

  /** Fetches durable history without overwriting a dirty editor. */
  async function showLogs(nodeId: string | null): Promise<void> {
    await request({ action: "list" });
    update({ modal: "logs", logNode: nodeId, logId: null, expanded: nodeId === null ? [] : [nodeId] });
  }

  /** Provides a consistent hit target and accessible name for an icon action. */
  function icon(key: string, name: string, label: string, action: Action, enabled = true, danger = false): ComposeNode {
    return UI.IconButton({ key, tooltip: label, width: 34, height: 34, contentPadding: { horizontal: 6, vertical: 6 }, enabled: !state.busy && enabled,
      onClick: () => perform(action) }, UI.Icon({ name, size: 18, contentDescription: label,
        tint: !enabled || state.busy ? colors.onSurface.copy({ alpha: 0.28 }) : danger ? colors.error : colors.onSurfaceVariant }));
  }

  /** Keeps modal actions compact and allows translated labels to wrap. */
  function button(key: string, label: string, action: Action, enabled = true, tone: "plain" | "primary" | "danger" = "plain"): ComposeNode {
    const props = { key, text: label, compact: true, enabled: enabled && !state.busy, onClick: () => perform(action),
      shape: { cornerRadius: 10 }, contentPadding: { horizontal: 12, vertical: 9 } };
    return tone === "primary" ? UI.Button(props) : UI.TextButton({ ...props, contentColor: tone === "danger" ? "error" : "primary" });
  }

  /** Combines a small icon and action label in a single Satin control. */
  function pill(key: string, name: string, label: string, action: Action, primary = false, enabled = true): ComposeNode {
    const active = enabled && !state.busy;
    const color = !active ? colors.onSurface.copy({ alpha: 0.38 }) : primary ? colors.onPrimary : colors.primary;
    return UI.Row({ key, verticalAlignment: "center", horizontalArrangement: "center", spacing: 5,
      paddingHorizontal: 11, paddingVertical: 9, backgroundShape: { cornerRadius: 11 },
      background: !active ? ui.track : primary ? colors.primary : ui.selectedFill, ...(active ? { onClick: () => perform(action) } : {}) }, [
      UI.Icon({ name, size: 16, tint: color }), UI.Text({ text: label, fontSize: 12, fontWeight: "600", color }),
    ]);
  }

  /** Pins actions outside the scrollable area, including when the keyboard is open. */
  function dialog(name: string, title: string, body: ComposeNode[], actions: ComposeNode[], height: number, close = dismiss): ComposeNode {
    const width = state.width > 0 ? Math.min(530, state.width - 32) : 330;
    return UI.Dialog({ key: state.modal, onDismissRequest: () => { if (!live.current.busy) close(); }, closeOnDismissRequest: false,
      properties: { usePlatformDefaultWidth: false }, shape: { cornerRadius: 20 }, containerColor: ui.surface },
      UI.Column({ width, modifier: Modifier.heightIn(0, 690), padding: 16, spacing: 12 }, [
        ui.heading(name, title, [icon("dismiss", "Close", text("close"), close)]),
        UI.LazyColumn({ key: state.modal + ":body", weight: 1, weightFill: false, height, fillMaxWidth: true, spacing: 10 }, [
          ...(["create", "settings", "export", "node", "tools"].includes(state.modal) ? [UI.Spacer({ height: 1 })] : []), ...body,
        ]),
        ...(state.error ? [ui.hint(state.error, colors.error)] : []),
        ...(actions.length ? [UI.FlowRow({ fillMaxWidth: true, horizontalArrangement: "end", spacing: 5 }, actions)] : []),
      ]));
  }

  /** Builds stable entries for bundled and externally registered templates. */
  function templateRows(): ComposeNode[] {
    const icons = ["Notifications", "CallSplit", "Language", "Functions", "Layers", "Schedule"];
    return [
      ...templates().map((item, i) => ui.tile("template:" + i, icons[i], item.name, item.description,
        () => perform(() => create({ action: "import", json: JSON.stringify(item) })))),
      ...state.snapshot.manifestTemplates.map(item => ui.tile(item.sourceToolPkgId + ":" + item.templateId, "Extension", item.displayName, item.description,
        () => perform(() => create({ action: "import_manifest_template", sourceToolPkgId: item.sourceToolPkgId, templateId: item.templateId })))),
    ];
  }

  /** Groups trigger information, run summary and direct actions for a saved graph. */
  function card(item: Workflow): ComposeNode {
    const checked = state.marked.includes(item.id), first = item.nodes.find(node => node.type === "trigger");
    const last = item.lastExecutionStatus === null ? null : status(item.lastExecutionStatus);
    const active = item.lastExecutionStatus === "RUNNING";
    /** Updates explicit multi-selection. */
    const mark = (): void => update({ marked: toggle(live.current.marked, item.id) });
    return UI.Column({ key: item.id, fillMaxWidth: true, paddingHorizontal: 13, paddingVertical: 12, spacing: 9,
      ...(checked ? ui.row(true) : ui.panel), onClick: () => { if (!state.busy) state.selectionMode ? mark() : open(item); } }, [
      UI.Row({ fillMaxWidth: true, spacing: 10, verticalAlignment: "center" }, [
        ui.badge(first?.triggerType === "schedule" ? "Schedule" : first?.triggerType === "event" ? "Bolt" : "AccountTree", 33,
          item.enabled ? colors.primary : colors.onSurfaceVariant),
        UI.Column({ weight: 1, spacing: 2 }, [
          UI.Text({ text: item.name, fontSize: 14, fontWeight: "700", maxLines: 1, overflow: "ellipsis" }),
          ui.hint([...(first ? [operation(first)] : []), format("nodeCount", item.nodes.length), ...(!item.enabled ? [text("disabled")] : [])].join(" · ")),
        ]),
        state.selectionMode ? UI.Checkbox({ checked, onCheckedChange: mark }) : UI.Switch({ key: "enabled:" + item.id, checked: item.enabled,
          enabled: !state.busy && !active, width: 36, height: 24,
          onCheckedChange: enabled => perform(async () => { await request({ action: "save", workflow: { ...item, enabled } }); }) }),
      ]),
      ...(item.description ? [UI.Text({ text: item.description, color: colors.onSurfaceVariant, fontSize: 12, maxLines: 2, overflow: "ellipsis" })] : []),
      UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 6, ...ui.row(), paddingStart: 9, paddingEnd: 4, paddingVertical: 2 }, [
        UI.Icon({ name: last ? last.icon : "History", tint: last ? last.color : colors.onSurfaceVariant, size: 15 }),
        UI.Column({ weight: 1, spacing: 1 }, [
          last ? ui.hint(last.label, last.color) : ui.hint(date(item.updatedAt)),
          ...(item.totalExecutions ? [ui.hint(format("attempts", item.totalExecutions, Math.round(100 * item.successfulExecutions / item.totalExecutions)))] : []),
        ]),
        ...(!state.selectionMode ? [icon("copy:" + item.id, "ContentCopy", text("duplicateWorkflow"), async () => {
          await request({ action: "copy", id: item.id }); await ctx.showToast(text("workflowDuplicated"));
        }), icon("open:" + item.id, "ChevronRight", text("editWorkflow"), () => open(item))] : [UI.Spacer({ height: 34 })]),
      ]),
    ]);
  }

  /** Keeps primary creation paths visible even when the library is empty. */
  function library(): ComposeNode {
    if (!state.ready) return UI.Box({ fillMaxSize: true, contentAlignment: "center" },
      state.error ? button("reload", text("reload"), initialize) : UI.CircularProgressIndicator());
    const items = state.snapshot.workflows, columns = Math.max(1, Math.floor((state.width - 14) / 354));
    const rows: ComposeNode[] = [];
    for (let i = 0; i < items.length; i += columns) {
      rows.push(UI.Row({ key: "workflow-row:" + i, fillMaxWidth: true, spacing: 10, verticalAlignment: "start" },
        Array.from({ length: columns }, (_, n) => UI.Box({ weight: 1 }, i + n < items.length ? [card(items[i + n])] : []))));
    }
    return UI.LazyColumn({ key: "library", fillMaxSize: true, padding: 12, spacing: 10 }, [
      UI.Column({ ...ui.panel, padding: 13, fillMaxWidth: true, spacing: 10 }, [
        ui.heading("AccountTree", items.length ? text("library") + " · " + items.length : text("startByCreatingWorkflow"), [
          ...(items.length ? [icon("select", state.selectionMode ? "Close" : "Checklist", state.selectionMode ? text("exitSelection") : text("select"),
            () => update({ selectionMode: !state.selectionMode, marked: [] }))] : []),
          ...(!state.selectionMode ? [icon("refresh", "Refresh", text("reload"), async () => { await request({ action: "tool_catalog" }); })] : []),
        ]),
        state.selectionMode ? UI.FlowRow({ fillMaxWidth: true, spacing: 6 }, [
          button("all", text("selectAll"), () => update({ marked: items.map(item => item.id) })),
          button("clear", text("clear"), () => update({ marked: [] })),
          button("delete-marked", `${text("delete")} (${state.marked.length})`, () => update({ modal: "delete" }), !!state.marked.length, "danger"),
        ]) : UI.FlowRow({ fillMaxWidth: true, spacing: 8 }, [
          pill("create", "Add", text("blank"), () => update({ modal: "create", name: "", description: "" }), true),
          pill("templates", "Dashboard", text("templates"), () => update({ modal: "templates" })),
          pill("import", "FileUpload", text("import"), () => update({ modal: "import", input: "" })),
        ]),
      ]),
      ...(items.length ? rows : [UI.Column({ ...ui.panel, fillMaxWidth: true, padding: 13, spacing: 9 }, [
        ui.heading("Dashboard", text("createFromTemplate")), ...templateRows(),
      ])]),
    ]);
  }

  /** Starts a detached node form and proposes a free position on the current graph. */
  function add(kind: NodeKind): void {
    const position = nextPosition(current().nodes, live.current.selected);
    update({ modal: "node", draft: { ...newNode(kind), name: text(kind), position } });
  }

  /** Applies the complete draft once, then brings new nodes into view. */
  function applyNode(): void {
    const draft = live.current.draft!, graph = current();
    if (draft.type === "trigger") validateTrigger(draft);
    const adding = !graph.nodes.some(node => node.id === draft.id);
    const next = { ...graph, nodes: adding ? [...graph.nodes, draft] : graph.nodes.map(node => node.id === draft.id ? draft : node) };
    edit(next);
    update({ selected: draft.id, ...(adding ? { viewport: fitViewport(next, live.current.viewport) } : {}) });
    dismiss();
  }

  /** Prevents removing a step while its output is still referenced elsewhere. */
  function removeNode(): void {
    const graph = current(), nodeId = live.current.selected;
    const dependents = graph.nodes.filter(node => node.id !== nodeId && values(node).some(value => "nodeId" in value && value.nodeId === nodeId));
    if (dependents.length) throw new Error(format("nodeError", dependents.map(node => node.name).join(", ")));
    edit({ ...graph, nodes: graph.nodes.filter(node => node.id !== nodeId),
      connections: graph.connections.filter(edge => edge.sourceNodeId !== nodeId && edge.targetNodeId !== nodeId) });
    update({ selected: null });
    dismiss();
  }

  /** Adds an execution edge through either the port gesture or the target list. */
  function connect(source: string, target: string): void {
    const graph = current();
    const prior = graph.connections.find(edge => edge.sourceNodeId === source && edge.targetNodeId === target);
    if (prior) { showEdge(prior, false); return; }
    const edge = { id: id("edge"), sourceNodeId: source, targetNodeId: target, condition: null };
    edit({ ...graph, connections: [...graph.connections, edge] });
  }

  /** Preserves the original expression until an explicit branch choice is applied. */
  function showEdge(edge: Connection, fromConnections: boolean): void {
    update({ modal: "condition", edge: copy(edge), fromConnections, selected: edge.sourceNodeId, error: "" });
  }

  /** Zooms about the center without moving the graph under the focal point. */
  function zoomBy(factor: number): void {
    const v = live.current.viewport, zoom = Math.min(3, Math.max(0.1, v.zoom * factor));
    update({ viewport: { ...v, zoom, x: v.width / 2 + (v.x - v.width / 2) * zoom / v.zoom,
      y: v.height / 2 + (v.y - v.height / 2) * zoom / v.zoom } });
  }

  /** Recalculates fit against the actual canvas region. */
  function fit(): void { update({ viewport: fitViewport(current(), live.current.viewport) }); }

  /** Indexes the graph by readable names for touch navigation at low zoom. */
  function outline(graph: Workflow): ComposeNode[] {
    return graph.nodes.map(node => {
      const result = visibleRun?.nodes[node.id];
      return ui.tile("focus:" + node.id, kinds[node.type].icon, node.name, operation(node), () => {
        update({ selected: node.id, viewport: focusNode(live.current.viewport, node), modal: "" });
      }, state.selected === node.id, result ? [UI.Icon({ name: status(result.status).icon, size: 16, tint: status(result.status).color })] : []);
    });
  }

  /** Uses local transient coordinates during a drag and commits only its final position. */
  function canvas(graph: Workflow): ComposeNode {
    return graphCanvas(ctx, graph, {
      viewport: state.viewport, locked, wire: state.wire, selected: state.selected, run: visibleRun,
      fit, select: selected => update({ selected }), edge: edge => showEdge(edge, false),
      edit: async node => {
        if (running) { await perform(() => showLogs(node.id)); return; }
        if (!locked) update({ selected: node.id, modal: "node", draft: copy(node) });
      },
      resize: (width, height) => {
        const v = live.current.viewport;
        if (width === v.width && height === v.height) return;
        const resized = { ...v, width, height };
        update({ viewport: v.width && v.height ? { ...resized, x: v.x + (width - v.width) / 2, y: v.y + (height - v.height) / 2 }
          : fitViewport(current(), resized) });
      },
      transform: (x, y, zoom) => update({ viewport: { ...live.current.viewport, x, y, zoom } }),
      begin: (nodeId, port, point) => {
        if (nodeId === null) return;
        drag.current = port ? null : { id: nodeId, before: current() };
        update({ selected: nodeId, wire: port ? { source: nodeId, end: point } : null });
      },
      drag: (dx, dy) => {
        const { viewport: v, wire } = live.current, moving = drag.current;
        if (wire) update({ wire: { ...wire, end: { x: wire.end.x + dx / v.zoom, y: wire.end.y + dy / v.zoom } } });
        else if (moving) update({ workflow: { ...current(), nodes: current().nodes.map(node => node.id !== moving.id ? node :
          { ...node, position: { x: node.position.x + dx / v.zoom, y: node.position.y + dy / v.zoom } }) } });
        else update({ viewport: { ...v, x: v.x + dx, y: v.y + dy } });
      },
      end: () => perform(() => {
        const moving = drag.current, wire = live.current.wire;
        drag.current = null;
        if (wire) {
          update({ wire: null });
          const target = hitNode(current(), wire.end, 8 / live.current.viewport.zoom);
          if (target && target.id !== wire.source) connect(wire.source, target.id);
        } else if (moving) {
          const node = current().nodes.find(item => item.id === moving.id)!;
          const position = snapPosition(node.position.x, node.position.y);
          const origin = moving.before.nodes.find(item => item.id === moving.id)!.position;
          if (origin.x === position.x && origin.y === position.y) update({ workflow: moving.before });
          else update({ dirty: true, workflow: { ...current(), nodes: current().nodes.map(item => item.id === moving.id ? { ...item, position } : item) } });
        }
      }),
      cancel: () => {
        if (drag.current) update({ workflow: drag.current.before });
        drag.current = null;
        update({ wire: null });
      },
    });
  }

  /** Keeps actions reachable below the graph without covering nodes or ports. */
  function selectionBar(node: WorkflowNode): ComposeNode {
    return UI.Row({ key: "selection", ...ui.panel, fillMaxWidth: true, spacing: 4, paddingHorizontal: 8, paddingVertical: 6, verticalAlignment: "center" }, [
      ui.badge(kinds[node.type].icon, 26),
      UI.Text({ text: node.name, weight: 1, fontSize: 12.5, fontWeight: "600", maxLines: 1, overflow: "ellipsis", paddingStart: 4 }),
      icon("edit-node", "Edit", text("editNode"), () => update({ modal: "node", draft: copy(node) }), !locked),
      icon("connect-node", "Link", text("manageConnections"), () => update({ modal: "connections" }), !locked),
      icon("node-logs", "History", text("nodeRunLog"), () => showLogs(node.id)),
      icon("delete-node", "DeleteOutline", text("deleteNode"), () => update({ modal: "deleteNode" }), !locked, true),
      icon("deselect", "Close", text("close"), () => update({ selected: null })),
    ]);
  }

  /** Pairs a full-height canvas with a docked outline on wide screens. */
  function editor(graph: Workflow): ComposeNode {
    const latest = visibleRun, short = state.height > 0 && state.height < 420;
    const hasNodes = graph.nodes.length > 0, showOutline = wide && hasNodes;
    const manual = graph.nodes.some(node => node.type === "trigger" && node.triggerType === "manual");
    const subtitle = state.dirty ? text("dirty") : latest ? status(latest.status).label : text("saved");
    /** Opens editable metadata without overwriting the current revision. */
    const showSettings = (): void => update({ modal: "settings", name: graph.name, description: graph.description, enabled: graph.enabled });
    return UI.Column({ key: "editor", fillMaxSize: true, padding: 10, spacing: 8 }, [
      UI.Row({ key: "toolbar", fillMaxWidth: true, ...ui.panel, verticalAlignment: "center", paddingHorizontal: 6, paddingVertical: 6, spacing: 2 }, [
        icon("back", "ArrowBack", text("backWorkflowList"), () => state.dirty ? update({ modal: "leave" }) : leave()),
        UI.Column({ weight: 1, spacing: 2, paddingHorizontal: 3 }, [
          UI.Text({ text: graph.name, fontSize: 13.5, fontWeight: "700", maxLines: short ? 1 : 2, overflow: "ellipsis" }),
          ui.hint(subtitle, state.dirty ? "primary" : latest ? status(latest.status).color : "onSurfaceVariant"),
        ]),
        icon("settings", "Tune", text("settings"), showSettings, !locked),
        icon("history", "History", text("runLogs"), () => showLogs(null)),
        icon("save", "Save", text("save"), save, !locked && state.dirty),
        running ? pill("stop", "Stop", text("stop"), async () => { await request({ action: "cancel", id: graph.id }); }, true)
          : graph.enabled ? pill("run", "PlayArrow", text("run"), run, true, manual) : pill("enable", "PowerSettingsNew", text("enable"), showSettings),
      ]),
      ...(!graph.enabled && !short ? [ui.hint(text("disabledHint"), colors.primary)] : []),
      UI.Row({ weight: 1, fillMaxWidth: true, spacing: 10 }, [
        UI.Box({ key: "graph", weight: 1, fillMaxHeight: true, ...ui.panel, modifier: ui.panel.modifier.clip(ui.panel.backgroundShape), contentAlignment: "center" },
          hasNodes ? canvas(graph) : UI.Column({ horizontalAlignment: "center", spacing: 10, padding: 12 }, [
            ...(!short ? [ui.badge("AccountTree", 44), UI.Text({ text: text("noNodesYet"), fontWeight: "700", fontSize: 15 }), ui.hint(text("firstHint"))] : []),
            pill("first-trigger", "Bolt", text("addTrigger"), () => add("trigger"), true, !locked),
          ])),
        ...(showOutline ? [UI.Column({ width: 230, fillMaxHeight: true, ...ui.panel, padding: 12, spacing: 10 }, [
          ui.heading("AccountTree", text("outline") + " · " + graph.nodes.length),
          UI.LazyColumn({ weight: 1, fillMaxWidth: true, spacing: 7 }, outline(graph)),
          ...(!short ? [ui.hint(text("editorHint"))] : []),
        ])] : []),
      ]),
      ...(selected ? [selectionBar(selected)] : hasNodes && !showOutline && !short ? [ui.hint(text("editorHint"))] : []),
      UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 2 }, [
        ...(hasNodes ? [icon("zoom-out", "Remove", text("zoomOut"), () => zoomBy(0.8)),
          ui.hint(Math.round(state.viewport.zoom * 100) + "%"), icon("zoom-in", "Add", text("zoomIn"), () => zoomBy(1.25)),
          icon("fit", "FitScreen", text("fit"), fit),
          ...(!showOutline ? [icon("outline", "List", text("outline"), () => update({ modal: "outline" }))] : []),
        ] : []), UI.Box({ weight: 1 }),
        pill("add-node", "Add", text("addNode"), () => update({ modal: "palette" }), true, !locked),
      ]),
    ]);
  }

  /** Lists outgoing branches and only candidates that can accept an input. */
  function connectionRows(graph: Workflow, source: WorkflowNode): ComposeNode[] {
    const outgoing = graph.connections.filter(edge => edge.sourceNodeId === source.id);
    const targets = graph.nodes.filter(node => node.id !== source.id && node.type !== "trigger" && !outgoing.some(edge => edge.targetNodeId === node.id));
    return [ui.hint(text("sourceNode") + source.name),
      ...(outgoing.length ? [ui.heading("Link", text("existingConnections"))] : []),
      ...outgoing.map(edge => {
        const target = graph.nodes.find(node => node.id === edge.targetNodeId)!;
        const detail = edge.condition || (source.type === "condition" || source.type === "logic" ? text("defaultTrueBranch") : text("unconditional"));
        return ui.tile(edge.id, kinds[target.type].icon, target.name, detail, () => showEdge(edge, true), false, [
          icon("change:" + edge.id, "Edit", text("editEdgeCondition"), () => showEdge(edge, true)),
          icon("remove:" + edge.id, "LinkOff", text("deleteConnection"), () => edit({ ...graph, connections: graph.connections.filter(item => item.id !== edge.id) }), true, true),
        ]);
      }),
      ui.heading("Add", text("chooseTargetNode")),
      ...(targets.length ? targets.map(node => ui.tile("connect:" + node.id, kinds[node.type].icon, node.name, operation(node),
        () => perform(() => connect(source.id, node.id)), false, [UI.Icon({ name: "Add", size: 17, tint: "primary" })])) : [ui.hint(text("noNodesAvailableConnect"))]),
    ];
  }

  /** Edits an edge in isolation until its branch expression passes graph validation. */
  function branch(graph: Workflow, edge: Connection): ComposeNode {
    const source = graph.nodes.find(item => item.id === edge.sourceNodeId)!, target = graph.nodes.find(item => item.id === edge.targetNodeId)!;
    const options = [
      { value: "", label: source.type === "condition" || source.type === "logic" ? text("defaultTrueBranch2") : text("defaultUnconditional") },
      { value: "true", label: "true" }, { value: "false", label: text("falseBranch") },
      { value: "on_success", label: text("successBranch") }, { value: "on_error", label: text("errorBranch") },
      { value: "custom", label: text("custom") },
    ];
    const condition = edge.condition === null ? "" : edge.condition;
    const custom = state.input === "custom" || !options.some(option => option.value === condition && option.value !== "custom");
    /** Returns to the source list only when that list opened the editor. */
    function close(): void { update({ modal: state.fromConnections ? "connections" : "", input: "", edge: null, error: "" }); }
    return dialog("CallSplit", text("editEdgeCondition"), [
      ui.hint(source.name + " → " + target.name),
      choose(ctx, "branch", text("branch"), custom ? "custom" : condition, options, value => update({
        input: value, edge: { ...edge, condition: value === "custom" ? "" : value === "" ? null : value },
      })),
      ...(custom ? [ui.field("edge-condition", text("regexSuccessError"), condition, value => update({ input: "custom", edge: { ...edge, condition: value } }))] : []),
    ], [button("remove-edge", text("deleteConnection"), () => {
      edit({ ...graph, connections: graph.connections.filter(item => item.id !== edge.id) }); close();
    }, true, "danger"), button("apply-edge", text("confirm"), () => {
      edit({ ...graph, connections: graph.connections.map(item => item.id === edge.id ? edge : item) }); close();
    }, !custom || !!condition.trim(), "primary")], custom ? 180 : 115, close);
  }

  /** Presents per-run timing, expandable node output and the ordered execution log. */
  function history(graph: Workflow): ComposeNode[] {
    const run = state.logId === null ? runs[0] : runs.find(item => item.id === state.logId);
    if (!run) return [ui.hint(text("noRunLogsYet"))];
    const summary = status(run.status);
    const outputs = Object.entries(run.nodes).filter(([key]) => state.logNode === null || state.logNode === key);
    const lines = run.logs.filter(entry => state.logNode === null || state.logNode === entry.nodeId);
    return [
      ...(runs.length > 1 ? [choose(ctx, "run-history", text("runHistory"), run.id, runs.map(item => ({ value: item.id,
        label: date(item.startedAt) + " · " + status(item.status).label })), logId => update({ logId }))] : []),
      ui.tile("summary", summary.icon, summary.label, date(run.startedAt) + (run.finishedAt === null ? "" : ` · ${run.finishedAt - run.startedAt} ms`)),
      ...outputs.map(([key, output]) => {
        const node = graph.nodes.find(item => item.id === key), info = status(output.status), expanded = state.expanded.includes(key);
        return UI.Column({ key: "output:" + key, fillMaxWidth: true, ...ui.row(expanded), padding: 10, spacing: 7 }, [
          UI.Row({ key: "expand:" + key, fillMaxWidth: true, verticalAlignment: "center", spacing: 7,
            onClick: () => update({ expanded: toggle(live.current.expanded, key) }) }, [
            UI.Icon({ name: info.icon, size: 16, tint: info.color }),
            UI.Text({ text: node ? node.name : key, fontSize: 12.5, fontWeight: "600", weight: 1 }), ui.hint(info.label, info.color),
            UI.Icon({ name: expanded ? "ExpandLess" : "ExpandMore", size: 17 }),
          ]),
          ...(expanded && output.output ? [UI.Text({ text: output.output, fontSize: 12, color: colors.onSurface })] : []),
        ]);
      }),
      ...(!lines.length && !outputs.length ? [ui.hint(text("emptyOutput"))] : []),
      ...lines.map(entry => ui.hint(new Date(entry.time).toLocaleTimeString() + "  " + entry.message, entry.level === "error" ? "error" : "onSurfaceVariant")),
    ];
  }

  /** Chooses a tool by name or description and populates its declared parameters. */
  function toolPicker(): ComposeNode {
    const draft = state.draft!;
    if (draft.type !== "execute") throw new Error("工具选择需要执行节点");
    const query = state.input.trim().toLowerCase();
    const tools = state.tools.filter(tool => `${tool.name} ${tool.description}`.toLowerCase().includes(query));
    /** Returns to the same draft after searching. */
    function close(): void { update({ modal: "node", input: "" }); }
    return dialog("Build", text("chooseTool"), [
      ui.field("tool-search", text("toolSearch"), state.input, input => update({ input })),
      ...(!tools.length ? [ui.hint(text("noTools"))] : []),
      ...tools.map(tool => ui.tile("tool:" + tool.name, "Build", tool.name, tool.description, () => {
        const actionConfig = Object.fromEntries(tool.parameters.map(p => [p.name, draft.actionConfig[p.name] ?? { value: p.default ?? "" }]));
        update({ draft: { ...draft, actionType: tool.name, actionConfig } }); close();
      }, tool.name === draft.actionType)),
    ], [], 470, close);
  }

  /** Handles the current modal as a single native dialog, including nested choices. */
  function modal(): ComposeNode[] {
    const cancel = button("cancel", text("cancel"), dismiss);
    switch (state.modal) {
      case "": return [];
      case "create": case "settings": {
        const creating = state.modal === "create";
        return [dialog(creating ? "Add" : "Tune", text(creating ? "createWorkflow" : "settings"), [
          ui.field("workflow-name", text("workflowName"), state.name, name => update({ name })),
          ui.field("workflow-description", text("workflowDescription"), state.description, description => update({ description }), true),
          ...(!creating ? [ui.toggle("workflow-enabled", "PowerSettingsNew", text("enableWorkflow"), state.enabled, enabled => update({ enabled })),
            UI.FlowRow({ fillMaxWidth: true, spacing: 4 }, [
              button("export-json", text("exportJson"), () => update({ modal: "export", input: JSON.stringify(current(), null, 2), path: "" })),
              button("delete-workflow", text("deleteWorkflow"), () => update({ modal: "delete" }), !locked, "danger"),
            ])] : []),
        ], [cancel, button("apply-workflow", text(creating ? "create" : "confirm"), async () => {
          const { name, description, enabled } = live.current;
          if (creating) { await create({ action: "create", name, description }); return; }
          edit({ ...current(), name: name.trim(), description, enabled }); dismiss();
        }, !!state.name.trim() && !locked, "primary")], creating ? 165 : 290)];
      }
      case "templates": return [dialog("Dashboard", text("chooseTemplate"), templateRows(), [], 465)];
      case "import": return [dialog("FileUpload", text("importWorkflow"), [
        ui.hint(text("importWorkflowJsonImportedWorkflowsStayDisabledReviewNodeConfigurationBeforeEnablingThem")),
        pill("choose-file", "FolderOpen", text("chooseJsonFile"), async () => {
          const picked = await ctx.openFilePicker({ picker: "document", mimeTypes: ["application/json"] });
          if (picked.cancelled) return;
          if (picked.files.length !== 1) throw new Error("请选择一个工作流文件");
          update({ input: (await Tools.Files.read(picked.files[0].path)).content });
        }), ui.field("import-json", "Workflow JSON", state.input, input => update({ input }), true),
      ], [cancel, button("apply-import", text("import"), () => create({ action: "import", json: live.current.input }), !!state.input.trim(), "primary")], 290)];
      case "export": return [dialog("FileDownload", text("exportWorkflow"), [
        ui.field("export-path", text("savePath"), state.path, path => update({ path })),
        ui.field("export-data", "Workflow JSON", state.input, () => {}, true, true),
      ], [cancel, button("apply-export", text("export"), async () => {
        await Tools.Files.create(live.current.path, live.current.input); await ctx.showToast(text("workflowExported")); dismiss();
      }, !!state.path.trim(), "primary")], 305)];
      case "palette": return [dialog("Add", text("addNode"), (Object.keys(kinds) as NodeKind[]).map(kind =>
        ui.tile("add:" + kind, kinds[kind].icon, text(kind), text(kinds[kind].hint), () => add(kind))), [], 365)];
      case "outline": return [dialog("AccountTree", text("outline"), outline(current()), [], 380)];
      case "node": {
        const node = state.draft!, adding = !current().nodes.some(item => item.id === node.id);
        return [dialog(kinds[node.type].icon, text(adding ? "addNode" : "editNode") + " · " + text(node.type),
          nodeForm(ctx, current(), node, state.tools, draft => update({ draft }), () => update({ modal: "tools", input: "" })),
          [cancel, button("apply-node", text(adding ? "add" : "confirm"), applyNode, !!node.name.trim() && !locked, "primary")],
          node.type === "logic" || (node.type === "trigger" && node.triggerType !== "schedule") ? 300 : 480)];
      }
      case "tools": return [toolPicker()];
      case "connections": return [dialog("Link", text("manageConnections"), connectionRows(current(), selected!), [], 355)];
      case "condition": return [branch(current(), state.edge!)];
      case "logs": return [dialog("History", state.logNode === null ? text("runLogs") : text("nodeRunLog"), history(current()),
        [button("refresh-logs", text("reload"), () => showLogs(state.logNode))], runs.length ? 440 : 55)];
      case "leave": return [dialog("Save", text("leave"), [ui.hint(current().name)], [
        button("discard", text("discard"), leave, true, "danger"), cancel,
        button("save-leave", text("save"), async () => { await save(); leave(); }, true, "primary"),
      ], 42)];
      case "deleteNode": return [dialog("DeleteOutline", text("confirmDeletion"), [ui.hint(format("removeNode", selected!.name))],
        [cancel, button("confirm-delete", text("delete"), removeNode, !locked, "danger")], 70)];
      case "delete": return [dialog("DeleteOutline", text("confirmDeletion"), [ui.hint(workflow ? format("removeOne", workflow.name) : format("removeMany", state.marked.length))],
        [cancel, button("confirm-delete", text("delete"), async () => {
          await request({ action: "delete", ids: workflow ? [workflow.id] : live.current.marked }); leave();
        }, !locked, "danger")], 70)];
    }
  }

  return UI.Box({ key: "workflow-root", fillMaxSize: true, topBarTitle: UI.Text({ text: text("workflows") }),
    onLoad: () => perform(initialize), modifier: Modifier.onSizeChanged(({ width, height }) => {
      if (width !== live.current.width || height !== live.current.height) update({ width, height });
    }) }, [
    workflow === null ? library() : editor(workflow),
    ...(state.error && !state.modal ? [UI.Row({ modifier: Modifier.align("topCenter"), background: colors.errorContainer, padding: 10,
      spacing: 8, fillMaxWidth: true, verticalAlignment: "center" }, [
      UI.Text({ text: state.error, color: colors.onErrorContainer, fontSize: 12, weight: 1 }),
      icon("clear-error", "Close", text("close"), () => update({ error: "" })),
    ])] : []),
    ...modal(),
  ]);
}
