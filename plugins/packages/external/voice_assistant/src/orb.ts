import type { ComposeCanvasCommand, ComposeDslContext } from "../../../../types/v201/compose-dsl";

/** Resolves a drawing coordinate against the live Canvas dimensions. */
function fraction(value: number) {
  return { unit: "fraction" as const, value };
}

/** Describes the light field once. Flutter animates the contour families locally. */
export function orb(ctx: ComposeDslContext, phase: string, level: number, small: boolean) {
  const energy = phase === "listening" ? Math.sqrt(level) : phase === "speaking" ? 0.36 : 0;
  const pace = phase === "thinking" || phase === "recognizing" ? 2.3 : phase === "speaking" ? 1.6 : 1;
  const center = fraction(0.5);
  const commands: ComposeCanvasCommand[] = [
    { type: "Circle", cx: center, cy: center, radius: fraction(.49),
      brush: { type: "RadialGradient", colors: ["#66474A99", "#447E89F5", "#19837DF7", "#00837DF7"] } },
    { type: "Circle", cx: center, cy: center, radius: fraction(.34),
      brush: { type: "RadialGradient", colors: ["#DF2B224B", "#D13E407D", "#836D65B8", "#007B66F1"] } },
  ];
  for (const [angle, tilt, offset, width, speed] of [
    [-.4, .42, 0, .094, .63], [.92, .72, 1.3, .105, -.39], [-.88, 1.02, 3.7, .075, .49],
  ]) {
    commands.push({ type: "DrawRibbon", cx: center, cy: center, radius: fraction(.223 + energy * .028),
      width: fraction(width), amplitude: fraction(.04 + energy * .031), angle, tilt, phase: offset, speed: speed * pace,
      brush: { type: "VerticalGradient", colors: ["#69FBE6", "#3A9EFA", "#9386FF", "#FFB8E9", "#A279F7"] } });
  }
  return ctx.UI.Canvas({ key: "orb", commands, ...(small ? { width: 56, height: 56 } : { fillMaxSize: true }) });
}
