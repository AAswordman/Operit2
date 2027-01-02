import type { ComposeCanvasCommand, ComposeCanvasPathOp, ComposeColor, ComposeDslContext, ComposeNode } from "../../../../../types/v201/compose-dsl";
import { values, type Connection, type Workflow, type WorkflowNode, type Run } from "../model";
import { text } from "../lang";
import { kinds, operation, status } from "./satin";

export type Point = WorkflowNode["position"];
export interface Viewport extends Point { zoom: number; width: number; height: number }
export interface Wire { source: string; end: Point }
interface CanvasActions {
  viewport: Viewport; selected: string | null; run: Run | null; wire: Wire | null; locked: boolean;
  select(id: string | null): void; edit(node: WorkflowNode): void; edge(edge: Connection): void; fit(): void;
  begin(id: string | null, port: boolean, point: Point): void; drag(dx: number, dy: number): void; end(): void; cancel(): void;
  transform(x: number, y: number, zoom: number): void; resize(width: number, height: number): void;
}
const width = 152, height = 80;

/** Snaps completed moves to the existing workflow grid. */
export function snapPosition(x: number, y: number): Point {
  return { x: Math.round(x / 40) * 40, y: Math.round(y / 40) * 40 };
}

/** Selects a free position next to the current step without covering existing cards. */
export function nextPosition(nodes: WorkflowNode[], selected: string | null): Point {
  if (!nodes.length) return { x: 40, y: 40 };
  const anchor = selected === null ? nodes[nodes.length - 1] : nodes.find(item => item.id === selected)!;
  const point = snapPosition(anchor.position.x + 240, anchor.position.y);
  while (nodes.some(node => Math.abs(node.position.x - point.x) < width + 20 && Math.abs(node.position.y - point.y) < height + 20)) point.y += 120;
  return point;
}

/** Fits the whole graph without enlarging small workflows. */
export function fitViewport(workflow: Workflow, viewport: Viewport): Viewport {
  if (!workflow.nodes.length || viewport.width <= 0 || viewport.height <= 0) return viewport;
  const xs = workflow.nodes.map(node => node.position.x), ys = workflow.nodes.map(node => node.position.y);
  const left = Math.min(...xs), top = Math.min(...ys), right = Math.max(...xs) + width, bottom = Math.max(...ys) + height;
  const zoom = Math.max(0.1, Math.min(1, (viewport.width - 40) / (right - left), (viewport.height - 48) / (bottom - top)));
  return { ...viewport, zoom, x: (viewport.width - (left + right) * zoom) / 2, y: (viewport.height - (top + bottom) * zoom) / 2 };
}

/** Brings a node chosen from the outline into focus at a readable scale. */
export function focusNode(viewport: Viewport, node: WorkflowNode): Viewport {
  return { ...viewport, zoom: 1, x: (viewport.width - width) / 2 - node.position.x, y: (viewport.height - height) / 2 - node.position.y };
}

/** Finds the frontmost card at a graph-space position. */
export function hitNode(workflow: Workflow, point: Point, padding = 0): WorkflowNode | undefined {
  for (let i = workflow.nodes.length - 1; i >= 0; i--) {
    const node = workflow.nodes[i];
    if (Math.abs(point.x - node.position.x - width / 2) <= width / 2 + padding &&
        Math.abs(point.y - node.position.y - height / 2) <= height / 2 + padding) return node;
  }
  return undefined;
}

/** Anchors short vertical links to the top and bottom and horizontal links to opposite sides. */
export function edgePoints(a: WorkflowNode, b: WorkflowNode): Point[] {
  const dx = b.position.x - a.position.x, dy = b.position.y - a.position.y;
  const horizontal = Math.abs(dx) >= width || Math.abs(dy) < height;
  const x = horizontal ? Math.sign(dx) * width / 2 : 0, y = horizontal ? 0 : Math.sign(dy) * height / 2;
  return [{ x: a.position.x + width / 2 + x, y: a.position.y + height / 2 + y },
    { x: b.position.x + width / 2 - x, y: b.position.y + height / 2 - y }];
}

/** Shares cubic geometry between painted paths and tap targets. */
function curve(a: Point, b: Point, vertical: boolean) {
  const dx = vertical ? 0 : (b.x - a.x) / 2, dy = vertical ? (b.y - a.y) / 2 : 0;
  const c = { x: a.x + dx, y: a.y + dy }, d = { x: b.x - dx, y: b.y - dy };
  const path: ComposeCanvasPathOp[] = [{ type: "MoveTo", ...a },
    { type: "CubicTo", x1: c.x, y1: c.y, x2: d.x, y2: d.y, x3: b.x, y3: b.y }];
  /** Samples the curve for hit testing and reference dashes. */
  function at(t: number): Point {
    const u = 1 - t;
    return { x: u ** 3 * a.x + 3 * u * u * t * c.x + 3 * u * t * t * d.x + t ** 3 * b.x,
      y: u ** 3 * a.y + 3 * u * u * t * c.y + 3 * u * t * t * d.y + t ** 3 * b.y };
  }
  return { path, at };
}

/** Draws a host-themed graph and dispatches gestures in graph coordinates. */
export function graphCanvas(ctx: ComposeDslContext, workflow: Workflow, actions: CanvasActions): ComposeNode {
  const v = actions.viewport, z = v.zoom, colors = ctx.MaterialTheme.colorScheme;
  const nodes = new Map(workflow.nodes.map(node => [node.id, node]));
  const commands: ComposeCanvasCommand[] = [];
  const links: { edge: Connection; at: (t: number) => Point; steps: number }[] = [];
  /** Projects one graph point into the visible canvas. */
  const screen = (p: Point): Point => ({ x: v.x + p.x * z, y: v.y + p.y * z });
  /** Converts local pointer coordinates to graph coordinates. */
  const graph = (p: Point): Point => ({ x: (p.x - v.x) / z, y: (p.y - v.y) / z });
  /** Emits a bounded single-line label without a host text measurement round trip. */
  function label(value: string, x: number, y: number, size: number, max: number, color: ComposeColor): void {
    commands.push({ type: "Text", x, y, text: value, fontSize: size * z, maxWidth: max * z, maxLines: 1, overflow: "ellipsis", color });
  }
  const grid: ComposeCanvasPathOp[] = [];
  const step = 40 * z * (z < 0.35 ? 4 : z < 0.7 ? 2 : 1);
  for (let x = (v.x % step + step) % step; x < v.width; x += step) grid.push({ type: "MoveTo", x, y: 0 }, { type: "LineTo", x, y: v.height });
  for (let y = (v.y % step + step) % step; y < v.height; y += step) grid.push({ type: "MoveTo", x: 0, y }, { type: "LineTo", x: v.width, y });
  if (grid.length) commands.push({ type: "DrawPath", path: grid, style: "stroke", strokeWidth: 0.7, color: colors.onSurface.copy({ alpha: 0.055 }) });

  /** Paints one execution link or a dashed data dependency. */
  function drawLink(source: WorkflowNode, target: WorkflowNode, edge?: Connection): void {
    const [a, b] = edgePoints(source, target).map(screen);
    const vertical = Math.abs(source.position.x - target.position.x) < width && Math.abs(source.position.y - target.position.y) >= height;
    const { path, at } = curve(a, b, vertical);
    const steps = Math.max(4, Math.ceil(Math.hypot(b.x - a.x, b.y - a.y) / 10));
    if (!edge) {
      const dashes: ComposeCanvasPathOp[] = [];
      for (let i = 0; i < steps; i++) dashes.push({ type: "MoveTo", ...at(i / steps) }, { type: "LineTo", ...at((i + 0.55) / steps) });
      commands.push({ type: "DrawPath", path: dashes, strokeWidth: 1.2, style: "stroke", color: colors.tertiary });
      return;
    }
    links.push({ edge, at, steps });
    const result = actions.run?.nodes[source.id], next = actions.run?.nodes[target.id];
    // A paint pass must never evaluate user expressions or throw on a failed branch.
    const active = result && next && (result.status === "success" || result.status === "failed") && next.startedAt !== null && next.status !== "skipped";
    const color = actions.run === null ? colors.primary.copy({ alpha: 0.68 }) : active ? status(next.status).color : colors.outlineVariant;
    const dir = vertical ? Math.sign(b.y - a.y) : Math.sign(b.x - a.x);
    const size = Math.max(4, 7 * z);
    commands.push({ type: "DrawPath", path, color, style: "stroke", strokeWidth: 1.65 },
      { type: "DrawPath", color, style: "fill", path: [{ type: "MoveTo", ...b }, ...[-1, 1].map(side => ({ type: "LineTo" as const,
        x: b.x + (vertical ? side * size * 0.6 : -dir * size), y: b.y + (vertical ? -dir * size : side * size * 0.6) })), { type: "Close" }] });
    const condition = edge.condition || (source.type === "condition" || source.type === "logic" ? "true" : "");
    if (condition) {
      const mid = at(0.5), value = condition === "true" ? "T" : condition === "false" ? "F" : condition;
      const w = Math.min(78, 14 + value.length * 7);
      commands.push({ type: "RoundRect", x: mid.x - w * z / 2, y: mid.y - 9 * z, width: w * z, height: 18 * z, radius: 7 * z, color: colors.secondaryContainer, filled: true });
      label(value, mid.x - (w / 2 - 7) * z, mid.y - 7 * z, 10, w - 9, colors.onSecondaryContainer);
    }
  }
  for (const node of workflow.nodes) {
    for (const source of new Set(values(node).flatMap(value => "nodeId" in value ? [value.nodeId] : []))) {
      if (!workflow.connections.some(edge => edge.sourceNodeId === source && edge.targetNodeId === node.id)) drawLink(nodes.get(source)!, node);
    }
  }
  for (const edge of workflow.connections) drawLink(nodes.get(edge.sourceNodeId)!, nodes.get(edge.targetNodeId)!, edge);
  if (actions.wire) {
    const start = nodes.get(actions.wire.source)!.position;
    const link = curve(screen({ x: start.x + width, y: start.y + height / 2 }), screen(actions.wire.end), false);
    commands.push({ type: "DrawPath", path: link.path, color: colors.primary, strokeWidth: 2, style: "stroke" });
  }
  for (const node of workflow.nodes) {
    const { x, y } = screen(node.position);
    if (x > v.width || y > v.height || x + width * z < 0 || y + height * z < 0) continue;
    const result = actions.run?.nodes[node.id], selected = node.id === actions.selected;
    const accent = node.type === "trigger" ? colors.tertiary : node.type === "execute" ? colors.primary : colors.secondary;
    const border = selected ? colors.primary : result ? status(result.status).color : colors.outlineVariant;
    const rect = { type: "RoundRect" as const, x, y, width: width * z, height: height * z, radius: 13 * z };
    commands.push({ ...rect, color: colors.surfaceContainerLowest, filled: true },
      { ...rect, color: accent.copy({ alpha: selected ? 0.12 : 0.035 }), filled: true },
      { ...rect, color: border, filled: false, strokeWidth: selected ? 2 : 1 },
      { type: "RoundRect", x: x + 10 * z, y: y + 9 * z, width: 21 * z, height: 21 * z, radius: 6 * z, color: accent.copy({ alpha: 0.12 }), filled: true },
      { type: "DrawIcon", icon: kinds[node.type].icon, x: x + 14 * z, y: y + 13 * z, size: 13 * z, color: accent });
    label(text(node.type), x + 37 * z, y + 12 * z, 10.5, 101, accent);
    label(node.name, x + 11 * z, y + 33 * z, 13.5, 128, colors.onSurface);
    label(result ? status(result.status).label : node.description || operation(node), x + 11 * z, y + 56 * z, 10.5, 128,
      result ? status(result.status).color : colors.onSurfaceVariant);
    if (!actions.locked) commands.push({ type: "Circle", cx: x + width * z, cy: y + height * z / 2, radius: 5 * z, color: colors.primary, filled: true },
      { type: "Circle", cx: x + width * z, cy: y + height * z / 2, radius: 2 * z, color: colors.onPrimary, filled: true });
  }

  /** Prioritizes cards over their links and exposes branch editing on a single tap. */
  function tap(point: Point): void {
    const node = hitNode(workflow, graph(point));
    if (!node && !actions.locked) {
      for (const { edge, at, steps } of links) {
        for (let i = 0; i <= steps; i++) {
          const p = at(i / steps);
          if (Math.hypot(p.x - point.x, p.y - point.y) <= 12) { actions.edge(edge); return; }
        }
      }
    }
    actions.select(node ? node.id : null);
  }
  /** Opens the node form or refits the empty background. */
  function inspect(point: Point): void {
    const node = hitNode(workflow, graph(point));
    if (node) actions.edit(node); else actions.fit();
  }
  return ctx.UI.Canvas({ key: "workflow-canvas", fillMaxSize: true, commands,
    onSizeChanged: size => actions.resize(size.width, size.height),
    modifier: ctx.Modifier.fillMaxSize().clipToBounds().tapGestures({ onTap: tap, onDoubleTap: inspect, onLongPress: inspect })
      .dragGestures({ onDragStart: point => {
        const p = graph(point);
        const port = !actions.locked && workflow.nodes.find(node => Math.hypot(p.x - node.position.x - width, p.y - node.position.y - height / 2) * z <= 17);
        const node = port || hitNode(workflow, p);
        actions.begin(node && !actions.locked ? node.id : null, Boolean(port), p);
      }, onDrag: point => actions.drag(point.deltaX, point.deltaY), onDragEnd: actions.end, onDragCancel: actions.cancel })
      .transformGestures({ onGesture: e => {
        const zoom = Math.max(0.1, Math.min(3, z * e.zoom));
        actions.transform(e.centroidX - (e.centroidX - e.panX - v.x) * zoom / z, e.centroidY - (e.centroidY - e.panY - v.y) * zoom / z, zoom);
      } }),
  });
}
