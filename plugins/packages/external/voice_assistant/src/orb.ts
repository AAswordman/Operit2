import type { ComposeCanvasCommand, ComposeDslContext } from "../../../../types/v201/compose-dsl";

/** Resolves a drawing coordinate against the live Canvas dimensions. */
function fraction(value: number) {
  return { unit: "fraction" as const, value };
}

const ocean = ["#46FFEF", "#13CCFF", "#4B8EFF", "#B098FF", "#FFCAFA"];
const iris = ["#72F4FF", "#6DA7FF", "#947DFF", "#F497FF", "#FFF1FC"];
const dawn = ["#FFABC9", "#FFF2C9", "#FDADEA", "#D193FF", "#809DFF"];
const mint = ["#B1FFF4", "#14FFE6", "#12CAFC", "#538FFF", "#9CC7FF"];

/** Composes the voice light from transparent color washes and moving contours. */
export function orb(ctx: ComposeDslContext, phase: string, level: number, placement: "center" | "inline" | "bubble") {
  const commands: ComposeCanvasCommand[] = [];
  const inline = placement === "inline";
  const cx = inline ? 28 : fraction(.5);
  const cy = inline ? 40 : fraction(.5);

  /** Expresses the same contours in the text gutter or the full drawing area. */
  function length(value: number) {
    return inline ? 56 * value : fraction(value);
  }

  /** Softens the core into the glass sheet without painting a solid background. */
  function light(radius: number, colors: string[]) {
    commands.push({ type: "Circle", cx, cy, radius: length(radius),
      brush: { type: "RadialGradient", colors } });
  }

  /** Sets the orientation, signed angular velocity and wave profile of one band. */
  function band(colors: string[], radius: number, width: number, amplitude: number,
    angle: number, tilt: number, phase: number, cycles: number) {
    commands.push({ type: "DrawRibbon", cx, cy, radius: length(radius),
      width: length(width), amplitude: length(amplitude), angle, tilt, phase, speed: cycles * Math.PI / 3,
      brush: { type: "VerticalGradient", colors } });
  }

  light(.49, ["#D46A70EB", "#B1658FFF", "#775389FC", "#3168C9FF", "#0066BFFF"]);
  if (phase === "listening") {
    // Open the near-circular bands from the center with microphone energy.
    const energy = Math.sqrt(level);
    light(.39, ["#F515597E", "#EB17649C", "#B3239ACE", "#703CE6E6", "#0000FFD5"]);
    band(mint, .24 + .063 * energy, .046, .012 + .026 * energy, -.16, .16, .3, 1);
    band(ocean, .207 + .058 * energy, .079, .018 + .038 * energy, .92, .6, 1.7, -2);
    band(mint, .13 + .067 * energy, .078, .026 + .044 * energy, -.4, .45, 3.9, 2);
  } else if (phase === "thinking" || phase === "recognizing" || phase === "preparing") {
    // Overlapping, face-on bands wind into a small violet vortex.
    light(.37, ["#F537215F", "#F23B248D", "#D67142CF", "#8AAF86FF", "#00D093FF"]);
    band(iris, .219, .139, .065, -.36, .24, .1, 2);
    band(dawn, .181, .125, .047, 1.6, .36, .4, 2);
    band(ocean, .105, .066, .036, -.65, .28, 4.2, -1);
  } else if (phase === "speaking") {
    // Thread two edge-on waves across the center during playback.
    light(.386, ["#F548256E", "#F2673396", "#D1925ACC", "#82FF97DA", "#00FFAEE6"]);
    band(dawn, .273, .054, .019, -.38, .48, .4, 1);
    band(dawn, .259, .092, .041, .025, 1.52, .2, 2);
    band(iris, .241, .081, .039, -.08, 1.4, 2.7, -3);
  } else {
    light(.39, ["#EC303473", "#DF394997", "#C75369D9", "#648878F7", "#00627CFF"]);
    band(ocean, .265, .074, .034, -.54, .52, .1, 1);
    band(iris, .241, .093, .042, 1.0, .87, 2.1, -1);
    band(dawn, .219, .068, .032, -.76, 1.12, 4.1, 1);
  }
  return ctx.UI.Canvas({ key: "orb", commands,
    ...(placement === "bubble" ? { width: 56, height: 56 } : { fillMaxSize: true }) });
}
