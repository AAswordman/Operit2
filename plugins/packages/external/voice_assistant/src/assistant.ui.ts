import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import { ACCESS, Assistant, WINDOW } from "./assistant.js";
import { orb } from "./orb.js";
import { strings } from "./strings.js";

const ink = "#252429";
const soft = "#554F59";
const pill = { type: "pill" as const };
const circle = { type: "circle" as const };
const glass = { type: "VerticalGradient" as const, colors: ["#CEFFFFFF", "#77FFFFFF"] };

/** Samples microphone energy only while an utterance is active. */
function useLevel(ctx: ComposeDslContext, listening: boolean): number {
  const [level, setLevel] = ctx.useState("level", 0);
  ctx.useEffect("meter", () => {
    let alive = listening;
    let timer: number;
    /** Keeps one reading in flight while Flutter handles intermediate animation frames. */
    async function sample(): Promise<void> {
      const value = await ToolPkg.ui.floatingWindows.recordingLevel(WINDOW);
      if (!alive) return;
      setLevel(Math.round(value * 32) / 32);
      timer = setTimeout(() => { void sample().catch(ctx.reportError); }, 100);
    }
    if (listening) void sample().catch(ctx.reportError);
    return () => { alive = false; clearTimeout(timer); };
  }, [listening]);
  return listening ? level : 0;
}

/** Shows the permission controls inside the app before a system overlay can be opened. */
function permission(ctx: ComposeDslContext): ComposeNode {
  const copy = strings(), ui = ctx.UI;
  return ui.Column({ padding: 20, spacing: 14, fillMaxSize: true, backgroundColor: "#FAF9F7", backgroundShape: { radius: 24 } }, [
    ui.Text({ text: copy.title, fontSize: 18, color: ink }),
    ui.Text({ text: copy.detail, color: soft }),
    ui.Row({ spacing: 10 }, [
      ui.Button({ text: copy.grant, onClick: async () => { await ToolPkg.ui.floatingWindows.requestPermission(); } }),
      ui.TextButton({ text: copy.cancel, onClick: async () => { await ToolPkg.ui.floatingWindows.set(ACCESS, null); } }),
    ]),
  ]);
}

/** Builds a floating sheet entirely from retained Compose DSL nodes. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const [inside] = ctx.useState("assistantWindow", false);
  if (!inside) return permission(ctx);
  const ui = ctx.UI, words = strings();
  const session = ctx.useRef<Assistant | null>("session", null);
  const [, publish] = ctx.useState<ReturnType<Assistant["snapshot"]> | null>("turn", null);
  const assistant = session.current ??= new Assistant(publish);
  const state = assistant.snapshot();
  const { phase, question, answer, parts, preview, layout: windowLayout, muted } = state;
  const half = windowLayout === "half";
  const [zoom, setZoom] = ctx.useState("zoom", false);
  const [short, setShort] = ctx.useState("short", false);
  const travel = ctx.useRef("travel", 0);
  const listening = phase === "listening";
  const level = useLevel(ctx, listening);
  ctx.useEffect("lifetime", () => () => { void assistant.dispose().catch(ctx.reportError); }, []);

  /** Cancels pending work and releases the window even on an audio device error. */
  async function close(): Promise<void> {
    try { await assistant.dispose(); }
    finally { await ToolPkg.ui.floatingWindows.set(WINDOW, null); }
  }

  /** Supplies a native, labelled tap target with a translucent circular surface. */
  function icon(name: string, label: string, click: () => Promise<void>, enabled = true, size = 50) {
    return ui.IconButton({ tooltip: label, onClick: click, enabled, width: size, height: size,
      backgroundBrush: glass, backgroundShape: circle, shape: circle }, [
      ui.Icon({ name, size: size < 46 ? 19 : 24, tint: enabled ? ink : "#66252429" }),
    ]);
  }

  // Phase labels never include the sampled microphone level or animation frames.
  const status = { idle: words.ready, listening: words.listen, recognizing: words.transcribe,
    thinking: words.think, speaking: words.speaking, done: words.done, error: words.error,
    capturing: words.capturing, review: words.check, preparing: words.preparing,
    silent: words.again, noChat: words.missing, noReply: words.empty, stopping: words.stopping }[phase];
  if (windowLayout === "bubble") return ui.Box({
    fillMaxSize: true, contentAlignment: "center",
    modifier: ctx.Modifier.tapGestures({ onTap: () => assistant.resize("half") }),
  }, [ui.Tooltip({ message: [status, ...(phase === "error" && state.error ? [state.error] : []), words.expand].join(". ") }, orb(ctx, phase, level, "bubble"))]);

  if (zoom && preview) return ui.Column({ fillMaxSize: true, background: "#EA211F24", padding: 20,
    modifier: ctx.Modifier.safeDrawingPadding(), spacing: 10, horizontalAlignment: "center" }, [
    ui.Image({ uri: preview, weight: 1, fillMaxWidth: true, contentScale: "inside", contentDescription: words.preview }),
    ui.Button({ text: words.back, shape: pill, containerColor: "#FFFFFFFF", contentColor: ink, onClick: () => setZoom(false) }),
  ]);

  const handle = ui.Box({ width: 130, height: 42, contentAlignment: "center", onClick: () => assistant.resize(half ? "full" : "half"),
    modifier: ctx.Modifier.dragGestures({
      onDragStart: () => { travel.current = 0; },
      onDrag: event => { travel.current += event.deltaY; },
      onDragEnd: async () => {
        if (travel.current > 18) await assistant.resize(half ? "bubble" : "half");
        if (half && travel.current < -18) await assistant.resize("full");
      },
    }),
  }, [ui.Box({ width: 43, height: 5, background: "#62242328", backgroundShape: pill })]);
  const edge = ui.Box({ fillMaxWidth: true, height: 46, contentAlignment: "center" }, [
    ui.Tooltip({ message: half ? words.full : words.half }, handle),
    ui.Box({ modifier: ctx.Modifier.align("end"), contentAlignment: "center" }, [icon("close_rounded", words.close, close, true, 40)]),
  ]);

  const prompt = { idle: preview ? words.ask : "", listening: words.listen, recognizing: words.transcribe,
    thinking: parts.length ? "" : words.think, silent: words.again, noChat: words.missing, noReply: words.empty,
    capturing: words.capturing, preparing: words.preparing, stopping: words.stopping,
    review: "", speaking: "", done: "", error: "" }[phase];
  const reading = !!(question || parts.length || state.error);
  const content: ComposeNode[] = [];
  if (question) content.push(ui.Text({ text: question, fontSize: answer ? 15 : 18,
    color: answer ? soft : ink, lineHeight: 1.45, fillMaxWidth: true }));
  // One disclosure covers the turn even when many tools run between text segments.
  const work = parts.filter(p => p.kind === "thinking" || p.kind === "tool_call" || p.kind === "tool_result");
  const expanded = state.detailsOpen && work.length > 0;
  if (work.length) {
    const calls = work.filter(p => p.kind === "tool_call").length;
    const failed = work.some(p => p.failed);
    const current = state.generating ? parts[parts.length - 1] : null;
    const summary: string[] = [];
    if (current?.kind === "tool_call" && current.toolName) summary.push(current.toolName);
    else if (work.some(p => p.kind === "thinking")) summary.push(current?.kind === "thinking" ? words.think : words.thinking);
    if (calls) summary.push(words.calls(calls));
    else if (work.some(p => p.kind === "tool_result")) summary.push(words.result);
    if (failed) summary.unshift(words.failure);
    const tint = failed ? "#8C2626" : "#474177";
    content.push(ui.Row({ key: "work", fillMaxWidth: true, height: 44, paddingHorizontal: 12,
      verticalAlignment: "center", spacing: 6, backgroundColor: "#66FFFFFF", backgroundShape: { radius: 14 },
      onClick: () => assistant.toggleDetails() }, [
      ui.Text({ text: summary.join(" · "), weight: 1, maxLines: 1, fontSize: 14, fontWeight: "600", color: tint }),
      ui.Icon({ name: expanded ? "expand_less_rounded" : "expand_more_rounded", size: 20, tint }),
    ]));
  }
  for (const part of parts) {
    if (part.kind === "markdown") {
      if (part.content.trim()) content.push(ui.Text({ text: part.content, fontSize: half ? 17 : 20,
        color: ink, lineHeight: 1.58, fillMaxWidth: true }));
      continue;
    }
    if (part.kind === "status") {
      if (part.content) content.push(ui.Text({ text: part.content, fontSize: 14, color: soft }));
      continue;
    }
    if (!expanded) continue;
    const label = part.kind === "thinking" ? words.thinking : part.kind === "tool_call" ? words.call :
      part.failed ? words.failure : words.result;
    content.push(ui.Column({ fillMaxWidth: true, spacing: 4, padding: 10,
      backgroundColor: "#66FFFFFF", backgroundShape: { radius: 14 } }, [
      ui.Text({ text: part.toolName ? `${label} · ${part.toolName}` : label, fontSize: 14,
        fontWeight: "600", color: part.failed ? "#8C2626" : "#474177" }),
      ...(part.content ? [ui.Text({ text: part.content, fontSize: 14, lineHeight: 1.4, color: soft,
        ...(part.kind === "tool_result" ? { maxLines: 3 } : {}) })] : []),
    ]));
  }
  if (state.generating && parts.length) content.push(ui.LinearProgressIndicator({ fillMaxWidth: true,
    height: 2, color: "#6053B0", trackColor: "#206053B0" }));
  if (prompt) content.push(ui.Text({ text: prompt, fontSize: reading ? 15 : 19, color: ink, textAlign: reading ? "start" : "center" }));
  if (state.error) content.push(ui.Text({ text: state.error, color: "#8C2626", fontSize: 14 }));
  // Keep the canvas mounted as the transcript opens so its motion clock survives.
  const body = ui.Box({ key: "body", weight: 1, fillMaxWidth: true }, [
    ui.Column({ fillMaxSize: true, horizontalAlignment: "center", paddingBottom: short ? 0 : 12 }, [
      ui.Box({ weight: 1, fillMaxWidth: true }, [orb(ctx, phase, level, reading ? "inline" : "center")]),
      ...(!reading ? content : []),
    ]),
    ui.Box({ key: "transcript", modifier: ctx.Modifier.align("topEnd"),
      animation: { animateContentSize: true, alignment: "topStart", durationMillis: 380, curve: "easeInOut" } },
      reading ? [ui.LazyColumn({ fillMaxSize: true, spacing: 9, autoScrollToEnd: state.generating && !expanded,
        paddingStart: 65, contentPadding: { top: 20, bottom: 12 } }, content)] : []),
  ]);

  const attachment = preview ? ui.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 10,
    backgroundBrush: glass, backgroundShape: { radius: 22 }, paddingHorizontal: 10, paddingVertical: 6 }, [
    ui.Row({ weight: 1, verticalAlignment: "center", spacing: 12, onClick: () => setZoom(true) }, [
      ui.Image({ uri: preview, width: 36, height: 46, contentScale: "inside", contentDescription: words.preview }),
      ui.Column({ weight: 1 }, [ui.Text({ text: words.preview, color: ink, fontWeight: "500", fontSize: 14 }),
        ui.Text({ text: words.private, color: soft, fontSize: 12 })]),
    ]),
    icon("close_rounded", words.remove, () => assistant.removeScreen(), phase !== "preparing", 40),
  ]) : null;

  const review = phase === "review";
  const waiting = phase === "recognizing" || phase === "thinking";
  const disabled = phase === "capturing" || phase === "stopping" || phase === "preparing";
  const canCapture = !preview && ["idle", "silent", "noChat", "noReply", "done", "error"].includes(phase);
  const caption = review ? (preview ? words.send : words.textOnly) : listening ? words.finish : waiting ? words.stop :
    phase === "speaking" ? words.interrupt : answer ? words.next : words.start;
  const primaryIcon = review ? "arrow_upward_rounded" : listening ? "check_rounded" : waiting ? "stop_rounded" : "mic_rounded";
  const primaryColor = review || listening ? "#FFFFFF" : ink;
  const controls = ui.Row({ fillMaxWidth: true, spacing: 15, verticalAlignment: "center", horizontalArrangement: "center" }, [
    icon("center_focus_strong_rounded", words.screen, () => assistant.capture(), canCapture),
    ui.Button({ height: half ? 54 : 60, weight: 1, weightFill: false, shape: pill, enabled: !disabled,
      containerColor: review || listening ? ink : "#EFFFFFFF", contentColor: primaryColor,
      contentPadding: { horizontal: 18, vertical: 8 }, onClick: () => assistant.primary() }, [
      ui.Icon({ name: primaryIcon, size: 24, tint: primaryColor }),
      ui.Spacer({ width: 7 }),
      ui.Text({ text: caption, fontSize: 16, fontWeight: "500", color: primaryColor, maxLines: 2, weight: 1, weightFill: false }),
    ]),
    icon(muted ? "volume_off_rounded" : "volume_up_rounded", muted ? words.unmute : words.mute, () => assistant.toggleAudio()),
  ]);
  const surface = [edge, body, ...(attachment ? [attachment] : [])];
  const layout = short ? ui.Row({ fillMaxSize: true, spacing: 12, verticalAlignment: "center" }, [
    ui.Column({ weight: 1, fillMaxHeight: true }, surface), ui.Box({ width: 262 }, [controls]),
  ]) : ui.Column({ fillMaxSize: true, spacing: half ? 9 : 14 }, [...surface, controls]);
  return ui.Box({ fillMaxSize: true, contentAlignment: "center", backgroundShape: { radius: half ? 28 : 0 },
    backgroundBrush: { type: "VerticalGradient", colors: [half ? "#B8FFFEFC" : "#85FFFEFC", "#93F9F7F5", "#D8F8F6F3"] },
    modifier: ctx.Modifier.onSizeChanged(size => setShort(size.height < 290 && size.width > 520)),
  }, [ui.Box({ fillMaxSize: true, modifier: ctx.Modifier.safeDrawingPadding(), paddingHorizontal: 18,
    paddingTop: half ? 2 : 9, paddingBottom: short ? 8 : half ? 22 : 36 }, [layout])]);
}
