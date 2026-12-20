import { type Sample } from "./model";

export const SAMPLE_RATE = 24000;
export const FACTORY_SAMPLES: Record<string, Sample> = {};
for (const [source, name, root, frames, loop] of [
  ["grand", "三角钢琴", 69, 63600, false],
  ["low", "低音钢琴", 50, 61199, false],
  ["violin", "小提琴群", 76, 35040, true],
  ["viola", "中提琴群", 62, 34080, true],
  ["cello", "大提琴群", 57, 35520, true],
  ["bass", "低音提琴", 38, 34560, true],
] as const) {
  FACTORY_SAMPLES["sample-" + source] = { source, name, root, frames, channels: 2,
    start: 0, end: frames, transpose: 0, fine: 0, mode: loop ? "loop" : "gate" };
}
